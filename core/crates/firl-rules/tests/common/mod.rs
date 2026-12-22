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
#[derive(Clone)]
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
        recovery: vec![],
        moves: Vec::new(),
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

use firl_protocol::records::{
    Authority, KeyChange, KeyRevocation, KeyRotation, RecoveryBody, RecoveryCert, RevocationBody,
    RotationBody,
};

/// Signs with whichever of `keys` matches.
pub fn sign_as<'a>(
    keys: &'a [&'a Key],
) -> impl FnMut(PublicKey, &[u8]) -> Result<Signature, Infallible> + 'a {
    move |pk, bytes| {
        keys.iter()
            .find(|k| k.pk == pk)
            .expect("a signer for every key")
            .sign(bytes)
    }
}

/// `key`'s recovery cert naming `recovery` and `friends`.
pub fn recovery_cert(key: &Key, recovery: Option<&Key>, friends: &[&Key]) -> RecoveryCert {
    let mut f: Vec<PublicKey> = friends.iter().map(|k| k.pk).collect();
    f.sort();
    let body = RecoveryBody {
        version: ProtocolVersion::CURRENT,
        key: key.pk,
        recovery: recovery.map(|r| r.pk),
        friends: f,
        created_at: 0,
    };
    RecoveryCert::sign(body, key.signer(), |b| recovery.unwrap().sign(b)).unwrap()
}

/// "old → new" under `authority`, signed by `signers` (authority keys) and `new`.
pub fn rotation(
    old: &Key,
    new: &Key,
    at: u64,
    authority: Authority,
    signers: &[&Key],
    new_recovery: Option<RecoveryCert>,
) -> KeyChange {
    // The 24-word path ended in version 3 (ADR 0069): its moves are version 2,
    // as they were before, so old logs of this shape still replay.
    let version = match authority {
        Authority::RecoveryKey(_) => ProtocolVersion(2),
        _ => ProtocolVersion::CURRENT,
    };
    let body = RotationBody {
        version,
        old: old.pk,
        new: new.pk,
        created_at: at,
        authority,
    };
    let mut all: Vec<&Key> = signers.to_vec();
    all.push(new);
    all.push(old);
    KeyChange::Rotation {
        rotation: KeyRotation::sign(body, sign_as(&all)).unwrap(),
        recovery: new_recovery,
    }
}

/// "`key` is dead" under `authority`, signed by `signers`.
pub fn revocation(key: &Key, at: u64, authority: Authority, signers: &[&Key]) -> KeyChange {
    let body = RevocationBody {
        version: ProtocolVersion::CURRENT,
        key: key.pk,
        created_at: at,
        authority,
    };
    let mut all: Vec<&Key> = signers.to_vec();
    all.push(key);
    KeyChange::Revocation(KeyRevocation::sign(body, sign_as(&all)).unwrap())
}

/// A group founded by `founder` with `members`, carrying `recovery` certs.
pub fn create_with_recovery(
    founder: &Key,
    members: &[&Key],
    recovery: Vec<RecoveryCert>,
) -> (GroupId, Envelope) {
    let (g, env) = create(founder, members, "Pizza");
    let Body::Create {
        name,
        salt,
        members,
        certs,
        guardians,
        approvals,
        ..
    } = env.body
    else {
        unreachable!()
    };
    let body = Body::Create {
        name,
        salt,
        members,
        certs,
        guardians,
        approvals,
        recovery,
        moves: Vec::new(),
    };
    (g, msg(founder, g, 1, &[], 1, body))
}

/// A chat message whose "ciphertext" is just `text` (the rules never look
/// inside).
pub fn chat(text: &str) -> firl_protocol::records::Body {
    firl_protocol::records::Body::Chat(firl_protocol::records::Sealed {
        session: [0; 32],
        ciphertext: text.as_bytes().to_vec(),
    })
}

/// The "texts" of a group's applied chats (see [`chat`]).
pub fn texts(group: &firl_rules::Group) -> Vec<String> {
    group
        .chats()
        .into_iter()
        .map(|(_, _, s)| String::from_utf8(s.ciphertext.clone()).unwrap())
        .collect()
}
