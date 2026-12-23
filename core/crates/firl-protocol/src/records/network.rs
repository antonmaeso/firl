//! Talking over the network (ADR 0033, roadmap fast track A.3).
//!
//! - [`EndpointCert`]: "this iroh endpoint is mine", signed by the identity
//!   key. The iroh endpoint key is a random Ed25519 key the phone holds in
//!   its database; the identity key (P-256, in secure hardware) vouches for
//!   it, so a contact only talks to endpoints certified by people it met.
//! - [`Packet`]: what crosses a connection between two phones. Group
//!   messages only ever travel inside sealed sync replies (ADR 0030); the
//!   rest is Olm messages, sync requests, pokes and the proofs an adder
//!   needs.

use super::{Approval, CarriedMove, DeviceKeys, Direct, GroupId, GuardianCert, MetCert};
use super::{KeyRotation, RecordError, RecoveryCert, RotationBody};
use crate::{signing_bytes, Domain, ProtocolVersion, Record, RecordKind};
use firl_types::{PublicKey, Signature};
use serde::{Deserialize, Serialize};

/// Longest relay URL an [`EndpointCert`] may name, in bytes.
pub const MAX_RELAY_URL: usize = 256;

/// "This network endpoint is mine", signed by the identity key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EndpointCert {
    /// Protocol version (signed).
    pub version: ProtocolVersion,
    /// The identity key the endpoint belongs to (and which signs).
    pub identity: PublicKey,
    /// The iroh endpoint id (an Ed25519 public key).
    pub endpoint: [u8; 32],
    /// The relay this endpoint is reachable through, if any.
    pub relay: Option<String>,
    /// When (unix seconds). A newer cert replaces an older one.
    pub created_at: u64,
    /// `identity`'s signature.
    pub sig: Signature,
}

impl EndpointCert {
    /// Builds and signs the cert with `identity`.
    pub fn sign<E>(
        identity: PublicKey,
        endpoint: [u8; 32],
        relay: Option<String>,
        created_at: u64,
        key_sign: impl FnOnce(&[u8]) -> Result<Signature, E>,
    ) -> Result<Self, E> {
        let mut c = EndpointCert {
            version: ProtocolVersion::CURRENT,
            identity,
            endpoint,
            relay,
            created_at,
            sig: Signature([0; 64]),
        };
        c.sig = key_sign(&c.signing_bytes())?;
        Ok(c)
    }

    /// The bytes `identity` signs.
    pub fn signing_bytes(&self) -> Vec<u8> {
        signing_bytes(
            Domain::EndpointCert,
            self.version,
            &(self.identity, self.endpoint, &self.relay, self.created_at),
        )
    }

    /// Version supported, relay URL short enough, signature valid.
    pub fn verify(&self) -> Result<(), RecordError> {
        self.version.check().map_err(RecordError::Version)?;
        if self.relay.as_ref().is_some_and(|r| r.len() > MAX_RELAY_URL) {
            return Err(RecordError::Malformed("relay URL too long"));
        }
        if !firl_crypto::is_valid(&self.identity, &self.signing_bytes(), &self.sig) {
            return Err(RecordError::BadSignature);
        }
        Ok(())
    }
}

impl Record for EndpointCert {
    const KIND: RecordKind = RecordKind::EndpointCert;
    fn version(&self) -> ProtocolVersion {
        self.version
    }
}

/// What a phone hands over so an adder can show the rules who met whom
/// (ADR 0033): only records about the people asked for.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ProofSet {
    /// MetCerts between the sender and the people asked for.
    pub certs: Vec<MetCert>,
    /// Guardian links the sender is part of.
    pub guardians: Vec<GuardianCert>,
    /// Parent approvals involving the sender and the people asked for.
    pub approvals: Vec<Approval>,
    /// The sender's recovery cert, if it has one.
    pub recovery: Vec<RecoveryCert>,
    /// The sender's earlier key changes (K15, ADR 0031).
    pub moves: Vec<CarriedMove>,
}

