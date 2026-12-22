//! Chains built here, signed with test keys, under a test root; plus the
//! real Google roots.

use super::*;
use firl_ports::{DeviceSigner, SoftwareSigner};
use p256::ecdsa::{signature::Signer, SigningKey};

// ---- a small DER writer ----------------------------------------------

fn len(n: usize) -> Vec<u8> {
    if n < 0x80 {
        vec![n as u8]
    } else if n < 0x100 {
        vec![0x81, n as u8]
    } else {
        vec![0x82, (n >> 8) as u8, n as u8]
    }
}

fn tlv(tag: &[u8], content: &[u8]) -> Vec<u8> {
    let mut out = tag.to_vec();
    out.extend(len(content.len()));
    out.extend(content);
    out
}

fn seq(parts: &[Vec<u8>]) -> Vec<u8> {
    tlv(&[0x30], &parts.concat())
}

fn set(parts: &[Vec<u8>]) -> Vec<u8> {
    tlv(&[0x31], &parts.concat())
}

fn int(n: u64) -> Vec<u8> {
    let mut b: Vec<u8> = n
        .to_be_bytes()
        .into_iter()
        .skip_while(|b| *b == 0)
        .collect();
    if b.first().is_none_or(|f| f & 0x80 != 0) {
        b.insert(0, 0);
    }
    tlv(&[0x02], &b)
}

fn enumerated(n: u8) -> Vec<u8> {
    tlv(&[0x0a], &[n])
}

fn oct(b: &[u8]) -> Vec<u8> {
    tlv(&[0x04], b)
}

fn oid(b: &[u8]) -> Vec<u8> {
    tlv(&[0x06], b)
}

fn boolean(b: bool) -> Vec<u8> {
    tlv(&[0x01], &[if b { 0xff } else { 0 }])
}

fn bits(b: &[u8]) -> Vec<u8> {
    let mut c = vec![0];
    c.extend(b);
    tlv(&[0x03], &c)
}

/// `[n]` EXPLICIT.
fn explicit(n: u32, inner: Vec<u8>) -> Vec<u8> {
    if n < 31 {
        return tlv(&[0xa0 | n as u8], &inner);
    }
    let mut tag = vec![0xbf];
    let mut groups = vec![(n & 0x7f) as u8];
    let mut m = n >> 7;
    while m > 0 {
        groups.insert(0, (m & 0x7f) as u8 | 0x80);
        m >>= 7;
    }
    tag.extend(groups);
    tlv(&tag, &inner)
}

fn name(cn: &str) -> Vec<u8> {
    seq(&[set(&[seq(&[
        oid(&[0x55, 0x04, 0x03]),
        tlv(&[0x0c], cn.as_bytes()),
    ])])])
}

fn ec_spki(point: &[u8], curve: &[u8]) -> Vec<u8> {
    seq(&[
        seq(&[oid(cert::oid::EC_PUBLIC_KEY), oid(curve)]),
        bits(point),
    ])
}

fn key_spki(sk: &SigningKey) -> Vec<u8> {
    let point = sk.verifying_key().to_sec1_point(false);
    ec_spki(point.as_bytes(), cert::oid::P256)
}

/// The time of every check in these tests: 2026-12-20 00:00 UTC.
const NOW: u64 = 1_797_724_800;
/// When the test keys are made (before every test certificate's dates
/// begin and while the default intermediates are valid): 2025-06-01.
const CREATED: u64 = 1_748_736_000;

/// A certificate for `spki`, signed by `by`, valid 2025 to 2035.
fn cert(
    serial: u64,
    issuer: &str,
    subject: &str,
    spki: &[u8],
    ext: Option<&[u8]>,
    by: &SigningKey,
) -> Vec<u8> {
    cert_valid(
        serial,
        issuer,
        subject,
        spki,
        ext,
        by,
        ("250101000000Z", "350101000000Z"),
    )
}

/// A certificate with the given validity: UTCTime or GeneralizedTime
/// strings, as the DER writes them.
fn cert_valid(
    serial: u64,
    issuer: &str,
    subject: &str,
    spki: &[u8],
    ext: Option<&[u8]>,
    by: &SigningKey,
    (not_before, not_after): (&str, &str),
) -> Vec<u8> {
    let alg = seq(&[oid(cert::oid::ECDSA_SHA256)]);
    let time = |s: &str| {
        let tag = if s.len() == 13 { 0x17 } else { 0x18 };
        tlv(&[tag], s.as_bytes())
    };
    let validity = seq(&[time(not_before), time(not_after)]);
    let mut tbs = vec![
        explicit(0, int(2)),
        int(serial),
        alg.clone(),
        name(issuer),
        validity,
        name(subject),
        spki.to_vec(),
    ];
    if let Some(e) = ext {
        tbs.push(explicit(
            3,
            seq(&[seq(&[oid(cert::oid::KEY_DESCRIPTION), oct(e)])]),
        ));
    }
    let tbs = seq(&tbs);
    let sig: p256::ecdsa::Signature = by.sign(&tbs);
    seq(&[tbs, alg, bits(sig.to_der().as_bytes())])
}

