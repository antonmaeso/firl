//! Identity = a P-256 key held by the phone's [`DeviceSigner`] (secure
//! hardware on a real phone; a [`SoftwareSigner`] in this prototype).
//! There are no usernames or phone numbers, so nobody can be looked up.

use firl_crypto::{PublicKey, Signature};
use firl_ports::{DeviceSigner, SignError, SoftwareSigner};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::sync::Arc;

/// A public key. This is how everyone else knows you.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PublicId(pub PublicKey);

impl PublicId {
    /// Checks that `sig` is this key's signature over `msg` (P-256, low S:
    /// the rules in `firl-crypto`).
    pub fn verify(&self, msg: &[u8], sig: &Signature) -> bool {
        firl_crypto::is_valid(&self.0, msg, sig)
    }

    /// The raw key bytes (SEC1 compressed).
    pub fn as_bytes(&self) -> &[u8] {
        self.0.as_bytes()
    }

    /// Four bytes as hex, for display.
    pub fn short(&self) -> String {
        self.0.short()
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

/// The private half, reached only through the [`DeviceSigner`]: the key
/// itself never leaves the signer.
#[derive(Clone)]
pub struct Identity {
    signer: Arc<dyn DeviceSigner>,
}

/// `N` random bytes from the operating system's secure random source.
///
/// Panics if the OS cannot provide randomness: carrying on without it
/// would create predictable values, so stopping is the safe choice.
pub(crate) fn random_bytes<const N: usize>() -> [u8; N] {
    let mut out = [0u8; N];
    getrandom::fill(&mut out).expect("OS random number generator unavailable");
    out
}

impl Identity {
    /// A new identity with a software key (prototype and tests only).
    pub fn generate() -> Self {
        Self::from_signer(Arc::new(SoftwareSigner::generate()))
    }

    /// An identity backed by any [`DeviceSigner`], e.g. one whose
    /// authentication can be switched off in a test.
    pub fn from_signer(signer: Arc<dyn DeviceSigner>) -> Self {
        Identity { signer }
    }

    pub fn id(&self) -> PublicId {
        PublicId(self.signer.public_key())
    }

    /// Signs with the device key. Fails if the device refuses (e.g. the user
    /// needs to authenticate first).
    pub fn sign(&self, msg: &[u8]) -> Result<Signature, SignError> {
        self.signer.sign(msg)
    }
}