/// One packet on a connection between two phones (ADR 0033). Not signed:
/// the connection is authenticated by the endpoint key, the endpoint key by
/// an [`EndpointCert`], and everything that matters inside is signed or
/// sealed on its own.
// Packets live only while one is sent or answered; boxing would change
// nothing on the wire and add allocations.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Serialize, Deserialize)]
pub enum Packet {
    /// First packet on every stream: who is calling.
    Cert(EndpointCert),
    /// An Olm message (session setup, group key, refreshed cert).
    Direct(Direct),
    /// A sync request about `group` (an encoded `firl_engine::sync::Request`).
    Ask {
        /// The group asked about.
        group: GroupId,
        /// The encoded request.
        request: Vec<u8>,
    },
    /// The answer to an [`Packet::Ask`], sealed to the asker (ADR 0030).
    Reply {
        /// The group the answer is about.
        group: GroupId,
        /// The sealed answer.
        sealed: Direct,
    },
    /// "I have something new in this group": sync it when you can.
    Poke {
        /// The group.
        group: GroupId,
    },
    /// "Send me your MetCerts (and links) with these people."
    ProofsAsk {
        /// Whom the adder needs proofs about.
        members: Vec<PublicKey>,
    },
    /// The answer to a [`Packet::ProofsAsk`].
    Proofs(ProofSet),
    /// The second half of a dev meeting (pasted codes, no Bluetooth): the
    /// sender's MetCert signature, encryption keys and endpoint cert.
    Meet {
        /// The sender's signature over the shared `CertBody`.
        sig: Signature,
        /// The sender's encryption keys.
        device_keys: DeviceKeys,
        /// The sender's endpoint cert.
        cert: EndpointCert,
    },
    /// Three Amigos recovery (protocol version 2, ADR 0063), friend `F` to
    /// the new phone `N` after meeting it in person: the recovery cert of
    /// the lost key as `F` registered it, so `N` learns who its friends are.
    LostCert(RecoveryCert),
    /// `N` to a chosen friend: please sign this rotation (old key → `N`,
    /// `Authority::Friends`). The friend's owner must confirm in person.
    VouchAsk(RotationBody),
    /// A friend to `N`: its signature over `body` (the answer to
    /// [`Packet::VouchAsk`], sent once its owner confirmed).
    Vouch {
        /// The body signed.
        body: RotationBody,
        /// The friend's signature over the body's signing bytes.
        sig: Signature,
    },
    /// `N` to each friend who signed: the complete rotation, to publish
    /// in the directory ("vouched" card).
    Vouched(KeyRotation),
    /// Nothing to say (an answer to a poke or an Olm message).
    Ack,
    /// The other side won't answer this (not a contact, not a member).
    Refused,
    /// Words-and-friends recovery (ADR 0069), to a friend's phone: the
    /// blinded point `r * P`, SEC1 compressed (33 bytes). The friend answers
    /// with [`Packet::WordsAnswer`] once its person has unlocked, and until
    /// then with [`Packet::WordsPending`]. Safe to repeat.
    WordsAsk {
        /// The setup's public salt the point was made with (K222): a friend
        /// with two copies answers for this setup only.
        salt: [u8; 16],
        /// Why: setting up a friend, or recovering a phone.
        purpose: WordsPurpose,
        /// The owner's key the share belongs to (the old key, for a recovery).
        owner: PublicKey,
        /// The exchange this ask uses (ADR 0069).
        kind: ExchangeKind,
        /// The blinded point: `r * P` (ECDH, 33 bytes) or `h * r^e mod n`
        /// (RSA, 256 bytes), per `kind`.
        point: Vec<u8>,
    },
    /// The friend has the request and is waiting for its person's unlock.
    WordsPending,
    /// The friend's answer: `x(k * r * P)`, and for a recovery the copy of
    /// its masked share (`stored`), if it holds one.
    WordsAnswer {
        /// The exchange the answer belongs to; it matches the ask.
        kind: ExchangeKind,
        /// ECDH: the x-coordinate of `k * r * P` (32 bytes). RSA: `y = m^d
        /// mod n` (256 bytes). Length checked per `kind` by the owner.
        answer: Vec<u8>,
        /// The friend's stored share, for a recovery.
        stored: Option<WordsShareCopy>,
    },
    /// The owner's phone to a friend, after the blinded exchange: the salt,
    /// this friend's index and `share XOR mask` (ADR 0069 step 3). The friend
    /// keeps these and nothing else; it answers [`Packet::Ack`].
    WordsStore(WordsShareCopy),
    /// The new phone, after it is met, asks a friend what it holds for the
    /// owner the friend picked on its help screen (ADR 0069, recovery). Only
    /// answered on a meeting with a contact, while the help screen is open.
    /// `salt` names the setup asked about: `None` is the friend's newest copy
    /// (and its answer also names the previous setup, if one is kept); `Some`
    /// is that setup's copy, while it is the newest or kept (K222, the
    /// overlap). Anything else is refused.
    WordsHoldAsk {
        /// The setup's salt, or `None` for the newest copy.
        salt: Option<[u8; 16]>,
    },
    /// Asks a friend for its RSA public key for `owner` (ADR 0069, RSA). At
    /// enrolment the friend makes the key; at recovery it returns the same one,
    /// under the same gate as a recovery ask. Answered with [`Packet::WordsKey`].
    WordsKeyAsk {
        /// Why: enrolling this phone, or recovering.
        purpose: WordsPurpose,
        /// The owner's key the friend's key belongs to.
        owner: PublicKey,
        /// The setup's salt (16 bytes) at enrolment, so the friend's key is
        /// made for this setup only; empty at recovery (ADR 0069).
        salt: Vec<u8>,
    },
    /// The friend's RSA public modulus for the owner (256 bytes; e is 65537),
    /// with the attestation chain made with the key. The new phone checks the
    /// chain before it blinds anything (ADR 0069).
    WordsKey {
        /// The modulus, big-endian, 256 bytes.
        n: Vec<u8>,
        /// The attestation chain for the key, encoded by the friend's phone.
        attestation: Vec<u8>,
    },
    /// The friend's answer to [`Packet::WordsHoldAsk`]: what a new phone needs
    /// before its first ask (the owner, the salt, K and R). Nothing secret.
    /// Unproven: the phone compares it with every other friend's answer.
    WordsHoldAnswer {
        /// The owner the friend holds for (the old key).
        owner: PublicKey,
        /// The exchange the friend's share was made with (ADR 0069).
        kind: ExchangeKind,
        /// The setup's public salt.
        salt: [u8; 16],
        /// Friends needed (K).
        needed: u8,
        /// R = s·G.
        recovery_key: PublicKey,
        /// The owner's signed words cert (see [`WordsShareCopy::cert`]).
        cert: Option<RecoveryCert>,
        /// The previous setup, if the friend still keeps its copy for the
        /// overlap (K222). Only in the answer to a `None` ask; nothing secret.
        older: Option<OlderSetup>,
    },
    /// Friend mailboxes (ADR 0043 §8): a sender, or a go-between, leaves
    /// mail with a holder. Only the holder can open the deposit, which
    /// names whose mail it is and holds a letter the holder can't read
    /// (`firl_mailbox::seal_deposit`). Answered [`Packet::MailboxKept`], or
    /// `Refused`.
    MailboxDeposit {
        /// The sealed deposit.
        deposit: Vec<u8>,
    },
    /// `slot`'s own phone asks for the mail kept for it. Answered with
    /// [`Packet::MailboxBlobs`], or `Refused` unless `slot` is the caller.
    MailboxFetch {
        /// The caller's own identity.
        slot: PublicKey,
    },
    /// The answer to [`Packet::MailboxFetch`]: the blobs kept for the caller,
    /// oldest first, each with the id the caller acknowledges it by.
    MailboxBlobs(Vec<MailboxBlob>),
    /// `slot`'s phone has taken these blobs; the answerer deletes them.
    /// Answered `Ack`, or `Refused` unless `slot` is the caller.
    MailboxAck {
        /// The caller's own identity.
        slot: PublicKey,
        /// The ids of the blobs taken.
        ids: Vec<u64>,
    },
    /// The answer to [`Packet::MailboxDeposit`] when the blob is kept: the
    /// time it's held until, and a proof made with the receipt key inside
    /// the deposit, which only its holder could open (ADR 0043 §8). Not a
    /// signature: a phone's identity key works only shortly after its owner
    /// unlocked it, and holders are mostly asleep.
    MailboxKept {
        /// When the holder deletes it if nobody picks it up (seconds).
        held_until: u64,
        /// `firl_node::mailbox::receipt` over the letter and the time.
        proof: [u8; 32],
    },
    /// A sender to a go-between: pass this deposit to `holder`, so the
    /// holder doesn't see who it is from. Answered `Ack` when the
    /// go-between knows the holder and will try ([`Packet::MailboxPassed`]
    /// says how it went), or `Refused`.
    MailboxPass {
        /// Who should hold it.
        holder: PublicKey,
        /// The deposit, sealed to the holder.
        deposit: Vec<u8>,
    },
    /// The go-between to the sender: what became of a deposit. Answered
    /// `Ack`.
    MailboxPassed {
        /// Which deposit (`firl_node::mailbox::deposit_hash`).
        deposit: [u8; 32],
        /// The holder's receipt, as in [`Packet::MailboxKept`]; `None`: the
        /// holder refused or couldn't be reached.
        receipt: Option<(u64, [u8; 32])>,
    },
    /// A phone that has just seen a words move from `old` (ADR 0069, item 4)
    /// tells a contact that shares a chat with `old`: look at its words slot
    /// now, not after the usual days. Only the key is sent: nothing about
    /// other contacts. Answered `Ack`, or `Refused` from a non-contact.
    MoveHint {
        /// The old key whose move was seen.
        old: PublicKey,
    },
}

