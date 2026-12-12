//! Property tests over the new records' frames: random single-byte changes
//! never panic, and anything still accepted re-encodes to the same bytes and
//! only verifies if it is the original record.

mod common;

use common::Key;
use firl_protocol::records::*;
use firl_protocol::{from_frame, to_frame, ProtocolVersion, Record};
use proptest::prelude::*;

fn check_mutation<R: Record + PartialEq + Clone>(
    original: &R,
    verify: impl Fn(&R) -> bool,
    i: usize,
    b: u8,
) -> Result<(), TestCaseError> {
    let mut frame = to_frame(original);
    let i = i % frame.len();
    frame[i] = b;
    if let Ok(r) = from_frame::<R>(&frame) {
        prop_assert_eq!(to_frame(&r), frame);
        if r != *original {
            prop_assert!(!verify(&r), "a changed record must not verify");
        }
    }
    Ok(())
}

fn friends_rotation() -> KeyRotation {
    let keys: Vec<Key> = (1..=5).map(Key::new).collect();
    let mut friends: Vec<_> = keys[2..5].iter().map(|k| k.pk).collect();
    friends.sort();
    let body = RotationBody {
        version: ProtocolVersion::CURRENT,
        old: keys[0].pk,
        new: keys[1].pk,
        created_at: 77,
        authority: Authority::Friends(friends),
    };
    KeyRotation::sign(body, |k, b| {
        keys.iter().find(|x| x.pk == k).unwrap().sign(b)
    })
    .unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(100))]

    #[test]
    fn mutated_rotation_frames(i in any::<usize>(), b in any::<u8>()) {
        let r = friends_rotation();
        check_mutation(&r, |r| r.verify().is_ok(), i, b)?;
    }

    #[test]
    fn mutated_vote_frames(i in any::<usize>(), b in any::<u8>()) {
        let (a, t) = (Key::new(1), Key::new(2));
        let v = RemovalVote::sign(GroupId([3; 32]), a.pk, t.pk, 5, a.signer()).unwrap();
        check_mutation(&v, |v| v.verify().is_ok(), i, b)?;
    }

    #[test]
    fn mutated_unfriend_frames(i in any::<usize>(), b in any::<u8>()) {
        let (a, t) = (Key::new(1), Key::new(2));
        let r = ContactRevocation::sign(a.pk, t.pk, 5, a.signer()).unwrap();
        check_mutation(&r, |r| r.verify().is_ok(), i, b)?;
    }

    #[test]
    fn mutated_approval_revocation_frames(i in any::<usize>(), b in any::<u8>()) {
        let (m, k, c) = (Key::new(1), Key::new(2), Key::new(3));
        let r = ApprovalRevocation::sign(m.pk, k.pk, c.pk, 5, m.signer()).unwrap();
        check_mutation(&r, |r| r.verify().is_ok(), i, b)?;
    }

    #[test]
    fn mutated_guardianship_end_frames(i in any::<usize>(), b in any::<u8>()) {
        let (m, k) = (Key::new(1), Key::new(2));
        let r = GuardianshipEnd::sign(m.pk, k.pk, 5, m.signer()).unwrap();
        check_mutation(&r, |r| r.verify().is_ok(), i, b)?;
    }
}