// ---- the attestation extension ----------------------------------------

#[derive(Clone)]
struct Kd {
    version: u64,
    att_level: u8,
    km_level: u8,
    challenge: Vec<u8>,
    origin: u64,
    algorithm: u64,
    curve: u64,
    purposes: Vec<u64>,
    no_auth: bool,
    user_auth: bool,
    root_of_trust: Option<(Vec<u8>, bool, u8)>,
    app: (Vec<&'static [u8]>, Vec<&'static [u8]>),
    /// Creation time in milliseconds, as the Keystore writes it; `None`
    /// leaves it out.
    creation: Option<u64>,
}

const OUR_APP: &[u8] = b"dev.firl";
const OUR_SIGNER: &[u8] = &[0xab; 32];

impl Default for Kd {
    fn default() -> Kd {
        Kd {
            version: 300,
            att_level: 1,
            km_level: 1,
            challenge: CHALLENGE.to_vec(),
            origin: 0,
            algorithm: 3,
            curve: 1,
            purposes: vec![2],
            no_auth: false,
            user_auth: true,
            root_of_trust: Some((vec![0x11; 32], true, 0)),
            app: (vec![OUR_APP], vec![OUR_SIGNER]),
            creation: Some(CREATED * 1000),
        }
    }
}

impl Kd {
    fn der(&self) -> Vec<u8> {
        let app = seq(&[
            set(&self
                .app
                .0
                .iter()
                .map(|p| seq(&[oct(p), int(7)]))
                .collect::<Vec<_>>()),
            set(&self.app.1.iter().map(|d| oct(d)).collect::<Vec<_>>()),
        ]);
        let mut sw = vec![explicit(709, oct(&app))];
        if let Some(ms) = self.creation {
            sw.push(explicit(701, int(ms)));
        }
        let software = seq(&sw);
        let mut hw = vec![
            explicit(
                1,
                set(&self.purposes.iter().map(|p| int(*p)).collect::<Vec<_>>()),
            ),
            explicit(2, int(self.algorithm)),
            explicit(3, int(256)),
            explicit(10, int(self.curve)),
        ];
        if self.no_auth {
            hw.push(explicit(503, tlv(&[0x05], &[])));
        }
        if self.user_auth {
            hw.push(explicit(504, int(3)));
            hw.push(explicit(505, int(300)));
        }
        hw.push(explicit(702, int(self.origin)));
        if let Some((key, locked, state)) = &self.root_of_trust {
            hw.push(explicit(
                704,
                seq(&[
                    oct(key),
                    boolean(*locked),
                    enumerated(*state),
                    oct(&[0x22; 32]),
                ]),
            ));
        }
        seq(&[
            int(self.version),
            enumerated(self.att_level),
            int(300),
            enumerated(self.km_level),
            oct(&self.challenge),
            oct(&[]),
            software,
            seq(&hw),
        ])
    }
}

// ---- chains ------------------------------------------------------------

fn sk(n: u8) -> SigningKey {
    SigningKey::from_slice(&[n; 32]).unwrap()
}

struct Setup {
    root: SigningKey,
    batch: SigningKey,
    identity: PublicKey,
    identity_point: Vec<u8>,
}

fn setup() -> Setup {
    let signer = SoftwareSigner::generate();
    let identity = signer.public_key();
    let vk = p256::ecdsa::VerifyingKey::from_sec1_bytes(identity.as_bytes()).unwrap();
    Setup {
        root: sk(1),
        batch: sk(2),
        identity,
        identity_point: vk.to_sec1_point(false).as_bytes().to_vec(),
    }
}

impl Setup {
    fn chain(&self, kd: &Kd) -> Vec<Vec<u8>> {
        let leaf_spki = ec_spki(&self.identity_point, cert::oid::P256);
        vec![
            cert(
                10,
                "batch",
                "Android Keystore Key",
                &leaf_spki,
                Some(&kd.der()),
                &self.batch,
            ),
            cert(2, "root", "batch", &key_spki(&self.batch), None, &self.root),
            cert(1, "root", "root", &key_spki(&self.root), None, &self.root),
        ]
    }

    fn policy(&self) -> Policy {
        Policy {
            anchors: Anchors::none().with("test root", key_spki(&self.root)),
            app: Some(AppId {
                packages: [OUR_APP.to_vec()].into(),
                signatures: [OUR_SIGNER.to_vec()].into(),
            }),
            os_keys: Vec::new(),
            revoked: BTreeSet::new(),
        }
    }

    fn check(&self, kd: &Kd) -> Result<Verified, Refusal> {
        let proof = encode_android(&self.chain(kd)).unwrap();
        verify(&self.policy(), &self.identity, &proof, NOW)
    }
}

// ---- tests -------------------------------------------------------------

