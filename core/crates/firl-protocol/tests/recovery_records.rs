//! Recovery certs and key-change cancels (roadmap 1.5, ADR 0023).

mod common;

use common::Key;
use firl_protocol::records::*;
use firl_protocol::{from_frame, to_frame, ProtocolVersion, Record, VersionError};

fn round_trips<R: Record + PartialEq + std::fmt::Debug>(r: &R) {
    let back: R = from_frame(&to_frame(r)).unwrap();
    assert_eq!(&back, r);
}

fn body(key: &Key, recovery: Option<&Key>, friends: &[&Key]) -> RecoveryBody {
    let mut f: Vec<_> = friends.iter().map(|k| k.pk).collect();
    f.sort();
    RecoveryBody {
        version: ProtocolVersion::CURRENT,
        key: key.pk,
        recovery: recovery.map(|r| r.pk),
        friends: f,
        created_at: 10,
    }
}

fn cert(b: RecoveryBody, key: &Key, recovery: &Key) -> RecoveryCert {
    RecoveryCert::sign(b, key.signer(), recovery.signer()).unwrap()
}

#[test]
fn recovery_cert_valid_and_round_trips() {
    let (a, r) = (Key::new(1), Key::new(2));
    let fr: Vec<Key> = (3..8).map(Key::new).collect();
    let fs: Vec<&Key> = fr.iter().collect();
    let c = cert(body(&a, Some(&r), &fs), &a, &r);
    c.verify().unwrap();
    round_trips(&c);
    // Friends only, no recovery key: fine too.
    let c = cert(body(&a, None, &fs[..3]), &a, &r);
    assert!(c.sig_recovery.is_none());
    c.verify().unwrap();
}

#[test]
fn recovery_cert_needs_both_signatures() {
    let (a, r, eve) = (Key::new(1), Key::new(2), Key::new(9));
    // Eve claims her recovery key protects Alice's identity.
    let forged = RecoveryCert::sign(body(&a, Some(&eve), &[]), eve.signer(), eve.signer()).unwrap();
    assert_eq!(forged.verify(), Err(RecordError::BadSignature));
    // Alice names a recovery key whose holder never signed.
    let unsigned = RecoveryCert::sign(body(&a, Some(&r), &[]), a.signer(), eve.signer()).unwrap();
    assert_eq!(unsigned.verify(), Err(RecordError::BadSignature));
    // Missing recovery signature.
    let mut c = cert(body(&a, Some(&r), &[]), &a, &r);
    c.sig_recovery = None;
    assert_eq!(c.verify(), Err(RecordError::BadSignature));
    // Swapping in another recovery key after signing breaks it.
    let mut c = cert(body(&a, Some(&r), &[]), &a, &r);
    c.body.recovery = Some(eve.pk);
    assert_eq!(c.verify(), Err(RecordError::BadSignature));
}

#[test]
fn malformed_recovery_certs_are_rejected() {
    let (a, r) = (Key::new(1), Key::new(2));
    let fr: Vec<Key> = (3..8).map(Key::new).collect();
    let fs: Vec<&Key> = fr.iter().collect();
    let malformed =
        |b: RecoveryBody| matches!(cert(b, &a, &r).verify(), Err(RecordError::Malformed(_)));
    assert!(malformed(body(&a, None, &[])), "nothing to recover with");
    assert!(malformed(body(&a, Some(&r), &fs[..2])), "too few friends");
    let mut unsorted = body(&a, Some(&r), &fs);
    unsorted.friends.swap(0, 1);
    assert!(malformed(unsorted));
    let mut twice = body(&a, Some(&r), &fs[..3]);
    twice.friends[1] = twice.friends[0];
    assert!(malformed(twice), "friend counted twice");
    assert!(
        malformed(body(&a, Some(&r), &[&a, fs[0], fs[1]])),
        "own friend"
    );
    assert!(
        malformed(body(&a, Some(&r), &[&r, fs[0], fs[1]])),
        "recovery key also a friend"
    );
    // Recovery signature without a recovery key.
    let mut c = cert(body(&a, None, &fs[..3]), &a, &r);
    c.sig_recovery = Some(c.sig_key);
    assert!(matches!(c.verify(), Err(RecordError::Malformed(_))));
}

#[test]
fn recovery_cert_from_a_newer_app_is_rejected() {
    let (a, r) = (Key::new(1), Key::new(2));
    let mut b = body(&a, Some(&r), &[]);
    b.version = ProtocolVersion(ProtocolVersion::CURRENT.0 + 1);
    let c = cert(b, &a, &r);
    assert!(matches!(
        c.verify(),
        Err(RecordError::Version(VersionError::TooNew(_)))
    ));
}

#[test]
fn cancel_valid_round_trips_and_forgery_is_rejected() {
    let (a, eve) = (Key::new(1), Key::new(9));
    let c = KeyChangeCancel::sign(a.pk, 100, a.signer()).unwrap();
    c.verify().unwrap();
    round_trips(&c);
    let forged = KeyChangeCancel::sign(a.pk, 100, eve.signer()).unwrap();
    assert_eq!(forged.verify(), Err(RecordError::BadSignature));
    let mut moved = c.clone();
    moved.created_at = 101;
    assert_eq!(moved.verify(), Err(RecordError::BadSignature));
}

#[test]
fn cancel_only_counts_during_the_wait() {
    let (a, b) = (Key::new(1), Key::new(2));
    let at = |t| KeyChangeCancel::sign(a.pk, t, a.signer()).unwrap();
    // A change created at 100, taking effect at 200.
    assert!(!at(99).cancels(a.pk, 100, 200), "before the change existed");
    assert!(at(100).cancels(a.pk, 100, 200));
    assert!(at(199).cancels(a.pk, 100, 200));
    assert!(!at(200).cancels(a.pk, 100, 200), "too late");
    assert!(!at(150).cancels(b.pk, 100, 200), "another key's change");
}

#[test]
fn new_kinds_and_labels_are_distinct() {
    assert_eq!(RecoveryCert::KIND as u8, 11);
    assert_eq!(KeyChangeCancel::KIND as u8, 12);
    // A cancel frame is not a recovery cert.
    let a = Key::new(1);
    let c = KeyChangeCancel::sign(a.pk, 1, a.signer()).unwrap();
    assert!(from_frame::<RecoveryCert>(&to_frame(&c)).is_err());
}
