//! `KeyRotation` and `KeyRevocation` (roadmap 1.3): valid, forged and
//! not-yet-effective cases for every authority.

mod common;

use common::Key;
use firl_protocol::records::*;
use firl_protocol::{from_frame, to_frame, ProtocolVersion, VersionError};
use firl_types::{PublicKey, Signature};
use std::convert::Infallible;

/// Alice (old phone), her new phone, recovery key, mum, and five friends.
struct People {
    old: Key,
    new: Key,
    recovery: Key,
    mum: Key,
    friends: Vec<Key>,
    mallory: Key,
}

fn people() -> People {
    People {
        old: Key::new(1),
        new: Key::new(2),
        recovery: Key::new(3),
        mum: Key::new(4),
        friends: (10..15).map(Key::new).collect(),
        mallory: Key::new(99),
    }
}

impl People {
    fn all(&self) -> Vec<&Key> {
        let mut v = vec![
            &self.old,
            &self.new,
            &self.recovery,
            &self.mum,
            &self.mallory,
        ];
        v.extend(self.friends.iter());
        v
    }

    /// Signs as whichever test key matches.
    fn sign_as(&self, k: PublicKey, b: &[u8]) -> Result<Signature, Infallible> {
        self.all().into_iter().find(|x| x.pk == k).unwrap().sign(b)
    }

    /// Three friends, sorted as the record requires.
    fn three_friends(&self) -> Vec<PublicKey> {
        let mut ks: Vec<_> = self.friends[..3].iter().map(|k| k.pk).collect();
        ks.sort();
        ks
    }

    /// The version a record with this authority is written under: the
    /// 24-word path ended in version 3 (ADR 0069), so its records here are
    /// version 2, as they were before.
    fn version_for(authority: &Authority) -> ProtocolVersion {
        match authority {
            Authority::RecoveryKey(_) => ProtocolVersion(2),
            _ => ProtocolVersion::CURRENT,
        }
    }

    fn rotation(&self, authority: Authority) -> KeyRotation {
        let body = RotationBody {
            version: Self::version_for(&authority),
            old: self.old.pk,
            new: self.new.pk,
            created_at: 1_000,
            authority,
        };
        KeyRotation::sign(body, |k, b| self.sign_as(k, b)).unwrap()
    }

    fn revocation(&self, authority: Authority) -> KeyRevocation {
        let body = RevocationBody {
            version: Self::version_for(&authority),
            key: self.old.pk,
            created_at: 1_000,
            authority,
        };
        KeyRevocation::sign(body, |k, b| self.sign_as(k, b)).unwrap()
    }

    fn authorities(&self) -> Vec<Authority> {
        vec![
            Authority::Device,
            Authority::RecoveryKey(self.recovery.pk),
            Authority::Friends(self.three_friends()),
            Authority::Parent(self.mum.pk),
            Authority::Words(self.recovery.pk),
        ]
    }
}

// ───────────────────────── KeyRotation ─────────────────────────

#[test]
fn rotation_is_valid_for_every_authority() {
    let p = people();
    for a in p.authorities() {
        let r = p.rotation(a.clone());
        assert_eq!(r.verify(), Ok(()), "{a:?}");
        let back: KeyRotation = from_frame(&to_frame(&r)).unwrap();
        assert_eq!(back, r);
    }
}

#[test]
fn words_move_waits_48_hours_and_only_the_recovery_key_signs_it() {
    // ADR 0069: a words move is signed by R alone and waits as Friends do.
    let p = people();
    let r = p.rotation(Authority::Words(p.recovery.pk));
    assert_eq!(r.effective_at(), 1_000 + SOCIAL_RECOVERY_DELAY_SECS);
    assert_eq!(r.authority_sigs.len(), 1);
    // Mallory's signature doesn't stand for R.
    let mut forged = r.clone();
    forged.authority_sigs = vec![p.mallory.sign(&forged.body.signing_bytes()).unwrap()];
    assert_eq!(forged.verify(), Err(RecordError::BadSignature));
}

#[test]
fn words_move_by_the_old_key_itself_is_malformed() {
    // An authority can't be one of the keys the record is about.
    let p = people();
    let body = RotationBody {
        version: ProtocolVersion::CURRENT,
        old: p.old.pk,
        new: p.new.pk,
        created_at: 1_000,
        authority: Authority::Words(p.old.pk),
    };
    let r = KeyRotation::sign(body, |k, b| p.sign_as(k, b));
    assert!(r.is_err() || r.unwrap().verify().is_err());
}

#[test]
fn rotation_signed_by_someone_else_is_rejected() {
    // Mallory claims Alice's recovery key and signs as it.
    let p = people();
    let mut r = p.rotation(Authority::RecoveryKey(p.recovery.pk));
    r.authority_sigs = vec![p.mallory.sign(&r.body.signing_bytes()).unwrap()];
    assert_eq!(r.verify(), Err(RecordError::BadSignature));
}