#[test]
fn a_hardware_key_made_by_firl_is_accepted() {
    let s = setup();
    let v = s.check(&Kd::default()).unwrap();
    assert_eq!(v.level, Level::TrustedEnvironment);
    assert_eq!(v.root, "test root");
    assert!(v.stock_os);
    let strongbox = Kd {
        att_level: 2,
        km_level: 2,
        ..Kd::default()
    };
    assert_eq!(s.check(&strongbox).unwrap().level, Level::StrongBox);
}

#[test]
fn googles_roots_are_built_in_and_their_signatures_check_out() {
    // Real data: the RSA-4096 root (PKCS#1 v1.5, SHA-256) and the P-384
    // root (ECDSA, SHA-384) are self-signed.
    for der in [GOOGLE_RSA_ROOT, GOOGLE_EC_ROOT] {
        let c = Cert::parse(der).unwrap();
        assert!(c.signed_by(c.spki));
        let mut forged = der.to_vec();
        let at = forged.len() - 5;
        forged[at] ^= 1;
        let f = Cert::parse(&forged).unwrap();
        assert!(
            !f.signed_by(f.spki),
            "a changed signature must not check out"
        );
    }
    assert_eq!(Anchors::google().keys.len(), 2);
    // Both roots are valid today (their own dates, read from the bytes).
    for der in [GOOGLE_RSA_ROOT, GOOGLE_EC_ROOT] {
        let (not_before, not_after) = Cert::parse(der).unwrap().validity.unwrap();
        assert!(not_before <= NOW as i64 && NOW as i64 <= not_after);
    }
}

#[test]
fn a_chain_from_an_unknown_root_is_refused() {
    let s = setup();
    let proof = encode_android(&s.chain(&Kd::default())).unwrap();
    assert_eq!(
        verify(&Policy::google(), &s.identity, &proof, NOW),
        Err(Refusal::UnknownRoot)
    );
}

/// 🔒 A tampered certificate, or names that don't chain, are refused.
#[test]
fn a_broken_chain_is_refused() {
    let s = setup();
    let mut chain = s.chain(&Kd::default());
    // Flip a byte inside the leaf's signed part (its subject name).
    let at = chain[0].windows(8).position(|w| w == b"Keystore").unwrap();
    chain[0][at] ^= 1;
    let proof = encode_android(&chain).unwrap();
    assert_eq!(
        verify(&s.policy(), &s.identity, &proof, NOW),
        Err(Refusal::BrokenChain)
    );

    let mut chain = s.chain(&Kd::default());
    chain[1] = cert(2, "root", "other", &key_spki(&s.batch), None, &s.root);
    let proof = encode_android(&chain).unwrap();
    assert_eq!(
        verify(&s.policy(), &s.identity, &proof, NOW),
        Err(Refusal::BrokenChain)
    );
}

/// 🔒 Someone with a genuine hardware key signs a fake certificate below
/// it, for a software key that claims to be in hardware.
#[test]
fn a_fake_leaf_signed_by_a_genuine_hardware_key_is_refused() {
    let s = setup();
    let genuine = sk(9);
    let genuine_leaf = cert(
        10,
        "batch",
        "Android Keystore Key",
        &key_spki(&genuine),
        Some(&Kd::default().der()),
        &s.batch,
    );
    let leaf_spki = ec_spki(&s.identity_point, cert::oid::P256);
    let fake = cert(
        11,
        "Android Keystore Key",
        "fake",
        &leaf_spki,
        Some(&Kd::default().der()),
        &genuine,
    );
    let mut chain = vec![fake, genuine_leaf];
    chain.extend(s.chain(&Kd::default()).into_iter().skip(1));
    let proof = encode_android(&chain).unwrap();
    assert_eq!(
        verify(&s.policy(), &s.identity, &proof, NOW),
        Err(Refusal::NoAttestation)
    );
}

/// 🔒 Someone else's genuine proof, sent with your key, is refused.
#[test]
fn a_proof_for_another_key_is_refused() {
    let s = setup();
    let proof = encode_android(&s.chain(&Kd::default())).unwrap();
    let other = SoftwareSigner::generate().public_key();
    assert_eq!(
        verify(&s.policy(), &other, &proof, NOW),
        Err(Refusal::OtherKey)
    );
}

/// 🔒 A CA certificate outside its dates (expired, or not yet valid) is
/// refused: an expired intermediate or root must not vouch for a key.
#[test]
fn an_expired_or_not_yet_valid_ca_is_refused() {
    let s = setup();
    let chain = s.chain(&Kd::default());
    let spki_batch = key_spki(&s.batch);
    let spki_root = key_spki(&s.root);
    let cases = [
        // The batch certificate expired in 2021 / is not valid until 2040.
        ("batch", ("200101000000Z", "210101000000Z"), 1),
        ("batch", ("400101000000Z", "500101000000Z"), 1),
        // The root certificate expired.
        ("root", ("200101000000Z", "210101000000Z"), 2),
    ];
    for (name, dates, at) in cases {
        let mut chain = chain.clone();
        chain[at] = if name == "batch" {
            cert_valid(2, "root", "batch", &spki_batch, None, &s.root, dates)
        } else {
            cert_valid(1, "root", "root", &spki_root, None, &s.root, dates)
        };
        let proof = encode_android(&chain).unwrap();
        assert_eq!(
            verify(&s.policy(), &s.identity, &proof, NOW),
            Err(Refusal::Expired),
            "{name} {dates:?}"
        );
    }
}

