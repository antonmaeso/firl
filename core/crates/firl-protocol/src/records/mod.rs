//! The signed records (`docs/protocol/records.md`).
//!
//! Each record checks only **itself**: field shape, protocol version and
//! signatures. Whether it is allowed in context (is this person a member? is
//! this parent really the child's guardian?) is decided by the rules
//! (`firl-rules`; in the prototype for now).
//!
//! Records are built from a signing function (`FnOnce(&[u8]) ->
//! Result<Signature, E>`), so this crate never touches a private key: callers
//! pass their `DeviceSigner`.

mod device;
mod guardian;
mod keys;
mod message;
mod metcert;
mod network;
mod recovery;
mod revocations;

pub use device::{
    DeviceKeys, Direct, DirectBody, DirectPlain, Holder, MailboxList, RelayNote, MAX_HOLDERS,
};
pub use guardian::{Approval, GuardianBody, GuardianCert};
#[cfg(feature = "dev")]
pub use keys::dev_vouches;
pub use keys::{
    min_recovery_friends, recovery_friends_needed, Authority, KeyRevocation, KeyRotation,
    RevocationBody, RotationBody, MIN_RECOVERY_FRIENDS, SOCIAL_RECOVERY_DELAY_SECS,
};
pub use message::{
    Body, CarriedMove, EntryRef, Envelope, GroupId, GroupRevocation, KeyChange, Sealed,
};
pub use metcert::{CertBody, MetCert};
pub use network::{
    EndpointCert, ExchangeKind, MailboxBlob, OlderSetup, Packet, PacketFrame, ProofSet,
    WordsPurpose, WordsShareCopy, MAX_RELAY_URL,
};
pub use recovery::{KeyChangeCancel, RecoveryBody, RecoveryCert};
pub use revocations::{
    ApprovalRevocation, ContactRevocation, GuardianshipEnd, RemovalVote, VOTE_LIFETIME_SECS,
};

use crate::VersionError;

/// Why a record failed its self-check. Every variant means "ignore this
/// record"; the detail is for tests and debug logs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordError {
    /// Written under a protocol version this build can't check.
    Version(VersionError),
    /// Fields that can never be valid (e.g. unfriending yourself, too few
    /// recovery friends).
    Malformed(&'static str),
    /// A required signature is missing or doesn't verify.
    BadSignature,
}

impl std::fmt::Display for RecordError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RecordError::Version(e) => write!(f, "{e}"),
            RecordError::Malformed(why) => write!(f, "malformed record: {why}"),
            RecordError::BadSignature => f.write_str("bad signature"),
        }
    }
}

impl std::error::Error for RecordError {}
