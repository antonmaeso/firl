//! The wire format (ADR 0020): postcard, decoded strictly, inside a small
//! versioned frame.
//!
//! ```text
//! frame = version (postcard varint u16) ‖ kind (1 byte) ‖ record (postcard)
//! ```
//!
//! A reader looks at the version first and stops there if it can't handle it,
//! so a newer phone's records are refused cleanly ("update the app") instead
//! of being misread. Decoding is **canonical**: the bytes must be exactly what
//! this build would encode for the decoded value, so every record has one
//! encoding (no over-long numbers, no trailing bytes, maps in key order).

use crate::version::{ProtocolVersion, VersionError};
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::fmt;

/// Encodes a value with postcard. Encoding firl's own types can't fail.
pub fn encode<T: Serialize + ?Sized>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("firl types always serialize")
}

/// Decodes `bytes` and checks they are the canonical encoding of the result
/// (re-encoding gives the same bytes). Use this for every byte string that
/// comes from another phone, a QR code or storage.
pub fn decode_canonical<T: Serialize + DeserializeOwned>(bytes: &[u8]) -> Result<T, FrameError> {
    let value: T = postcard::from_bytes(bytes).map_err(|_| FrameError::Malformed)?;
    if encode(&value) != bytes {
        return Err(FrameError::NonCanonical);
    }
    Ok(value)
}

/// What a signature is for. Every signature covers its domain's label first,
/// so a signature made for one purpose can never be reused for another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Domain {
    /// Both people sign a MetCert body.
    MetCert,
    /// Parent and child sign a guardian link.
    Guardian,
    /// A parent approves a contact for a child.
    Approval,
    /// An author signs a group message (chat or membership change).
    Message,
    /// Authority and new key sign a key rotation.
    KeyRotation,
    /// Authority signs a key revocation.
    KeyRevocation,
    /// Someone unfriends someone.
    ContactRevocation,
    /// A parent withdraws an approval.
    ApprovalRevocation,
    /// A parent ends a guardianship.
    GuardianshipEnd,
    /// A member votes to remove another.
    RemovalVote,
    /// `firl/recovery-cert`
    RecoveryCert,
    /// `firl/key-change-cancel`
    KeyChangeCancel,
    /// `firl/device-keys`: identity key signs its encryption keys.
    DeviceKeys,
    /// `firl/endpoint`: identity key vouches for its network endpoint (ADR 0033).
    EndpointCert,
}

impl Domain {
    /// Every domain, for tests and docs.
    pub const ALL: [Domain; 14] = [
        Domain::MetCert,
        Domain::Guardian,
        Domain::Approval,
        Domain::Message,
        Domain::KeyRotation,
        Domain::KeyRevocation,
        Domain::ContactRevocation,
        Domain::ApprovalRevocation,
        Domain::GuardianshipEnd,
        Domain::RemovalVote,
        Domain::RecoveryCert,
        Domain::KeyChangeCancel,
        Domain::DeviceKeys,
        Domain::EndpointCert,
    ];

    /// The label signed first. Fixed forever: changing one breaks every
    /// existing signature of that kind.
    pub fn label(self) -> &'static str {
        match self {
            Domain::MetCert => "firl/metcert",
            Domain::Guardian => "firl/guardian",
            Domain::Approval => "firl/approval",
            Domain::Message => "firl/msg",
            Domain::KeyRotation => "firl/key-rotation",
            Domain::KeyRevocation => "firl/key-revocation",
            Domain::ContactRevocation => "firl/unfriend",
            Domain::ApprovalRevocation => "firl/approval-revocation",
            Domain::GuardianshipEnd => "firl/guardianship-end",
            Domain::RemovalVote => "firl/removal-vote",
            Domain::RecoveryCert => "firl/recovery-cert",
            Domain::KeyChangeCancel => "firl/key-change-cancel",
            Domain::DeviceKeys => "firl/device-keys",
            Domain::EndpointCert => "firl/endpoint",
        }
    }
}

/// The exact bytes a signature covers: `encode((label, version, fields))`.
///
/// Including the version means a signature made under one version's rules
/// can't be replayed as a record of another version.
pub fn signing_bytes<T: Serialize + ?Sized>(
    domain: Domain,
    version: ProtocolVersion,
    fields: &T,
) -> Vec<u8> {
    encode(&(domain.label(), version, fields))
}

/// Which record a frame holds. Stored as one byte; `0` is never used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum RecordKind {
    /// "These two people met", signed by both.
    MetCert = 1,
    /// "This parent supervises this child", signed by both.
    GuardianCert = 2,
    /// "This parent approves this contact for this child".
    Approval = 3,
    /// A signed group message.
    Message = 4,
    /// "Old key → new key".
    KeyRotation = 5,
    /// "This key is dead".
    KeyRevocation = 6,
    /// Unfriend.
    ContactRevocation = 7,
    /// A parent withdraws an approval.
    ApprovalRevocation = 8,
    /// A parent ends a guardianship.
    GuardianshipEnd = 9,
    /// A vote to remove a group member.
    RemovalVote = 10,
    /// "How this key can be recovered".
    RecoveryCert = 11,
    /// The old key stops a pending friends-signed change.
    KeyChangeCancel = 12,
    /// "These are my encryption keys".
    DeviceKeys = 13,
    /// An Olm-encrypted message between two phones.
    Direct = 14,
    /// "This network endpoint is mine" (ADR 0033).
    EndpointCert = 15,
    /// A packet between two phones (ADR 0033).
    Packet = 16,
}

