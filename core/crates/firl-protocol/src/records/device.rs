//! Encryption keys and pairwise messages (PLAN.md §5, ADR 0004, ADR 0024).
//!
//! - [`DeviceKeys`]: a phone's Olm keys (Curve25519 identity key and a
//!   prekey to start a session with), signed by its identity key, so they
//!   are tied to the person met in person.
//! - [`Direct`]: an Olm-encrypted message from one phone to another, outside
//!   any group log. It carries a [`DirectBody`], e.g. a group session key.
//!   It isn't signed: only the holder of `from`'s Olm keys can make one
//!   that decrypts, and the receiver checks those keys against `from`'s
//!   [`DeviceKeys`].

use super::{GroupId, RecordError};
use crate::{signing_bytes, Domain, ProtocolVersion, Record, RecordKind};
use firl_types::{PublicKey, Signature};
use serde::{Deserialize, Serialize};

/// "These are my encryption keys", signed by the identity key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceKeys {
    /// Protocol version (signed).
    pub version: ProtocolVersion,
    /// The identity key these belong to (and which signs).
    pub key: PublicKey,
    /// The phone's Olm identity key (Curve25519).
    pub curve25519: [u8; 32],
    /// A key others start an Olm session with (an Olm fallback key).
    pub prekey: [u8; 32],
    /// When (unix seconds). A newer record replaces an older one.
    pub created_at: u64,
    /// `key`'s signature.
    pub sig: Signature,
}

impl DeviceKeys {
    /// Builds and signs the record with `key`.
    pub fn sign<E>(
        key: PublicKey,
        curve25519: [u8; 32],
        prekey: [u8; 32],
        created_at: u64,
        key_sign: impl FnOnce(&[u8]) -> Result<Signature, E>,
    ) -> Result<Self, E> {
        let mut d = DeviceKeys {
            version: ProtocolVersion::CURRENT,
            key,
            curve25519,
            prekey,
            created_at,
            sig: Signature([0; 64]),
        };
        d.sig = key_sign(&d.signing_bytes())?;
        Ok(d)
    }

    /// The bytes `key` signs.
    pub fn signing_bytes(&self) -> Vec<u8> {
        signing_bytes(
            Domain::DeviceKeys,
            self.version,
            &(self.key, self.curve25519, self.prekey, self.created_at),
        )
    }

    /// Version supported, `key`'s signature valid.
    pub fn verify(&self) -> Result<(), RecordError> {
        self.version.check().map_err(RecordError::Version)?;
        if !firl_crypto::is_valid(&self.key, &self.signing_bytes(), &self.sig) {
            return Err(RecordError::BadSignature);
        }
        Ok(())
    }
}

impl Record for DeviceKeys {
    const KIND: RecordKind = RecordKind::DeviceKeys;
    fn version(&self) -> ProtocolVersion {
        self.version
    }
}

/// An Olm-encrypted message between two phones.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Direct {
    /// Protocol version.
    pub version: ProtocolVersion,
    /// Sender's identity key.
    pub from: PublicKey,
    /// Receiver's identity key.
    pub to: PublicKey,
    /// An Olm "pre-key" message (starts a session) rather than a normal one.
    pub prekey: bool,
    /// The Olm ciphertext of an encoded [`DirectPlain`].
    pub ciphertext: Vec<u8>,
}

impl Record for Direct {
    const KIND: RecordKind = RecordKind::Direct;
    fn version(&self) -> ProtocolVersion {
        self.version
    }
}

/// What a [`Direct`] decrypts to (encoded with [`crate::encode`], read with
/// [`crate::decode_canonical`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirectPlain {
    /// Protocol version of the content.
    pub version: ProtocolVersion,
    /// The content.
    pub body: DirectBody,
}

/// The content of a pairwise message.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DirectBody {
    /// Sets up (or confirms) the pairwise session; no content.
    Hello,
    /// The sender's new Megolm session for `group`: the receiver can read
    /// the sender's messages in that group from now on.
    GroupKey {
        /// The group the session is for.
        group: GroupId,
        /// The exported Megolm session key (vodozemac `SessionKey` bytes).
        session_key: Vec<u8>,
    },
    /// A sync reply for `group`, sealed to the member who asked (roadmap
    /// 1.8, ADR 0030): what the group's log holds never crosses the
    /// network in the clear, not even its membership messages.
    Sync {
        /// The group the reply is about.
        group: GroupId,
        /// The encoded reply (`firl_engine::sync::Response`).
        payload: Vec<u8>,
    },
    /// Friends holding mail for each other (ADR 0043). Nothing in a group
    /// depends on it: a phone that doesn't know it drops the message.
    Relay(RelayNote),
}

/// Most holders one person may name ([`MailboxList::holders`]).
pub const MAX_HOLDERS: usize = 3;

/// What two friends tell each other about relaying and holding mail
/// (ADR 0043 §1, §8).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RelayNote {
    /// "Will you hold my mail?" The receiver's owner decides.
    Ask,
    /// The owner's answer: yes, with the holder's mailbox key, or no. A no
    /// after a yes means "no longer".
    Answer {
        /// The X25519 key deposits for this holder are sealed to.
        key: Option<[u8; 32]>,
    },
    /// From the one who asked: "you needn't any more".
    Stop,
    /// Where to leave mail for the sender of this note.
    Mailbox(MailboxList),
}

/// Who holds someone's mail, and the key to seal it to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailboxList {
    /// Goes up with every change; an older list never replaces a newer one.
    pub revision: u64,
    /// The owner's X25519 mailbox key: letters are sealed to it.
    pub key: [u8; 32],
    /// At most [`MAX_HOLDERS`], in the order to try. Empty: leave no mail.
    pub holders: Vec<Holder>,
}

/// One friend who holds mail.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Holder {
    /// Their identity key.
    pub id: PublicKey,
    /// Their X25519 mailbox key: deposits are sealed to it, so a go-between
    /// doesn't see whose mail it passes on.
    pub key: [u8; 32],
}

impl MailboxList {
    /// At most [`MAX_HOLDERS`], none twice, and not `owner` themselves.
    pub fn is_valid(&self, owner: PublicKey) -> bool {
        let ids: Vec<_> = self.holders.iter().map(|h| h.id).collect();
        ids.len() <= MAX_HOLDERS
            && !ids.contains(&owner)
            && ids.iter().enumerate().all(|(i, id)| !ids[..i].contains(id))
    }
}

// Session keys are secrets: never printed.
impl std::fmt::Debug for DirectBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DirectBody::Hello => f.write_str("Hello"),
            DirectBody::GroupKey { group, .. } => write!(f, "GroupKey({group:?}, ..)"),
            DirectBody::Sync { group, payload } => {
                write!(f, "Sync({group:?}, {} bytes)", payload.len())
            }
            DirectBody::Relay(note) => write!(f, "Relay({note:?})"),
        }
    }
}
