//! What each phone tells the other inside the Noise channel.

use crate::MeetError;
use firl_protocol::records::{DeviceKeys, EndpointCert};
use firl_types::PublicKey;
use serde::{Deserialize, Serialize};

/// Longest attestation read, in bytes.
const MAX_ATTESTATION: usize = 16 * 1024;

/// Who a phone is: sent encrypted, in Noise messages 2 and 3.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Card {
    /// The identity key's endpoint cert: must name the endpoint talking.
    pub cert: EndpointCert,
    /// The identity key's Olm keys (ADR 0024).
    pub device_keys: DeviceKeys,
    /// Proof that the identity key is in secure hardware (PLAN.md 3.4).
    /// Empty until Phase 3 fills it in.
    pub attestation: Vec<u8>,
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
/// required in release builds, off in dev builds).
#[derive(Clone, Copy)]
pub struct Attestation(fn(&PublicKey, &[u8]) -> bool);

impl Attestation {
    /// Release builds: the key must be attested by secure hardware. The
    /// check itself comes with hardware keys (Phase 3); until then this
    /// refuses every card, so a release build can't meet anyone.
    pub fn required() -> Attestation {
        Attestation(|_, _| false)
    }

    /// **Dev only:** no attestation needed (emulators, software keys).
    #[cfg(any(test, feature = "dev"))]
    pub fn off() -> Attestation {
        Attestation(|_, _| true)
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
