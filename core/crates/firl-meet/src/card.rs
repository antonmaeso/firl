//! What each phone tells the other inside the Noise channel.

use crate::MeetError;
use firl_protocol::records::{DeviceKeys, EndpointCert};
use firl_types::PublicKey;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Longest attestation read, in bytes.
const MAX_ATTESTATION: usize = 16 * 1024;

/// Longest name read, in bytes (40 characters of up to 4 bytes each).
pub const MAX_PROFILE_NAME: usize = 160;

/// Largest photo read, in bytes: a small JPEG (the app sends 256 × 256).
/// With the attestation it keeps a card inside one Noise message.
pub const MAX_PHOTO: usize = 32 * 1024;

/// What someone calls themselves, and their photo, as their phone sends them
/// at a meeting (ADR 0065). Only the person met sees it.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    /// The name they chose; empty if none. The receiver cleans it before
    /// showing it.
    pub name: String,
    /// A JPEG; empty if none.
    pub photo: Vec<u8>,
}

impl std::fmt::Debug for Profile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Profile(..)")
    }
}

impl Profile {
    /// Is it within the limits: a name of at most [`MAX_PROFILE_NAME`]
    /// bytes, and no photo or a JPEG of at most [`MAX_PHOTO`] bytes? Only
    /// JPEG is accepted, so a phone decodes nothing else from a stranger.
    pub fn is_valid(&self) -> bool {
        self.name.len() <= MAX_PROFILE_NAME
            && (self.photo.is_empty() || (self.photo.len() <= MAX_PHOTO && is_jpeg(&self.photo)))
    }
}

/// Does `bytes` start and end like a JPEG (SOI marker, EOI marker)? Not a
/// full check: the phone's decoder reads the rest.
pub fn is_jpeg(bytes: &[u8]) -> bool {
    bytes.len() >= 4 && bytes.starts_with(&[0xFF, 0xD8, 0xFF]) && bytes.ends_with(&[0xFF, 0xD9])
}

/// Who a phone is: sent encrypted, in Noise messages 2 and 3.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Card {
    /// The identity key's endpoint cert: must name the endpoint talking.
    pub cert: EndpointCert,
    /// The identity key's Olm keys (ADR 0024).
    pub device_keys: DeviceKeys,
    /// Proof that the identity key is in secure hardware (PLAN.md 3.4):
    /// an Android Key Attestation chain in `firl-attest`'s format (ADR
    /// 0060); empty from dev phones with software keys.
    pub attestation: Vec<u8>,
    /// Their name and photo (ADR 0065): shown next to the emoji, and kept
    /// with the contact once both confirm.
    pub profile: Profile,
}

impl std::fmt::Debug for Card {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Card(..)")
    }
}

impl Card {
    /// The identity key, if everything checks out: versions, both
    /// signatures, the same identity in both records, the endpoint the
    /// connection authenticated, and the attestation.
    pub fn check(
        &self,
        endpoint: &[u8; 32],
        attestation: Attestation,
    ) -> Result<PublicKey, MeetError> {
        let key = self.cert.identity;
        if self.device_keys.key != key
            || self.cert.verify().is_err()
            || self.device_keys.verify().is_err()
            || self.attestation.len() > MAX_ATTESTATION
            || !self.profile.is_valid()
        {
            return Err(MeetError::BadCard);
        }
        if &self.cert.endpoint != endpoint {
            return Err(MeetError::WrongEndpoint);
        }
        if !attestation.check(&key, &self.attestation) {
            return Err(MeetError::Attestation);
        }
        Ok(key)
    }
}

/// How a phone checks the other's key attestation (PLAN.md 3.4, decided:
/// required in release builds, off in dev builds). The check itself is
/// handed in (ADR 0060: `firl-attest` in `firl-node`), so this crate needs
/// no certificate code.
#[derive(Clone)]
pub struct Attestation(Arc<Check>);

/// A check of a card's identity key and attestation bytes.
type Check = dyn Fn(&PublicKey, &[u8]) -> bool + Send + Sync;

impl Attestation {
    /// Refuses every card: what a release build asks before it knows how
    /// to check (a phone that couldn't check its own key never meets).
    pub fn required() -> Attestation {
        Attestation(Arc::new(|_, _| false))
    }

    /// The card's attestation must pass `check` (given the card's
    /// identity key and its attestation bytes).
    pub fn with(check: impl Fn(&PublicKey, &[u8]) -> bool + Send + Sync + 'static) -> Attestation {
        Attestation(Arc::new(check))
    }

    /// **Dev only:** no attestation needed (emulators, software keys).
    #[cfg(any(test, feature = "dev"))]
    pub fn off() -> Attestation {
        Attestation(Arc::new(|_, _| true))
    }

    /// Does `proof` attest `key`?
    pub fn check(&self, key: &PublicKey, proof: &[u8]) -> bool {
        (self.0)(key, proof)
    }
}

impl std::fmt::Debug for Attestation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Attestation")
    }
}