/// 🔒 A phone may send an old copy of a root whose dates have run out. A
/// root we hold a copy of is judged by our copy, so the old one passes
/// (the root is trusted by its key, not by its phone-sent dates). When our
/// copy is expired, the chain is refused.
#[test]
fn a_root_is_judged_by_our_own_copy_of_its_dates() {
    let s = setup();
    let spki_root = key_spki(&s.root);
    let mut chain = s.chain(&Kd::default());
    // The phone's copy of the root: expired in 2021.
    chain[2] = cert_valid(
        1,
        "root",
        "root",
        &spki_root,
        None,
        &s.root,
        ("200101000000Z", "210101000000Z"),
    );
    let proof = encode_android(&chain).unwrap();
    let ours = |not_before: i64, not_after: i64| Anchors {
        keys: vec![(
            "test root".into(),
            spki_root.clone(),
            Some((not_before, not_after)),
        )],
    };
    let mut policy = s.policy();
    policy.anchors = ours(1_700_000_000, 2_000_000_000);
    assert!(verify(&policy, &s.identity, &proof, NOW).is_ok());

    policy.anchors = ours(1_500_000_000, 1_600_000_000);
    assert_eq!(
        verify(&policy, &s.identity, &proof, NOW),
        Err(Refusal::Expired)
    );
}

/// A key made while its chain was valid stays accepted after the chain
/// expires (remote provisioning gives short-lived intermediates). Without
/// the creation time, the check is as of now and refuses it.
#[test]
fn a_key_made_while_its_chain_was_valid_stays_accepted() {
    let s = setup();
    let spki_batch = key_spki(&s.batch);
    let expired = ("250101000000Z", "260601000000Z");
    let chain_with = |creation: Option<u64>| {
        let kd = Kd {
            creation,
            ..Kd::default()
        };
        let mut chain = s.chain(&kd);
        chain[1] = cert_valid(2, "root", "batch", &spki_batch, None, &s.root, expired);
        encode_android(&chain).unwrap()
    };
    let p = s.policy();
    assert!(verify(&p, &s.identity, &chain_with(Some(CREATED * 1000)), NOW).is_ok());
    assert_eq!(
        verify(&p, &s.identity, &chain_with(None), NOW),
        Err(Refusal::Expired)
    );
    // A creation time after now is no later than now.
    assert_eq!(
        verify(&p, &s.identity, &chain_with(Some((NOW + 10) * 1000)), NOW),
        Err(Refusal::Expired)
    );
}

/// The CA's dates are inclusive: valid at both ends, refused a second
/// outside them.
#[test]
fn a_ca_is_valid_exactly_between_its_dates() {
    let s = setup();
    let spki_batch = key_spki(&s.batch);
    let kd = Kd {
        creation: Some(NOW * 1000),
        ..Kd::default()
    };
    let mut chain = s.chain(&kd);
    chain[1] = cert_valid(
        2,
        "root",
        "batch",
        &spki_batch,
        None,
        &s.root,
        ("261220000000Z", "261220000000Z"),
    );
    let proof = encode_android(&chain).unwrap();
    let p = s.policy();
    assert!(verify(&p, &s.identity, &proof, NOW).is_ok());
    // Judged as of the creation time (NOW): one second before it, refused.
    assert_eq!(
        verify(&p, &s.identity, &proof, NOW - 1),
        Err(Refusal::Expired)
    );
    // Checked later, the key still counts: it was made while valid.
    assert!(verify(&p, &s.identity, &proof, NOW + 1).is_ok());
}

/// A CA whose dates can't be read is refused (it can't be shown valid).
#[test]
fn a_ca_with_unreadable_dates_is_refused() {
    let s = setup();
    let mut chain = s.chain(&Kd::default());
    chain[1] = cert_valid(
        2,
        "root",
        "batch",
        &key_spki(&s.batch),
        None,
        &s.root,
        ("2612200000Z", "350101000000Z"),
    );
    let proof = encode_android(&chain).unwrap();
    assert_eq!(
        verify(&s.policy(), &s.identity, &proof, NOW),
        Err(Refusal::Malformed)
    );
}