/// The blinded exchange a words share uses (ADR 0069). ECDH is for iPhone,
/// whose chip does P-256; RSA is the Android exchange, since per-use
/// ECDH isn't reliable on all Android phones.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExchangeKind {
    /// P-256 blinded ECDH: the answer is 32 bytes.
    Ecdh,
    /// RSA-2048 blinded decryption: the answer is 256 bytes.
    Rsa,
}

/// What a words request is for (ADR 0069).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WordsPurpose {
    /// The owner is adding this phone as a friend (enrolment).
    Enrol,
    /// Someone is recovering the account with the words.
    Recover,
}

/// A previous setup a friend still keeps for the overlap (K222), named in a
/// [`Packet::WordsHoldAnswer`]. The same facts as the newest answer; nothing
/// secret.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OlderSetup {
    /// The previous setup's public salt.
    pub salt: [u8; 16],
    /// Friends needed for that setup (K).
    pub needed: u8,
    /// The exchange the friend's copy of that setup was made with.
    pub kind: ExchangeKind,
    /// That setup's R = s·G.
    pub recovery_key: PublicKey,
    /// That setup's signed words cert, if the friend kept one.
    pub cert: Option<RecoveryCert>,
}

/// A friend's stored share, as the friend keeps it: the salt, its index, and
/// `share XOR mask`. Public to nobody but the owner's phone; never logged.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WordsShareCopy {
    /// The public salt of the setup (the words' hash-to-curve input).
    pub salt: [u8; 16],
    /// This friend's Shamir index (1 to 5).
    pub index: u8,
    /// `share XOR mask`, 32 bytes. Uniform without the words and the answer.
    pub masked: [u8; 32],
    /// Friends needed to recover (K), as the owner's setup says.
    pub needed: u8,
    /// The exchange this share was made with.
    pub kind: ExchangeKind,
    /// R = s·G: the key the rebuilt secret must match (the recovery cert names it).
    pub recovery_key: PublicKey,
    /// The owner's signed words cert (made during setup, device key and s):
    /// the new phone verifies it before it relies on R.
    pub cert: Option<RecoveryCert>,
}

