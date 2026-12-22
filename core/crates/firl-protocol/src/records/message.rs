//! Group messages. Each is signed by its author and numbered in the author's
//! own sequence (1, 2, 3, ...), so any phone can pass on anyone's messages:
//! the signature proves who wrote them and that nobody changed them.

use super::{
    Approval, ApprovalRevocation, ContactRevocation, GuardianCert, GuardianshipEnd,
    KeyChangeCancel, KeyRevocation, KeyRotation, MetCert, RecoveryCert, RemovalVote,
};
use crate::{signing_bytes, Domain, ProtocolVersion, Record, RecordKind};
use firl_types::{PublicKey, Signature};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

/// A group's id: a hash of the founder's key, a random salt and the name.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct GroupId(pub [u8; 32]);

impl GroupId {
    /// `BLAKE3("firl/group/v1" ‖ founder (33 bytes) ‖ salt (16) ‖ name)`.
    pub fn derive(founder: PublicKey, salt: &[u8; 16], name: &str) -> Self {
        GroupId(firl_crypto::hash(&[
            b"firl/group/v1",
            founder.as_bytes(),
            salt,
            name.as_bytes(),
        ]))
    }
}

impl fmt::Debug for GroupId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let hex: String = self.0[..4].iter().map(|b| format!("{b:02x}")).collect();
        write!(f, "GroupId({hex})")
    }
}

/// What a message says. Membership changes are messages too, so they sync
/// the same way as chat.
// Records travel as bytes; their in-memory size doesn't matter, and boxing
// would change nothing on the wire.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Body {
    /// Founder's first message: the group's name and starting members, plus
    /// MetCerts proving every pair of them has met. Supervised children
    /// bring their GuardianCerts and their parents' Approvals.
    Create {
        /// The group's name.
        name: String,
        /// Random salt that went into the group id.
        salt: [u8; 16],
        /// Starting members, founder included.
        members: Vec<PublicKey>,
        /// MetCerts for every pair of members.
        certs: Vec<MetCert>,
        /// Guardian links of supervised members.
        guardians: Vec<GuardianCert>,
        /// Parent approvals those children need.
        approvals: Vec<Approval>,
        /// Members' recovery certs (ADR 0023). The first cert for a key in
        /// the group counts.
        recovery: Vec<RecoveryCert>,
        /// Members' earlier key changes, so MetCerts and other records made
        /// with an old key count for the member's current key (K15,
        /// ADR 0031).
        moves: Vec<CarriedMove>,
    },
    /// A chat message, encrypted with the author's Megolm session for this
    /// group (ADR 0024). Only members the author shared that session with
    /// can read it; anyone passing it on sees only ciphertext.
    Chat(Sealed),
    /// Add someone. `certs` must show they've met every current member, and
    /// any parent approvals needed for supervised children.
    Add {
        /// Who is added.
        member: PublicKey,
        /// MetCerts between them and every current member.
        certs: Vec<MetCert>,
        /// Guardian links involved.
        guardians: Vec<GuardianCert>,
        /// Parent approvals involved.
        approvals: Vec<Approval>,
        /// The newcomer's recovery cert(s), if any (ADR 0023).
        recovery: Vec<RecoveryCert>,
        /// The newcomer's earlier key changes (K15, ADR 0031).
        moves: Vec<CarriedMove>,
    },
    /// The author leaves the group. Anyone can always leave.
    Leave,
    /// No content: says only what the author has seen (`deps`). Honest
    /// phones post it after receiving a membership change they hadn't
    /// acknowledged, so that change can become final (ADR 0022).
    Seen,
    /// A vote to remove a member (ADR 0010). The vote is its own signed
    /// record, so it can be checked on its own; the voter posts it.
    Vote(RemovalVote),
    /// A revocation that affects this group, posted by any member who
    /// learns of it. Inside the group log it is ordered against the group's
    /// other actions, which is how "revocations win" is decided.
    Revoke(GroupRevocation),
    /// A member's key moved or died (recovery, lost phone; ADR 0023). Posted
    /// by any member who learns of it, or by the new key itself.
    KeyChange(KeyChange),
}

/// An encrypted chat message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sealed {
    /// The Megolm session it was encrypted with (the session's Ed25519 key).
    pub session: [u8; 32],
    /// The Megolm message (vodozemac `MegolmMessage` bytes).
    pub ciphertext: Vec<u8>,
}