/// The leaf's dates are not checked: Android writes unreliable ones
/// (ADR 0060). An expired leaf under a valid chain is still accepted;
/// revocation is the check for it.
#[test]
fn an_expired_leaf_is_not_checked_for_dates() {
    let s = setup();
    let leaf = cert_valid(
        10,
        "batch",
        "Android Keystore Key",
        &ec_spki(&s.identity_point, cert::oid::P256),
        Some(&Kd::default().der()),
        &s.batch,
        ("200101000000Z", "210101000000Z"),
    );
    let mut chain = s.chain(&Kd::default());
    chain[0] = leaf;
    let proof = encode_android(&chain).unwrap();
    assert!(verify(&s.policy(), &s.identity, &proof, NOW).is_ok());
}

#[test]
fn a_revoked_certificate_is_refused() {
    let s = setup();
    let proof = encode_android(&s.chain(&Kd::default())).unwrap();
    let mut policy = s.policy();
    policy.revoked.insert("2".into());
    assert_eq!(
        verify(&policy, &s.identity, &proof, NOW),
        Err(Refusal::Revoked)
    );
}

/// 🔒 Every way the hardware says "not good enough" is refused.
#[test]
fn what_the_hardware_says_must_be_right() {
    let s = setup();
    let cases: Vec<(Kd, Refusal)> = vec![
        (
            Kd {
                km_level: 0,
                ..Kd::default()
            },
            Refusal::Software,
        ),
        (
            Kd {
                att_level: 0,
                ..Kd::default()
            },
            Refusal::Software,
        ),
        (
            Kd {
                version: 2,
                ..Kd::default()
            },
            Refusal::TooOld,
        ),
        (
            Kd {
                challenge: b"other".to_vec(),
                ..Kd::default()
            },
            Refusal::WrongChallenge,
        ),
        (
            Kd {
                origin: 2,
                ..Kd::default()
            },
            Refusal::WrongKind,
        ), // imported
        (
            Kd {
                algorithm: 1,
                ..Kd::default()
            },
            Refusal::WrongKind,
        ), // RSA
        (
            Kd {
                curve: 2,
                ..Kd::default()
            },
            Refusal::WrongKind,
        ),
        (
            Kd {
                purposes: vec![0, 1],
                ..Kd::default()
            },
            Refusal::WrongKind,
        ),
        (
            Kd {
                no_auth: true,
                ..Kd::default()
            },
            Refusal::NoUserAuth,
        ),
        (
            Kd {
                user_auth: false,
                ..Kd::default()
            },
            Refusal::NoUserAuth,
        ),
        (
            Kd {
                root_of_trust: None,
                ..Kd::default()
            },
            Refusal::UntrustedOs,
        ),
        (
            Kd {
                root_of_trust: Some((vec![0x11; 32], false, 0)),
                ..Kd::default()
            },
            Refusal::UntrustedOs,
        ),
        (
            Kd {
                root_of_trust: Some((vec![0x11; 32], true, 2)),
                ..Kd::default()
            },
            Refusal::UntrustedOs,
        ),
        (
            Kd {
                root_of_trust: Some((vec![0x33; 32], true, 1)),
                ..Kd::default()
            },
            Refusal::UntrustedOs,
        ),
        (
            Kd {
                app: (vec![b"evil.app"], vec![OUR_SIGNER]),
                ..Kd::default()
            },
            Refusal::OtherApp,
        ),
        (
            Kd {
                app: (vec![OUR_APP], vec![&[0xcd; 32]]),
                ..Kd::default()
            },
            Refusal::OtherApp,
        ),
    ];
    for (kd, want) in cases {
        assert_eq!(s.check(&kd), Err(want));
    }
}

#[test]
fn another_os_is_accepted_only_if_the_policy_lists_its_boot_key() {
    let s = setup();
    let graphene = Kd {
        root_of_trust: Some((vec![0x33; 32], true, 1)),
        ..Kd::default()
    };
    let proof = encode_android(&s.chain(&graphene)).unwrap();
    let mut policy = s.policy();
    policy.os_keys.push(vec![0x33; 32]);
    let v = verify(&policy, &s.identity, &proof, NOW).unwrap();
    assert!(!v.stock_os);
}

#[test]
fn the_own_check_skips_the_app_and_reports_it() {
    let s = setup();
    let kd = Kd {
        app: (vec![b"other.app"], vec![&[1; 32]]),
        ..Kd::default()
    };
    let proof = encode_android(&s.chain(&kd)).unwrap();
    let mut policy = s.policy();
    policy.app = None;
    let v = verify(&policy, &s.identity, &proof, NOW).unwrap();
    assert!(v.app.packages.contains(b"other.app".as_slice()));
    // The same app is then asked of others.
    let ours = verify(&policy.clone().for_app(v.app), &s.identity, &proof, NOW);
    assert!(ours.is_ok());
}

