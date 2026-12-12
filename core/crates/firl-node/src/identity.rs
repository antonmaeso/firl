//! The phone's identity: a P-256 key reached only through its
//! [`DeviceSigner`] (secure hardware on a phone).

use firl_ports::{DeviceSigner, SignError};
use firl_protocol::records::{Body, Envelope, GroupId};
use firl_types::{PublicKey, Signature};
use std::collections::BTreeMap;
use std::sync::Arc;

/// The phone's identity key, through its signer.
#[derive(Clone)]
pub struct Identity {
    signer: Arc<dyn DeviceSigner>,
}

impl Identity {
    /// An identity backed by `signer`.
    pub fn new(signer: Arc<dyn DeviceSigner>) -> Self {
        Identity { signer }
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