#[test]
fn rotation_to_a_key_the_signer_does_not_hold_is_rejected() {
    // The recovery key moves Alice to Mallory's key, but Mallory's key never
    // signed: the new-key signature is missing.
    let p = people();
    let mut r = p.rotation(Authority::RecoveryKey(p.recovery.pk));
    r.body.new = p.mallory.pk;
    r.authority_sigs = vec![p.recovery.sign(&r.body.signing_bytes()).unwrap()];
    assert_eq!(r.verify(), Err(RecordError::BadSignature));
}

#[test]
fn rotation_altered_after_signing_is_rejected() {
    let p = people();
    let mut r = p.rotation(Authority::Device);
    r.body.created_at += 1;
    assert_eq!(r.verify(), Err(RecordError::BadSignature));
}

#[test]
fn rotation_with_too_few_friends_is_rejected() {
    let p = people();
    let mut two = p.three_friends();
    two.pop();
    let r = p.rotation(Authority::Friends(two));
    assert!(matches!(r.verify(), Err(RecordError::Malformed(_))));
}

#[test]
fn rotation_with_a_friend_counted_twice_is_rejected() {
    let p = people();
    let f = p.three_friends();
    let r = p.rotation(Authority::Friends(vec![f[0], f[0], f[1]]));
    assert!(matches!(r.verify(), Err(RecordError::Malformed(_))));
    // Unsorted lists are refused too (one encoding per record).
    let r = p.rotation(Authority::Friends(vec![f[2], f[1], f[0]]));
    assert!(matches!(r.verify(), Err(RecordError::Malformed(_))));
}

#[test]
fn rotation_vouched_for_by_its_own_keys_is_rejected() {
    // The new key can't be its own "recovery key", and the old key can't be
    // one of the "friends".
    let p = people();
    let r = p.rotation(Authority::RecoveryKey(p.new.pk));
    assert!(matches!(r.verify(), Err(RecordError::Malformed(_))));
    let mut fs = vec![p.old.pk, p.friends[0].pk, p.friends[1].pk];
    fs.sort();
    let r = p.rotation(Authority::Friends(fs));
    assert!(matches!(r.verify(), Err(RecordError::Malformed(_))));
}

#[test]
fn rotation_to_the_same_or_an_invalid_key_is_rejected() {
    let p = people();
    let mut r = p.rotation(Authority::Device);
    r.body.new = r.body.old;
    assert!(matches!(r.verify(), Err(RecordError::Malformed(_))));
    let mut r = p.rotation(Authority::Device);
    r.body.new = PublicKey([0x05; 33]);
    assert!(matches!(r.verify(), Err(RecordError::Malformed(_))));
}

#[test]
fn rotation_with_missing_signatures_is_rejected() {
    let p = people();
    let mut r = p.rotation(Authority::Friends(p.three_friends()));
    r.authority_sigs.pop();
    assert!(matches!(r.verify(), Err(RecordError::Malformed(_))));
}

#[test]
fn friends_rotation_waits_48_hours() {
    let p = people();
    let r = p.rotation(Authority::Friends(p.three_friends()));
    assert_eq!(r.effective_at(), 1_000 + SOCIAL_RECOVERY_DELAY_SECS);
    assert!(!r.is_effective_at(1_000));
    assert!(!r.is_effective_at(1_000 + SOCIAL_RECOVERY_DELAY_SECS - 1));
    assert!(r.is_effective_at(1_000 + SOCIAL_RECOVERY_DELAY_SECS));
}

#[test]
fn recovery_key_and_parent_rotations_are_immediate() {
    let p = people();
    for a in [
        Authority::Device,
        Authority::RecoveryKey(p.recovery.pk),
        Authority::Parent(p.mum.pk),
    ] {
        let r = p.rotation(a);
        assert!(r.is_effective_at(1_000));
        assert!(!r.is_effective_at(999), "not before it was signed");
    }
}

#[test]
fn rotation_from_a_newer_app_is_rejected() {
    let p = people();
    let mut body = p.rotation(Authority::Device).body;
    body.version = ProtocolVersion(ProtocolVersion::CURRENT.0 + 1);
    let r = KeyRotation::sign(body, |k, b| p.sign_as(k, b)).unwrap();
    assert!(matches!(
        r.verify(),
        Err(RecordError::Version(VersionError::TooNew(_)))
    ));
}

// ───────────────────────── KeyRevocation ─────────────────────────

#[test]
fn revocation_is_valid_for_every_authority() {
    let p = people();
    for a in p.authorities() {
        let r = p.revocation(a.clone());
        assert_eq!(r.verify(), Ok(()), "{a:?}");
        let back: KeyRevocation = from_frame(&to_frame(&r)).unwrap();
        assert_eq!(back, r);
    }
}