#[test]
fn proofs_that_cannot_be_read_are_refused() {
    let s = setup();
    let id = &s.identity;
    let p = s.policy();
    assert_eq!(verify(&p, id, &[], NOW), Err(Refusal::Missing));
    let good = encode_android(&s.chain(&Kd::default())).unwrap();
    for bad in [
        vec![2, 1, 0, 0],                   // another kind
        vec![1, 0],                         // no certificates
        vec![1, 9],                         // too many
        good[..good.len() - 1].to_vec(),    // cut short
        [good.clone(), vec![0]].concat(),   // trailing byte
        vec![1, 1, 0, 3, 0x30, 0x01, 0x00], // not a certificate
    ] {
        assert_eq!(
            verify(&p, id, &bad, NOW),
            Err(Refusal::Malformed),
            "{bad:?}"
        );
    }
    let big = vec![0u8; MAX_PROOF + 1];
    assert_eq!(verify(&p, id, &big, NOW), Err(Refusal::Malformed));
    assert!(encode_android(&[]).is_none());
    assert!(encode_android(&vec![vec![0]; MAX_CHAIN + 1]).is_none());
    assert!(encode_android(&[vec![0; 70_000]]).is_none());
}

/// No byte change makes it panic (the fuzz target goes further).
#[test]
fn every_single_byte_change_is_read_without_panicking() {
    let s = setup();
    let good = encode_android(&s.chain(&Kd::default())).unwrap();
    let p = s.policy();
    for i in 0..good.len() {
        let mut b = good.clone();
        b[i] ^= 0x41;
        let _ = verify(&p, &s.identity, &b, NOW);
    }
}

#[test]
fn the_verifier_interface_runs_the_same_check() {
    let s = setup();
    let proof = encode_android(&s.chain(&Kd::default())).unwrap();
    let v: Box<dyn Verifier> = Box::new(AndroidKeyAttestation(s.policy()));
    assert!(v.verify(&s.identity, &proof, NOW).is_ok());
    assert_eq!(
        Refusal::Software.to_string(),
        "the key isn't in secure hardware"
    );
}

/// An Android 9 phone that kept its Android 8 key hardware (Keymaster 3,
/// attestation version 2) was told "Android 9 or later needed" (phone run
/// 2026-12-15, H3): the refusal names the hardware instead.
#[test]
fn too_old_names_the_key_hardware_not_the_android_version() {
    let text = Refusal::TooOld.to_string();
    assert!(text.contains("Keymaster 4"), "{text}");
    assert!(!text.contains("Android 9 or later needed"), "{text}");
}

// ---- RSA keys for the words exchange (ADR 0069) -----------------------

/// The 2048-bit test modulus (the same test key as firl-crypto's exchange
/// tests; no real key). Only its public part is used here.
const RSA_TEST_N: &str = "b6fa7dca6943750df6e7ac8827d224b04bd825f9e09a6cd2141c55852ec03ea999680c0a83add10bae7148125bf871b5bdd50fd1dcbe099f5691b2edb5414d4a957d6e97f42a22f3ccdcafe32c87400b31d92f1251be267c5e3ab8bd480275ab3a5f978196e2942465bb9925ca9010eb4640e9ba11d3f4259fb0f6cf5a81968a5a36179f099f93d4f23cb76c6756dde4bf1af47a60370c42564590a265369f3bb2786e72f2dad74cbc801c9b41a254ad23338a5cc1e20a9e2773dc13500c0049ab2fc22263cf79984df0f79585f28d4de2eddf6dcd41ac755b3b8127d7df18721917586acaa3ca10cd85bcfa5797343aefbb670e25b64c13a7596c0b1e3c15e3";

/// The challenge these test keys were made with.
const RSA_CHALLENGE: &[u8] = b"test/words-rsa-key";

fn rsa_n() -> Vec<u8> {
    (0..RSA_TEST_N.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&RSA_TEST_N[i..i + 2], 16).unwrap())
        .collect()
}

/// A DER INTEGER for an unsigned big-endian value.
fn uint(b: &[u8]) -> Vec<u8> {
    let mut v: Vec<u8> = b.iter().copied().skip_while(|x| *x == 0).collect();
    if v.first().is_some_and(|x| x & 0x80 != 0) {
        v.insert(0, 0);
    }
    tlv(&[0x02], &v)
}

/// The SubjectPublicKeyInfo of an RSA key (n, e).
fn rsa_spki(n: &[u8], e: u64) -> Vec<u8> {
    seq(&[
        seq(&[oid(cert::oid::RSA), tlv(&[0x05], &[])]),
        bits(&seq(&[uint(n), int(e)])),
    ])
}

/// The attestation of an RSA key: the fields a decryption key must have.
#[derive(Clone)]
struct RsaKd {
    challenge: Vec<u8>,
    att_level: u8,
    purposes: Vec<u64>,
    padding: Vec<u64>,
    key_size: u64,
    exponent: u64,
    no_auth: bool,
    user_auth: bool,
    auth_timeout: Option<u64>,
    active: Option<u64>,
    os_version: Option<u64>,
    creation: Option<u64>,
}

