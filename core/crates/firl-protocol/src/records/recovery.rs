//! Recovery set-up and cancel records (PLAN.md §3.5, ADR 0008, ADR 0023).
//!
//! - [`RecoveryCert`]: "`key`'s recovery key is `recovery` and/or its
//!   recovery friends are `friends`". Made at setup (and again after each
//!   move to a new key), shared at meetings and carried into groups with
//!   `Create` / `Add`. In a group, the **first** cert for a key counts and
//!   never changes, so someone who later holds the phone can't swap in their
//!   own recovery key.
//! - [`KeyChangeCancel`]: the old key cancels a pending friends-signed
//!   rotation or revocation during its 48-hour wait.

use super::{min_recovery_friends, RecordError};
use crate::{signing_bytes, Domain, ProtocolVersion, Record, RecordKind};
use firl_types::{PublicKey, Signature};
use serde::{Deserialize, Serialize};

/// The signed part of a [`RecoveryCert`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecoveryBody {
    /// Protocol version (signed).
    pub version: ProtocolVersion,
    /// The identity (device) key this is about.
    pub key: PublicKey,
    /// The recovery public key (from the printed words / QR), if set up.
    pub recovery: Option<PublicKey>,
    /// Chosen recovery friends, strictly increasing; empty, or at least
    /// [`MIN_RECOVERY_FRIENDS`] (a majority of them, at least 3, can move
    /// the key after 48 h: `recovery_friends_needed`, ADR 0050).
    pub friends: Vec<PublicKey>,
    /// When (unix seconds).
    pub created_at: u64,
}

impl RecoveryBody {
    /// The bytes `key` (and `recovery`) sign.
    pub fn signing_bytes(&self) -> Vec<u8> {
        signing_bytes(Domain::RecoveryCert, self.version, self)
    }
}

/// "How `key` can be recovered", signed by `key` and by `recovery` (proving
/// the recovery secret exists and matches).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecoveryCert {
    /// What is certified.
    pub body: RecoveryBody,
    /// `key`'s signature.
    pub sig_key: Signature,
    /// `recovery`'s signature: present exactly when `recovery` is.
    pub sig_recovery: Option<Signature>,
}

impl RecoveryCert {
    /// Signs a cert: `key_sign` with the device key, `recovery_sign` with the
    /// recovery key (called only if `body.recovery` is set).
    pub fn sign<E>(
        body: RecoveryBody,
        key_sign: impl FnOnce(&[u8]) -> Result<Signature, E>,
        recovery_sign: impl FnOnce(&[u8]) -> Result<Signature, E>,
    ) -> Result<Self, E> {
        let bytes = body.signing_bytes();
        let sig_key = key_sign(&bytes)?;
        let sig_recovery = match body.recovery {
            Some(_) => Some(recovery_sign(&bytes)?),
            None => None,
        };
        Ok(RecoveryCert {
            body,
            sig_key,
            sig_recovery,
        })
    }

    /// Version supported; something to recover with; no key appears twice
    /// (the key itself can't be its own recovery key or friend); friends
    /// strictly increasing and either none or at least 3; every signature
    /// valid.
    pub fn verify(&self) -> Result<(), RecordError> {
        let b = &self.body;
        b.version.check().map_err(RecordError::Version)?;
        if b.recovery.is_none() && b.friends.is_empty() {
            return Err(RecordError::Malformed("no way to recover"));
        }
        if !b.friends.is_empty() && b.friends.len() < min_recovery_friends() {
            return Err(RecordError::Malformed("too few recovery friends"));
        }
        if !b.friends.windows(2).all(|w| w[0] < w[1]) {
            return Err(RecordError::Malformed("friends not strictly increasing"));
        }
        if b.friends.contains(&b.key) || b.recovery == Some(b.key) {
            return Err(RecordError::Malformed("a key can't recover itself"));
        }
        if b.recovery.is_some_and(|r| b.friends.contains(&r)) {
            return Err(RecordError::Malformed("recovery key is also a friend"));
        }
        let bytes = b.signing_bytes();
        if !firl_crypto::is_valid(&b.key, &bytes, &self.sig_key) {
            return Err(RecordError::BadSignature);
        }
        match (b.recovery, &self.sig_recovery) {
            (None, None) => Ok(()),
            (Some(r), Some(sig)) if firl_crypto::is_valid(&r, &bytes, sig) => Ok(()),
            (None, Some(_)) => Err(RecordError::Malformed("recovery signature without a key")),
            _ => Err(RecordError::BadSignature),
        }
    }
}

impl Record for RecoveryCert {
    const KIND: RecordKind = RecordKind::RecoveryCert;
    fn version(&self) -> ProtocolVersion {
        self.body.version
    }
}

/// "Stop any delayed change to `key`": signed by `key` itself, during the
/// waiting period of a friends-signed rotation or revocation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyChangeCancel {
    /// Protocol version (signed).
    pub version: ProtocolVersion,
    /// The key whose pending change is cancelled (and which signs).
    pub key: PublicKey,
    /// When (unix seconds).
    pub created_at: u64,
    /// `key`'s signature.
    pub sig: Signature,
}

impl KeyChangeCancel {
    /// Builds and signs a cancel with `key`.
    pub fn sign<E>(
        key: PublicKey,
        created_at: u64,
        key_sign: impl FnOnce(&[u8]) -> Result<Signature, E>,
    ) -> Result<Self, E> {
        let mut c = KeyChangeCancel {
            version: ProtocolVersion::CURRENT,
            key,
            created_at,
            sig: Signature([0; 64]),
        };
        c.sig = key_sign(&c.signing_bytes())?;
        Ok(c)
    }

    /// The bytes `key` signs.
    pub fn signing_bytes(&self) -> Vec<u8> {
        signing_bytes(
            Domain::KeyChangeCancel,
            self.version,
            &(self.key, self.created_at),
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

    /// Does this cancel a delayed change of `key` created at `created_at`
    /// and taking effect at `effective_at`? Yes if signed by that key during
    /// the wait: `created_at ≤ self.created_at < effective_at`.
    pub fn cancels(&self, key: PublicKey, created_at: u64, effective_at: u64) -> bool {
        self.key == key && created_at <= self.created_at && self.created_at < effective_at
    }
}

impl Record for KeyChangeCancel {
    const KIND: RecordKind = RecordKind::KeyChangeCancel;
    fn version(&self) -> ProtocolVersion {
        self.version
    }
}
