//! The phone's identity: a P-256 key reached only through its
//! [`DeviceSigner`] (secure hardware on a phone).

use firl_ports::{DeviceSigner, SignError};
use firl_protocol::records::{Body, Envelope, GroupId};
use firl_types::{PublicKey, Signature};
use std::collections::BTreeMap;
use std::sync::Arc;

/// The phone's identity key, through its signer, and the proof that the
/// key lives in secure hardware (shown at meetings, ADR 0060).
#[derive(Clone)]
pub struct Identity {
    signer: Arc<dyn DeviceSigner>,
    attestation: Arc<[u8]>,
}

impl Identity {
    /// An identity backed by `signer`, with no attestation (dev phones with
    /// software keys).
    pub fn new(signer: Arc<dyn DeviceSigner>) -> Self {
        Identity::attested(signer, Vec::new())
    }

    /// An identity backed by `signer` whose key `attestation` vouches for
    /// (`firl_attest`'s format).
    pub fn attested(signer: Arc<dyn DeviceSigner>, attestation: Vec<u8>) -> Self {
        Identity {
            signer,
            attestation: attestation.into(),
        }
    }

    /// The key's attestation (empty if none).
    pub fn attestation(&self) -> &[u8] {
        &self.attestation
    }

    /// The public key: how everyone else knows this phone.
    pub fn id(&self) -> PublicKey {
        self.signer.public_key()
    }

    /// Signs with the device key.
    pub fn sign(&self, msg: &[u8]) -> Result<Signature, SignError> {
        self.signer.sign(msg)
    }

    /// Signs a group message.
    pub fn envelope(
        &self,
        group: GroupId,
        seq: u64,
        deps: BTreeMap<PublicKey, u64>,
        sent_at: u64,
        body: Body,
    ) -> Result<Envelope, SignError> {
        Envelope::sign(self.id(), group, seq, deps, sent_at, body, |b| self.sign(b))
    }
}

/// Random bytes from the operating system.
pub(crate) fn random_bytes<const N: usize>() -> [u8; N] {
    let mut out = [0u8; N];
    getrandom::fill(&mut out).expect("OS random number generator unavailable");
    out
}