impl RecordKind {
    /// Every kind this build knows.
    pub const ALL: [RecordKind; 16] = [
        RecordKind::MetCert,
        RecordKind::GuardianCert,
        RecordKind::Approval,
        RecordKind::Message,
        RecordKind::KeyRotation,
        RecordKind::KeyRevocation,
        RecordKind::ContactRevocation,
        RecordKind::ApprovalRevocation,
        RecordKind::GuardianshipEnd,
        RecordKind::RemovalVote,
        RecordKind::RecoveryCert,
        RecordKind::KeyChangeCancel,
        RecordKind::DeviceKeys,
        RecordKind::Direct,
        RecordKind::EndpointCert,
        RecordKind::Packet,
    ];

    /// The kind for a frame byte, if this build knows it.
    pub fn from_byte(b: u8) -> Option<RecordKind> {
        RecordKind::ALL.into_iter().find(|k| *k as u8 == b)
    }
}

/// A record that travels in a frame.
pub trait Record: Serialize + DeserializeOwned {
    /// The frame kind for this type.
    const KIND: RecordKind;

    /// The protocol version the record was written under (covered by its
    /// signatures).
    fn version(&self) -> ProtocolVersion;
}

/// The first two fields of a frame, readable whatever the record inside.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    /// The writer's protocol version.
    pub version: ProtocolVersion,
    /// The raw kind byte (may be a kind this build doesn't know).
    pub kind: u8,
}

/// Reads a frame's header without touching the record.
pub fn read_header(frame: &[u8]) -> Result<Header, FrameError> {
    split_header(frame).map(|(header, _)| header)
}

/// The header and the bytes after it.
fn split_header(frame: &[u8]) -> Result<(Header, &[u8]), FrameError> {
    let (version, rest): (u16, &[u8]) =
        postcard::take_from_bytes(frame).map_err(|_| FrameError::Malformed)?;
    let (&kind, record) = rest.split_first().ok_or(FrameError::Malformed)?;
    let header = Header {
        version: ProtocolVersion(version),
        kind,
    };
    Ok((header, record))
}

/// Encodes a record as a frame.
pub fn to_frame<R: Record>(record: &R) -> Vec<u8> {
    let mut out = encode(&record.version().0);
    out.push(R::KIND as u8);
    out.extend(encode(record));
    out
}

/// Decodes a frame holding an `R`. Checks, in order: the header is readable,
/// the version is supported, the kind is `R`'s, the record parses, its own
/// version matches the header, and the bytes are canonical.
///
/// This only checks the *format*. Signatures and rules are checked by the
/// record's own `verify` and by `firl-rules`.
pub fn from_frame<R: Record>(frame: &[u8]) -> Result<R, FrameError> {
    let (header, body) = split_header(frame)?;
    header.version.check().map_err(FrameError::Version)?;
    let kind = RecordKind::from_byte(header.kind).ok_or(FrameError::UnknownKind(header.kind))?;
    if kind != R::KIND {
        return Err(FrameError::WrongKind {
            expected: R::KIND,
            got: kind,
        });
    }
    let record: R = postcard::from_bytes(body).map_err(|_| FrameError::Malformed)?;
    if record.version() != header.version {
        return Err(FrameError::VersionMismatch {
            frame: header.version,
            record: record.version(),
        });
    }
    if to_frame(&record) != frame {
        return Err(FrameError::NonCanonical);
    }
    Ok(record)
}

/// Why bytes couldn't be read as a record. A phone that receives any of these
/// drops the bytes and (in sync) asks another phone instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameError {
    /// Truncated or not valid postcard for the expected type.
    Malformed,
    /// Parses, but isn't the one canonical encoding (over-long numbers,
    /// trailing bytes, unsorted maps…).
    NonCanonical,
    /// The version is newer or older than this build handles.
    Version(VersionError),
    /// The kind byte is unknown to this build.
    UnknownKind(u8),
    /// A known kind, but not the one asked for.
    WrongKind {
        /// The kind the caller asked for.
        expected: RecordKind,
        /// The kind in the frame.
        got: RecordKind,
    },
    /// The frame header and the record inside disagree on the version.
    VersionMismatch {
        /// Version in the frame header.
        frame: ProtocolVersion,
        /// Version inside the record.
        record: ProtocolVersion,
    },
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FrameError::Malformed => f.write_str("malformed record"),
            FrameError::NonCanonical => f.write_str("record is not canonically encoded"),
            FrameError::Version(e) => write!(f, "{e}"),
            FrameError::UnknownKind(k) => write!(f, "unknown record kind {k}"),
            FrameError::WrongKind { expected, got } => {
                write!(f, "expected a {expected:?} record, got {got:?}")
            }
            FrameError::VersionMismatch { frame, record } => {
                write!(f, "frame says {frame} but record says {record}")
            }
        }
    }
}

impl std::error::Error for FrameError {}
