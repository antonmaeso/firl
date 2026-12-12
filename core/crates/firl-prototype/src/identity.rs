//! Identity = an Ed25519 key pair generated on the phone.
//! There are no usernames or phone numbers, so nobody can be looked up.

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use std::fmt;

/// A public key. This is how everyone else knows you.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PublicId(pub [u8; 32]);

impl PublicId {
    /// Checks that `sig` is this key's signature over `msg`.
    pub fn verify(&self, msg: &[u8], sig: &Signature) -> bool {
        match VerifyingKey::from_bytes(&self.0) {
            Ok(key) => key.verify_strict(msg, sig).is_ok(),
            Err(_) => false,
        }
    }

    /// First 4 bytes as hex, for display.
    pub fn short(&self) -> String {
        self.0[..4].iter().map(|b| format!("{b:02x}")).collect()
    }
}

impl fmt::Debug for PublicId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PublicId({})", self.short())
    }
}

impl fmt::Display for PublicId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.short())
    }
}

/// The private half. Never leaves the phone.
#[derive(Clone)]
pub struct Identity {
    key: SigningKey,
}

/// `N` random bytes from the operating system's secure random source.
///
/// Panics if the OS cannot provide randomness: carrying on without it
/// would create predictable keys, so stopping is the safe choice.
pub(crate) fn random_bytes<const N: usize>() -> [u8; N] {
    let mut out = [0u8; N];
    getrandom::fill(&mut out).expect("OS random number generator unavailable");
    out
}

impl Identity {
    pub fn generate() -> Self {
        Identity {
            key: SigningKey::from_bytes(&random_bytes::<32>()),
        }
    }

    pub fn id(&self) -> PublicId {
        PublicId(self.key.verifying_key().to_bytes())
    }

    pub fn sign(&self, msg: &[u8]) -> Signature {
        self.key.sign(msg)
    }
}
