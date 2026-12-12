//! `MetCert`: proof that two people met in person, signed by both.

use crate::{signing_bytes, Domain, ProtocolVersion, Record, RecordKind};
use firl_types::{PublicKey, Signature};
use serde::{Deserialize, Serialize};

/// The statement both people sign: "a and b met".
/// `a` is always the smaller key, so both phones build identical bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CertBody {
    /// Protocol version this meeting was signed under.
    pub version: ProtocolVersion,
    /// The smaller of the two keys.
    pub a: PublicKey,
    /// The larger of the two keys.
    pub b: PublicKey,
    /// `a`'s one-time nonce from its QR code.
    pub nonce_a: [u8; 16],
    /// `b`'s one-time nonce from its QR code.
    pub nonce_b: [u8; 16],
    /// When they met (unix seconds).
    pub met_at: u64,
}

impl CertBody {
    /// The bytes both people sign.
    pub fn signing_bytes(&self) -> Vec<u8> {
        signing_bytes(Domain::MetCert, self.version, self)
    }
}

/// Proof that two people met, signed by both of them.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MetCert {
    /// What was signed.
    pub body: CertBody,
    /// `a`'s signature over the body.
    pub sig_a: Signature,
    /// `b`'s signature over the body.
    pub sig_b: Signature,
}

impl MetCert {
    /// Supported version, keys in canonical order, both signatures valid.
    pub fn verify(&self) -> bool {
        let bytes = self.body.signing_bytes();
        self.body.version.is_supported()
            && self.body.a < self.body.b
            && firl_crypto::is_valid(&self.body.a, &bytes, &self.sig_a)
            && firl_crypto::is_valid(&self.body.b, &bytes, &self.sig_b)
    }

    /// Does this cert say `x` and `y` met (in either order)?
    pub fn connects(&self, x: PublicKey, y: PublicKey) -> bool {
        (self.body.a == x && self.body.b == y) || (self.body.a == y && self.body.b == x)
    }
}

impl Record for MetCert {
    const KIND: RecordKind = RecordKind::MetCert;
    fn version(&self) -> ProtocolVersion {
        self.body.version
    }
}
