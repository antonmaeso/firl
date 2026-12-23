//! Protocol versions (PLAN.md §7 "Protocol versioning", ADR 0020).

use serde::{Deserialize, Serialize};
use std::fmt;

/// The version of firl's record formats and rules. Every record carries one,
/// and it is covered by the record's signatures.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ProtocolVersion(pub u16);

impl ProtocolVersion {
    /// The version this build writes.
    pub const CURRENT: ProtocolVersion = ProtocolVersion(4);

    /// The oldest version this build still reads. Apps support the current
    /// version and the previous one, so a breaking change takes two releases.
    /// Version 2 (ADR 0063) adds `KeyChange::RecoveryUpdate`; version 3
    /// (ADR 0069) adds `Authority::Words`. Version 1 records are still read.
    pub const OLDEST_SUPPORTED: ProtocolVersion = ProtocolVersion(1);

    /// Can this build read and check records of this version?
    pub fn check(self) -> Result<(), VersionError> {
        if self > Self::CURRENT {
            Err(VersionError::TooNew(self))
        } else if self < Self::OLDEST_SUPPORTED {
            Err(VersionError::TooOld(self))
        } else {
            Ok(())
        }
    }

    /// `true` exactly when [`check`](Self::check) is `Ok`.
    pub fn is_supported(self) -> bool {
        self.check().is_ok()
    }
}

impl fmt::Debug for ProtocolVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "v{}", self.0)
    }
}

impl fmt::Display for ProtocolVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "v{}", self.0)
    }
}

/// A record's version can't be handled by this build.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VersionError {
    /// Written by a newer app. The user should update; the record is kept
    /// out of the rules until then.
    TooNew(ProtocolVersion),
    /// Older than the previous version: the sender's app is too old.
    TooOld(ProtocolVersion),
}

impl fmt::Display for VersionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            VersionError::TooNew(v) => write!(
                f,
                "record is protocol {v}, newer than this app ({})",
                ProtocolVersion::CURRENT
            ),
            VersionError::TooOld(v) => write!(
                f,
                "record is protocol {v}, older than this app supports ({})",
                ProtocolVersion::OLDEST_SUPPORTED
            ),
        }
    }
}

impl std::error::Error for VersionError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_is_supported() {
        assert_eq!(ProtocolVersion::CURRENT.check(), Ok(()));
        assert!(ProtocolVersion::OLDEST_SUPPORTED <= ProtocolVersion::CURRENT);
    }

    #[test]
    fn newer_and_older_are_refused() {
        let newer = ProtocolVersion(ProtocolVersion::CURRENT.0 + 1);
        assert_eq!(newer.check(), Err(VersionError::TooNew(newer)));
        assert!(!newer.is_supported());
        let older = ProtocolVersion(ProtocolVersion::OLDEST_SUPPORTED.0 - 1);
        assert_eq!(older.check(), Err(VersionError::TooOld(older)));
    }

    #[test]
    fn displays_readably() {
        assert_eq!(ProtocolVersion(3).to_string(), "v3");
        assert_eq!(format!("{:?}", ProtocolVersion(3)), "v3");
        assert!(VersionError::TooNew(ProtocolVersion(9))
            .to_string()
            .contains("newer"));
        assert!(VersionError::TooOld(ProtocolVersion(0))
            .to_string()
            .contains("older"));
    }
}
