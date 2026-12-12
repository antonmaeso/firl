//! A [`DeviceSigner`] whose key lives in ordinary memory.
//!
//! **Dev builds and tests only** (feature `dev`). A key in memory can be
//! copied, which is exactly what firl's hardware keys prevent (ADR 0002).
//! Release builds must never enable the `dev` feature.

use crate::{DeviceSigner, PublicKey, SignError, Signature};
use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature as EcdsaSignature, SigningKey};
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};

/// A software P-256 identity key for tests, simulators and emulators.
pub struct SoftwareSigner {
    key: SigningKey,
    public: PublicKey,
    locked: AtomicBool,
}

impl SoftwareSigner {
    /// A new random key from the operating system's secure random source.
    ///
    /// Panics if the OS can't provide randomness: carrying on would create a
    /// predictable key.
    pub fn generate() -> Self {
        loop {
            let mut secret = [0u8; 32];
            getrandom::fill(&mut secret).expect("OS random number generator unavailable");
            // Fails only for zero or values >= the curve order (~2^-128 chance).
            if let Some(s) = Self::from_secret(&secret) {
                return s;
            }
        }
    }

    /// A key from fixed secret bytes, so tests and seeded simulations are
    /// reproducible. `None` if the bytes are zero or not below the curve order.
    pub fn from_secret(secret: &[u8; 32]) -> Option<Self> {
        let key = SigningKey::from_slice(secret).ok()?;
        let point = key.verifying_key().to_sec1_point(true);
        let public = PublicKey(point.as_bytes().try_into().ok()?);
        Some(SoftwareSigner {
            key,
            public,
            locked: AtomicBool::new(false),
        })
    }

    /// Simulates the biometric reuse window expiring (`true`): `sign` then
    /// returns [`SignError::NeedsAuth`] until unlocked again.
    pub fn set_locked(&self, locked: bool) {
        self.locked.store(locked, Ordering::SeqCst);
    }
}

impl DeviceSigner for SoftwareSigner {
    fn public_key(&self) -> PublicKey {
        self.public
    }

    fn sign(&self, msg: &[u8]) -> Result<Signature, SignError> {
        if self.locked.load(Ordering::SeqCst) {
            return Err(SignError::NeedsAuth);
        }
        // RFC 6979 deterministic ECDSA over SHA-256, then low-S (ADR 0019).
        let sig: EcdsaSignature = self.key.sign(msg);
        let mut out = [0u8; firl_types::SIGNATURE_LEN];
        out.copy_from_slice(&sig.normalize_s().to_bytes());
        Ok(Signature(out))
    }
}

/// Shows only the public key, never the secret.
impl fmt::Debug for SoftwareSigner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SoftwareSigner")
            .field("public", &self.public)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_secrets_are_refused() {
        assert!(SoftwareSigner::from_secret(&[0; 32]).is_none());
        assert!(SoftwareSigner::from_secret(&[0xff; 32]).is_none());
    }

    #[test]
    fn same_secret_same_key() {
        let a = SoftwareSigner::from_secret(&[7; 32]).unwrap();
        let b = SoftwareSigner::from_secret(&[7; 32]).unwrap();
        assert_eq!(a.public_key(), b.public_key());
        assert_eq!(a.sign(b"x"), b.sign(b"x"), "RFC 6979 is deterministic");
    }

    #[test]
    fn generated_keys_differ() {
        assert_ne!(
            SoftwareSigner::generate().public_key(),
            SoftwareSigner::generate().public_key()
        );
    }

    #[test]
    fn debug_never_shows_the_secret() {
        let s = SoftwareSigner::from_secret(&[7; 32]).unwrap();
        let shown = format!("{s:?}");
        assert!(shown.contains("SoftwareSigner"));
        assert!(
            !shown.contains("key"),
            "secret field must not be printed: {shown}"
        );
    }
}
