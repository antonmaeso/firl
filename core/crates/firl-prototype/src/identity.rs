//! Identity = a P-256 key held by the phone's [`DeviceSigner`] (secure
//! hardware on a real phone; a [`SoftwareSigner`] in this prototype).
//! There are no usernames or phone numbers, so nobody can be looked up.

use firl_crypto::{PublicKey, Signature};
use firl_ports::{DeviceSigner, SignError, SoftwareSigner};
use firl_protocol::records::{Approval, Body, ContactRevocation, Envelope, GroupId};
use std::collections::BTreeMap;
use std::sync::Arc;

/// A public key. This is how everyone else knows you.
pub type PublicId = PublicKey;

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
        self.signer.public_key()
    }

    /// Signs with the device key. Fails if the device refuses (e.g. the user
    /// needs to authenticate first).
    pub fn sign(&self, msg: &[u8]) -> Result<Signature, SignError> {
        self.signer.sign(msg)
    }

    /// Signs group message number `seq`, having seen `deps`, at `sent_at`.
    /// Usually called through `Replica::compose`, which fills these in.
    pub fn envelope(
        &self,
        group: GroupId,
        seq: u64,
        deps: BTreeMap<PublicId, u64>,
        sent_at: u64,
        body: Body,
    ) -> Result<Envelope, SignError> {
        Envelope::sign(self.id(), group, seq, deps, sent_at, body, |b| self.sign(b))
    }

    /// Unfriends `other` at `now` (ADR 0005).
    pub fn unfriend(&self, other: PublicId, now: u64) -> Result<ContactRevocation, SignError> {
        ContactRevocation::sign(self.id(), other, now, |b| self.sign(b))
    }

    /// As a parent: approves `contact` for `child` at time `now`.
    pub fn approve(
        &self,
        child: PublicId,
        contact: PublicId,
        now: u64,
    ) -> Result<Approval, SignError> {
        Approval::sign(self.id(), child, contact, now, |b| self.sign(b))
    }
}