/// A member's earlier key change, carried in a `Create` or `Add` (K15,
/// ADR 0031): the group never saw the old key, so records made with it
/// (MetCerts, approvals) count for the new key only through this. It must
/// stand on its own: a move by the old key itself (`Authority::Device`), or
/// by its recovery key with `old_cert`, the old key's recovery cert naming
/// that recovery key. Other authorities can't be carried.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CarriedMove {
    /// The signed rotation.
    pub rotation: KeyRotation,
    /// The old key's recovery cert, for a move by its recovery key.
    pub old_cert: Option<RecoveryCert>,
}

/// A reference to one entry of a group log: its author and message number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct EntryRef {
    /// The entry's author.
    pub author: PublicKey,
    /// The entry's message number.
    pub seq: u64,
}

/// A key change carried into a group.
#[allow(clippy::large_enum_variant)] // see `Body`
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeyChange {
    /// Old key → new key. `recovery` is the new key's recovery cert (made on
    /// the new phone), registered in the group with the move.
    Rotation {
        /// The signed rotation.
        rotation: KeyRotation,
        /// The new key's recovery cert, if any.
        recovery: Option<RecoveryCert>,
    },
    /// A key is dead (lost or stolen phone).
    Revocation(KeyRevocation),
    /// The old key stops a pending friends-signed change.
    Cancel(KeyChangeCancel),
    /// Says the author has seen the words move `of` (ADR 0069, K220). It
    /// changes nothing by itself: it starts the 48 hours that the applying
    /// entry must wait. Posted by an active member who isn't the move's old
    /// or new key.
    WordsSeen(EntryRef),
    /// Applies the words move `of` once a [`KeyChange::WordsSeen`] for it is
    /// in its causal past and at least 48 hours older (ADR 0069, K220).
    /// Posted by an active member who isn't the move's old or new key.
    WordsApply(EntryRef),
    /// The author's newer recovery cert (protocol version 2, ADR 0063): who
    /// may recover the key from now on. Counts 48 hours
    /// ([`SOCIAL_RECOVERY_DELAY_SECS`]) after its message's `sent_at`,
    /// unless the key cancels in between ([`KeyChangeCancel`]).
    RecoveryUpdate(RecoveryCert),
}

/// The revocations that matter to a group (ADR 0022).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GroupRevocation {
    /// Unfriend: the unfriender leaves groups shared with the other person.
    Contact(ContactRevocation),
    /// A parent withdraws an approval: the child leaves groups with that contact.
    Approval(ApprovalRevocation),
    /// A parent stops supervising a child.
    GuardianshipEnd(GuardianshipEnd),
}

/// A signed message as it travels between phones.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Envelope {
    /// Protocol version the author wrote this under (signed).
    pub version: ProtocolVersion,
    /// The group it belongs to.
    pub group: GroupId,
    /// Who wrote it.
    pub author: PublicKey,
    /// The author's message number in this group (1, 2, 3, ...).
    pub seq: u64,
    /// What the author had seen when writing: the highest message number
    /// from each *other* author. Gives the group log its causal order
    /// (ADR 0022). Empty for the group's first message.
    pub deps: BTreeMap<PublicKey, u64>,
    /// When the author wrote it (unix seconds, claimed by the author).
    pub sent_at: u64,
    /// The content.
    pub body: Body,
    /// The author's signature over everything above.
    pub sig: Signature,
}

impl Envelope {
    /// Builds and signs a message with the author's key.
    pub fn sign<E>(
        author: PublicKey,
        group: GroupId,
        seq: u64,
        deps: BTreeMap<PublicKey, u64>,
        sent_at: u64,
        body: Body,
        author_sign: impl FnOnce(&[u8]) -> Result<Signature, E>,
    ) -> Result<Self, E> {
        let mut env = Envelope {
            version: ProtocolVersion::CURRENT,
            group,
            author,
            seq,
            deps,
            sent_at,
            body,
            sig: Signature([0; 64]),
        };
        env.sig = author_sign(&env.signing_bytes())?;
        Ok(env)
    }

    /// Supported version and the author really signed exactly this content.
    pub fn verify_sig(&self) -> bool {
        self.version.is_supported()
            && firl_crypto::is_valid(&self.author, &self.signing_bytes(), &self.sig)
    }

    /// The bytes the author signs: domain, version, and every field but the
    /// signature.
    pub fn signing_bytes(&self) -> Vec<u8> {
        signing_bytes(
            Domain::Message,
            self.version,
            &(
                self.group,
                self.author,
                self.seq,
                &self.deps,
                self.sent_at,
                &self.body,
            ),
        )
    }
}

impl Record for Envelope {
    const KIND: RecordKind = RecordKind::Message;
    fn version(&self) -> ProtocolVersion {
        self.version
    }
}