impl Default for RsaKd {
    fn default() -> RsaKd {
        RsaKd {
            challenge: RSA_CHALLENGE.to_vec(),
            att_level: 1,
            purposes: vec![3],
            padding: vec![1],
            key_size: 2048,
            exponent: 65537,
            no_auth: false,
            user_auth: true,
            auth_timeout: None,
            active: None,
            os_version: Some(110_000),
            creation: Some(CREATED * 1000),
        }
    }
}

impl RsaKd {
    fn der(&self) -> Vec<u8> {
        let app = seq(&[
            set(&[seq(&[oct(OUR_APP), int(7)])]),
            set(&[oct(OUR_SIGNER)]),
        ]);
        let mut sw = vec![explicit(709, oct(&app))];
        if let Some(ms) = self.creation {
            sw.push(explicit(701, int(ms)));
        }
        if let Some(v) = self.os_version {
            sw.push(explicit(705, int(v)));
        }
        let mut hw = vec![
            explicit(
                1,
                set(&self.purposes.iter().map(|p| int(*p)).collect::<Vec<_>>()),
            ),
            explicit(2, int(1)),
            explicit(3, int(self.key_size)),
            explicit(
                5,
                set(&self.padding.iter().map(|p| int(*p)).collect::<Vec<_>>()),
            ),
            explicit(200, int(self.exponent)),
        ];
        if let Some(a) = self.active {
            hw.push(explicit(400, int(a)));
        }
        if self.no_auth {
            hw.push(explicit(503, tlv(&[0x05], &[])));
        }
        if self.user_auth {
            hw.push(explicit(504, int(3)));
        }
        if let Some(t) = self.auth_timeout {
            hw.push(explicit(505, int(t)));
        }
        hw.push(explicit(702, int(0)));
        hw.push(explicit(
            704,
            seq(&[
                oct(&[0x11; 32]),
                boolean(true),
                enumerated(0),
                oct(&[0x22; 32]),
            ]),
        ));
        seq(&[
            int(300),
            enumerated(self.att_level),
            int(300),
            enumerated(self.att_level),
            oct(&self.challenge),
            oct(&[]),
            seq(&sw),
            seq(&hw),
        ])
    }
}

impl Setup {
    /// A chain whose leaf is the RSA key `spki`, made as `kd` says.
    fn rsa_chain(&self, kd: &RsaKd, spki: &[u8]) -> Vec<Vec<u8>> {
        vec![
            cert(
                10,
                "batch",
                "Android Keystore Key",
                spki,
                Some(&kd.der()),
                &self.batch,
            ),
            cert(2, "root", "batch", &key_spki(&self.batch), None, &self.root),
            cert(1, "root", "root", &key_spki(&self.root), None, &self.root),
        ]
    }

    fn check_rsa(&self, kd: &RsaKd, n: &[u8], e: u64) -> Result<Verified, Refusal> {
        let proof = encode_android(&self.rsa_chain(kd, &rsa_spki(n, e))).unwrap();
        verify_rsa_decrypt(&self.policy(), n, e, RSA_CHALLENGE, &proof, NOW)
    }
}

#[test]
fn a_decryption_key_in_hardware_made_by_firl_is_accepted() {
    let s = setup();
    let v = s.check_rsa(&RsaKd::default(), &rsa_n(), 65537).unwrap();
    assert_eq!(v.level, Level::TrustedEnvironment);
    assert_eq!(v.root, "test root");
}

#[test]
fn an_rsa_key_in_software_is_refused() {
    let s = setup();
    let kd = RsaKd {
        att_level: 0,
        ..RsaKd::default()
    };
    assert_eq!(s.check_rsa(&kd, &rsa_n(), 65537), Err(Refusal::Software));
}

#[test]
fn a_reused_or_other_challenge_is_refused() {
    let s = setup();
    let kd = RsaKd {
        challenge: b"firl/identity/1".to_vec(),
        ..RsaKd::default()
    };
    assert_eq!(
        s.check_rsa(&kd, &rsa_n(), 65537),
        Err(Refusal::WrongChallenge)
    );
}

#[test]
fn a_key_that_can_sign_or_use_padding_is_refused() {
    let s = setup();
    let sign = RsaKd {
        purposes: vec![2],
        ..RsaKd::default()
    };
    assert_eq!(s.check_rsa(&sign, &rsa_n(), 65537), Err(Refusal::WrongUse));
    let both = RsaKd {
        purposes: vec![2, 3],
        ..RsaKd::default()
    };
    assert_eq!(s.check_rsa(&both, &rsa_n(), 65537), Err(Refusal::WrongUse));
    let pkcs1 = RsaKd {
        padding: vec![2],
        ..RsaKd::default()
    };
    assert_eq!(s.check_rsa(&pkcs1, &rsa_n(), 65537), Err(Refusal::WrongUse));
}

