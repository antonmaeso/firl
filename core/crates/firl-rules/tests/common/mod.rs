//! A tiny software signer for record tests. `firl-protocol` never signs;
//! real code passes a `DeviceSigner` (`firl-ports`).

#![allow(dead_code)]

use firl_protocol::records::{CertBody, MetCert};
use firl_protocol::ProtocolVersion;
use firl_types::{PublicKey, Signature};
use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature as EcdsaSignature, SigningKey};
use std::convert::Infallible;

/// A test person with a P-256 key derived from `seed`.
pub struct Key {
    sk: SigningKey,
    pub pk: PublicKey,
}

impl Key {
    pub fn new(seed: u8) -> Key {
        let sk = SigningKey::from_slice(&[seed; 32]).unwrap();
        let pk = firl_crypto::parse_public_key(&sk.verifying_key().to_sec1_bytes()).unwrap();
        Key { sk, pk }
    }

    /// Canonical (low-S) signature, as every `DeviceSigner` must return.
    pub fn sign(&self, msg: &[u8]) -> Result<Signature, Infallible> {
        let sig: EcdsaSignature = self.sk.sign(msg);
        Ok(firl_crypto::signature_from_raw(&sig.to_bytes()).unwrap())
    }

    /// For closures that want `Fn(&[u8]) -> Result<..>`.
    pub fn signer(&self) -> impl Fn(&[u8]) -> Result<Signature, Infallible> + '_ {
        move |b| self.sign(b)
    }
}

/// A valid MetCert between `x` and `y`.
pub fn met(x: &Key, y: &Key, at: u64) -> MetCert {
    let (a, b) = if x.pk < y.pk { (x, y) } else { (y, x) };
    let body = CertBody {
        version: ProtocolVersion::CURRENT,
        a: a.pk,
        b: b.pk,
        nonce_a: [1; 16],
        nonce_b: [2; 16],
        met_at: at,
    };
    let bytes = body.signing_bytes();
    MetCert {
        sig_a: a.sign(&bytes).unwrap(),
        sig_b: b.sign(&bytes).unwrap(),
        body,
    }
}

use firl_protocol::records::{Body, Envelope, GroupId, GuardianBody, GuardianCert};
use std::collections::BTreeMap;

/// A group founded by `founder` with `members` (founder included), with
/// all-pairs MetCerts.
pub fn create(founder: &Key, members: &[&Key], name: &str) -> (GroupId, Envelope) {
    let salt = [7; 16];
    let group = GroupId::derive(founder.pk, &salt, name);
    let mut ids: Vec<PublicKey> = members.iter().map(|k| k.pk).collect();
    ids.sort();
    let mut certs = Vec::new();
    for (i, x) in members.iter().enumerate() {
        for y in &members[i + 1..] {
            certs.push(met(x, y, 1));
        }
    }
    let body = Body::Create {
        name: name.into(),
        salt,
        members: ids,
        certs,
        guardians: vec![],
        approvals: vec![],
    };
    let env = msg(founder, group, 1, &[], 1, body);
    (group, env)
}

/// Signs message `seq` by `k`, having seen `deps`.
pub fn msg(
    k: &Key,
    group: GroupId,
    seq: u64,
    deps: &[(&Key, u64)],
    sent_at: u64,
    body: Body,
) -> Envelope {
    let deps: BTreeMap<PublicKey, u64> = deps.iter().map(|(k, n)| (k.pk, *n)).collect();
    Envelope::sign(k.pk, group, seq, deps, sent_at, body, k.signer()).unwrap()
}

/// A guardian link from `parent` to `child`.
pub fn guardian(parent: &Key, child: &Key) -> GuardianCert {
    let body = GuardianBody {
        version: ProtocolVersion::CURRENT,
        parent: parent.pk,
        child: child.pk,
        created_at: 0,
        ends_at: None,
    };
    GuardianCert::sign(body, parent.signer(), child.signer()).unwrap()
}