impl std::fmt::Debug for WordsShareCopy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "WordsShareCopy(index {})", self.index)
    }
}

/// One blob a holder keeps for a friend (see [`Packet::MailboxBlobs`]).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailboxBlob {
    /// The holder's id for it, given back in [`Packet::MailboxAck`].
    pub id: u64,
    /// The padded, sealed blob.
    pub sealed: Vec<u8>,
}

// Sealed mail is never printed.
impl std::fmt::Debug for MailboxBlob {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "MailboxBlob({}, {} bytes)", self.id, self.sealed.len())
    }
}

// Sync payloads may hold group content: never printed.
impl std::fmt::Debug for Packet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Packet::Cert(c) => write!(f, "Cert({:?})", c.identity),
            Packet::Direct(_) => f.write_str("Direct(..)"),
            Packet::Ask { group, .. } => write!(f, "Ask({group:?}, ..)"),
            Packet::Reply { group, .. } => write!(f, "Reply({group:?}, ..)"),
            Packet::Poke { group } => write!(f, "Poke({group:?})"),
            Packet::ProofsAsk { members } => write!(f, "ProofsAsk({} people)", members.len()),
            Packet::Proofs(p) => write!(f, "Proofs({} certs)", p.certs.len()),
            Packet::Meet { .. } => f.write_str("Meet(..)"),
            Packet::LostCert(_) => f.write_str("LostCert(..)"),
            Packet::VouchAsk(_) => f.write_str("VouchAsk(..)"),
            Packet::WordsAsk { purpose, .. } => write!(f, "WordsAsk({purpose:?}, ..)"),
            Packet::WordsPending => f.write_str("WordsPending"),
            Packet::WordsAnswer { .. } => f.write_str("WordsAnswer(..)"),
            Packet::WordsKeyAsk { purpose, .. } => write!(f, "WordsKeyAsk({purpose:?}, ..)"),
            Packet::WordsKey { .. } => f.write_str("WordsKey(..)"),
            Packet::WordsStore(_) => f.write_str("WordsStore(..)"),
            Packet::WordsHoldAsk { .. } => f.write_str("WordsHoldAsk"),
            Packet::WordsHoldAnswer { .. } => f.write_str("WordsHoldAnswer(..)"),
            Packet::Vouch { .. } => f.write_str("Vouch(..)"),
            Packet::Vouched(_) => f.write_str("Vouched(..)"),
            Packet::Ack => f.write_str("Ack"),
            Packet::Refused => f.write_str("Refused"),
            Packet::MailboxDeposit { deposit } => {
                write!(f, "MailboxDeposit({} bytes)", deposit.len())
            }
            Packet::MailboxPass { holder, deposit } => {
                write!(f, "MailboxPass({holder:?}, {} bytes)", deposit.len())
            }
            Packet::MailboxPassed { receipt, .. } => {
                write!(f, "MailboxPassed(kept: {})", receipt.is_some())
            }
            Packet::MailboxFetch { slot } => write!(f, "MailboxFetch({slot:?})"),
            Packet::MailboxBlobs(blobs) => write!(f, "MailboxBlobs({} blobs)", blobs.len()),
            Packet::MailboxAck { slot, ids } => {
                write!(f, "MailboxAck({slot:?}, {} ids)", ids.len())
            }
            Packet::MailboxKept { held_until, .. } => {
                write!(f, "MailboxKept(until {held_until})")
            }
            Packet::MoveHint { old } => write!(f, "MoveHint({old:?})"),
        }
    }
}

/// A packet travels as a frame: version header, kind 16, then the packet.
/// Wrapped so the frame carries a protocol version like every record.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PacketFrame {
    /// Protocol version of the packet.
    pub version: ProtocolVersion,
    /// The packet.
    pub packet: Packet,
}

impl PacketFrame {
    /// A packet at the current protocol version.
    pub fn new(packet: Packet) -> Self {
        PacketFrame {
            version: ProtocolVersion::CURRENT,
            packet,
        }
    }
}

impl Record for PacketFrame {
    const KIND: RecordKind = RecordKind::Packet;
    fn version(&self) -> ProtocolVersion {
        self.version
    }
}
