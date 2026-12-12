//! Why a group message was refused or has no effect.

use firl_protocol::records::RecordError;
use firl_protocol::VersionError;
use firl_types::PublicKey;

/// Why a message was refused at the door (not stored), or why a stored
/// message is **void** (kept in the log so every phone has the same log, but
/// it changes nothing).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reject {
    /// Belongs to another group. Not stored.
    WrongGroup,
    /// The author's signature is invalid. Not stored.
    BadSignature,
    /// Written under a protocol version this phone can't handle. Not stored.
    UnsupportedVersion(VersionError),
    /// The author signed two different messages with the same number. Not stored.
    Equivocation {
        /// The author.
        author: PublicKey,
        /// The number used twice.
        seq: u64,
    },
    /// `deps` names the author themselves. Not stored.
    BadDeps,
    /// The "everyone has met everyone" rule is broken by this pair.
    HaveNotMet(PublicKey, PublicKey),
    /// `child` is supervised and no parent has approved `contact`.
    NotApprovedByParent {
        /// The supervised child.
        child: PublicKey,
        /// The contact lacking approval.
        contact: PublicKey,
    },
    /// `Create` is malformed, doesn't match the group id, or isn't first.
    BadCreate,
    /// Adding someone who is already an active member.
    AlreadyMember(PublicKey),
    /// The person isn't (or was never) a member.
    NotMember(PublicKey),
    /// The author left or was removed; this message came after their cut-off.
    Removed {
        /// The former member.
        author: PublicKey,
        /// The refused message's number.
        seq: u64,
    },
    /// An embedded record (vote, revocation) failed its own check.
    BadRecord(RecordError),
    /// An embedded record names someone else as its signer than the poster,
    /// or another group.
    WrongRecord,
    /// A parent-only record from someone who isn't the child's guardian.
    NotGuardian,
}