#[test]
fn a_key_that_is_not_2048_bits_or_not_exponent_65537_is_refused() {
    let s = setup();
    let small = RsaKd {
        key_size: 1024,
        ..RsaKd::default()
    };
    assert_eq!(s.check_rsa(&small, &rsa_n(), 65537), Err(Refusal::WrongUse));
    let three = RsaKd {
        exponent: 3,
        ..RsaKd::default()
    };
    assert_eq!(s.check_rsa(&three, &rsa_n(), 65537), Err(Refusal::WrongUse));
    // A key whose exponent is 3 can't be offered as the firl key either.
    assert_eq!(
        s.check_rsa(&RsaKd::default(), &rsa_n(), 3),
        Err(Refusal::OtherKey)
    );
}

#[test]
fn a_key_that_needs_no_unlock_is_refused() {
    let s = setup();
    let open = RsaKd {
        no_auth: true,
        ..RsaKd::default()
    };
    assert_eq!(
        s.check_rsa(&open, &rsa_n(), 65537),
        Err(Refusal::NoUserAuth)
    );
    let no_type = RsaKd {
        user_auth: false,
        ..RsaKd::default()
    };
    assert_eq!(
        s.check_rsa(&no_type, &rsa_n(), 65537),
        Err(Refusal::NoUserAuth)
    );
}

#[test]
fn a_key_with_a_validity_window_is_refused() {
    let s = setup();
    let window = RsaKd {
        active: Some(1),
        ..RsaKd::default()
    };
    assert_eq!(
        s.check_rsa(&window, &rsa_n(), 65537),
        Err(Refusal::TimeWindow)
    );
}

#[test]
fn a_key_unlocked_for_a_while_is_refused_on_every_android() {
    let s = setup();
    for (timeout, os) in [
        (300, 90_000),
        (5, 90_000),
        (5, 100_000),
        (6, 100_000),
        (5, 110_000),
        (5, 130_000),
    ] {
        let key = RsaKd {
            auth_timeout: Some(timeout),
            os_version: Some(os),
            ..RsaKd::default()
        };
        assert_eq!(
            s.check_rsa(&key, &rsa_n(), 65537),
            Err(Refusal::TimeWindow),
            "timeout {timeout} on {os}"
        );
    }
}

#[test]
fn a_per_use_key_on_android_nine_or_ten_is_refused_as_too_old() {
    let s = setup();
    for os in [90_000, 100_000, 109_999] {
        let key = RsaKd {
            os_version: Some(os),
            ..RsaKd::default()
        };
        assert_eq!(
            s.check_rsa(&key, &rsa_n(), 65537),
            Err(Refusal::OsTooOld),
            "{os}"
        );
    }
}

#[test]
fn a_per_use_key_on_android_eleven_or_later_is_accepted() {
    let s = setup();
    for os in [110_000, 130_000] {
        let key = RsaKd {
            os_version: Some(os),
            ..RsaKd::default()
        };
        assert!(s.check_rsa(&key, &rsa_n(), 65537).is_ok(), "{os}");
    }
}

#[test]
fn a_key_with_no_android_version_is_refused_as_too_old() {
    let s = setup();
    let no_version = RsaKd {
        os_version: None,
        ..RsaKd::default()
    };
    assert_eq!(
        s.check_rsa(&no_version, &rsa_n(), 65537),
        Err(Refusal::OsTooOld)
    );
}

#[test]
fn a_proof_for_another_modulus_is_refused() {
    let s = setup();
    let mut other = rsa_n();
    other[255] ^= 2;
    // The phone's key is `rsa_n()`, but the owner was offered `other`.
    let proof =
        encode_android(&s.rsa_chain(&RsaKd::default(), &rsa_spki(&rsa_n(), 65537))).unwrap();
    assert_eq!(
        verify_rsa_decrypt(&s.policy(), &other, 65537, RSA_CHALLENGE, &proof, NOW),
        Err(Refusal::OtherKey)
    );
}

#[test]
fn an_rsa_proof_from_an_unknown_root_is_refused() {
    let s = setup();
    let mut policy = s.policy();
    policy.anchors = Anchors::none();
    let proof =
        encode_android(&s.rsa_chain(&RsaKd::default(), &rsa_spki(&rsa_n(), 65537))).unwrap();
    assert_eq!(
        verify_rsa_decrypt(&policy, &rsa_n(), 65537, RSA_CHALLENGE, &proof, NOW),
        Err(Refusal::UnknownRoot)
    );
}

#[test]
fn a_missing_or_identity_proof_is_refused_for_an_rsa_key() {
    let s = setup();
    assert_eq!(
        verify_rsa_decrypt(&s.policy(), &rsa_n(), 65537, RSA_CHALLENGE, &[], NOW),
        Err(Refusal::Missing)
    );
    // An identity-key chain doesn't prove an RSA key.
    assert!(s.check(&Kd::default()).is_ok());
    let proof = encode_android(&s.chain(&Kd::default())).unwrap();
    assert_eq!(
        verify_rsa_decrypt(&s.policy(), &rsa_n(), 65537, RSA_CHALLENGE, &proof, NOW),
        Err(Refusal::OtherKey)
    );
}