#[test]
fn revocation_forged_by_a_stranger_is_rejected() {
    // Mallory tries to kill Alice's key by pretending to be her parent.
    let p = people();
    let mut r = p.revocation(Authority::Parent(p.mum.pk));
    r.sigs = vec![p.mallory.sign(&r.body.signing_bytes()).unwrap()];
    assert_eq!(r.verify(), Err(RecordError::BadSignature));
    // Or swaps the target after Mum signed for someone else.
    let mut r = p.revocation(Authority::Parent(p.mum.pk));
    r.body.key = p.friends[0].pk;
    assert_eq!(r.verify(), Err(RecordError::BadSignature));
}

#[test]
fn revocation_with_bad_friend_list_is_rejected() {
    let p = people();
    let f = p.three_friends();
    let r = p.revocation(Authority::Friends(f[..2].to_vec()));
    assert!(matches!(r.verify(), Err(RecordError::Malformed(_))));
    let mut with_target = vec![p.old.pk, f[0], f[1]];
    with_target.sort();
    let r = p.revocation(Authority::Friends(with_target));
    assert!(matches!(r.verify(), Err(RecordError::Malformed(_))));
}

#[test]
fn friends_revocation_waits_48_hours_others_are_immediate() {
    let p = people();
    let r = p.revocation(Authority::Friends(p.three_friends()));
    assert!(!r.is_effective_at(1_000 + SOCIAL_RECOVERY_DELAY_SECS - 1));
    assert!(r.is_effective_at(1_000 + SOCIAL_RECOVERY_DELAY_SECS));
    let r = p.revocation(Authority::RecoveryKey(p.recovery.pk));
    assert_eq!(r.effective_at(), 1_000);
}

#[test]
fn record_errors_display() {
    for e in [
        RecordError::Version(VersionError::TooOld(ProtocolVersion(0))),
        RecordError::Malformed("x"),
        RecordError::BadSignature,
    ] {
        assert!(!e.to_string().is_empty());
    }
}

#[test]
fn social_recovery_needs_a_majority_of_the_chosen_friends_at_least_three() {
    // K70, ADR 0050: 3 of 3, 4 or 5; 4 of 6 or 7; 5 of 8 or 9; 11 of 20.
    use firl_protocol::records::recovery_friends_needed as needed;
    let table = [
        (3, 3),
        (4, 3),
        (5, 3),
        (6, 4),
        (7, 4),
        (8, 5),
        (9, 5),
        (20, 11),
    ];
    for (chosen, n) in table {
        assert_eq!(needed(chosen), n, "{chosen} chosen");
    }
}

proptest::proptest! {
    #[test]
    fn the_friends_needed_are_the_smallest_majority_of_at_least_three(chosen in 3usize..10_000) {
        use firl_protocol::records::{recovery_friends_needed as needed, MIN_RECOVERY_FRIENDS};
        let n = needed(chosen);
        proptest::prop_assert!(n <= chosen);
        proptest::prop_assert!(n >= MIN_RECOVERY_FRIENDS);
        proptest::prop_assert!(2 * n > chosen, "a majority");
        // Smallest such number: one fewer is either below 3 or not a majority.
        proptest::prop_assert!(n - 1 < MIN_RECOVERY_FRIENDS || 2 * (n - 1) <= chosen);
        // Two disjoint groups of friends can never both reach it.
        proptest::prop_assert!(2 * n > chosen);
    }
}

/// ADR 0069 part 7: version 3 ends the 24-word path. A version 3 rotation or
/// revocation that uses `RecoveryKey` is refused, while version 2 ones still
/// verify, so old logs replay as they did.
#[test]
fn a_version_3_record_with_the_24_word_path_is_refused() {
    let p = people();
    let mut r = p.rotation(Authority::RecoveryKey(p.recovery.pk));
    r.body.version = ProtocolVersion::CURRENT;
    r.authority_sigs = vec![p.recovery.sign(&r.body.signing_bytes()).unwrap()];
    r.new_key_sig = p.new.sign(&r.body.signing_bytes()).unwrap();
    assert!(matches!(r.verify(), Err(RecordError::Malformed(_))));
    let mut rv = p.revocation(Authority::RecoveryKey(p.recovery.pk));
    rv.body.version = ProtocolVersion::CURRENT;
    rv.sigs = vec![p.recovery.sign(&rv.body.signing_bytes()).unwrap()];
    assert!(matches!(rv.verify(), Err(RecordError::Malformed(_))));
    // The same record under version 2 is still valid.
    assert_eq!(
        p.rotation(Authority::RecoveryKey(p.recovery.pk)).verify(),
        Ok(())
    );
}
