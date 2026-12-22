//! A words move carried inside a `Create` or `Add` (K15, ADR 0031) must not
//! skip the 48-hour wait: carried moves are only for Device and RecoveryKey
//! authorities (`carried_rank`), so a words move is ignored there and the
//! entry that carries it is judged without it (ADR 0069, K220).

mod common;

use common::{met, msg, rotation, Key};
use firl_protocol::records::{Approval, Authority, Body, CarriedMove, GroupId, KeyRotation};
use firl_rules::Group;

/// A words move of `old` to `new` (signed by the recovery key `r`), dated
/// `created_at`, packaged as a carried move with no old cert.
fn carried_words(old: &Key, new: &Key, r: &Key, created_at: u64) -> CarriedMove {
    let mv = rotation(old, new, created_at, Authority::Words(r.pk), &[r], None);
    let rotation: KeyRotation = match mv {
        firl_protocol::records::KeyChange::Rotation { rotation, .. } => rotation,
        other => panic!("not a rotation: {other:?}"),
    };
    CarriedMove {
        rotation,
        old_cert: None,
    }
}

#[test]
fn a_words_move_carried_in_create_does_not_move_its_key() {
    // The group starts with a2 (the new key of a1, which isn't a member).
    let (a1, a2, b, c, r) = (
        Key::new(1),
        Key::new(21),
        Key::new(2),
        Key::new(3),
        Key::new(10),
    );
    let salt = [7u8; 16];
    let g = GroupId::derive(a2.pk, &salt, "Pizza");
    let members = vec![a2.pk, b.pk, c.pk];
    let mut sorted = members.clone();
    sorted.sort();
    let create = msg(
        &a2,
        g,
        1,
        &[],
        100,
        Body::Create {
            name: "Pizza".into(),
            salt,
            members: sorted,
            certs: vec![met(&a2, &b, 50), met(&a2, &c, 50), met(&b, &c, 50)],
            guardians: vec![],
            approvals: Vec::<Approval>::new(),
            recovery: vec![],
            moves: vec![carried_words(&a1, &a2, &r, 1)],
        },
    );
    let mut group = Group::new(g);
    group.insert(create).unwrap();
    assert!(group.is_active(a2.pk));
    // The carried move did nothing: a1 never became a member, and nothing moved.
    assert!(group.status(a1.pk).is_none());
}

#[test]
fn a_words_move_carried_in_add_does_not_move_its_key() {
    let (a1, a2, b, c, r) = (
        Key::new(1),
        Key::new(21),
        Key::new(2),
        Key::new(3),
        Key::new(10),
    );
    let (g, create) = common::create(&b, &[&b, &c], "Pizza");
    let mut group = Group::new(g);
    group.insert(create).unwrap();
    let add = msg(
        &b,
        g,
        2,
        &[],
        200,
        Body::Add {
            member: a2.pk,
            certs: vec![met(&a2, &b, 150), met(&a2, &c, 150)],
            guardians: vec![],
            approvals: vec![],
            recovery: vec![],
            moves: vec![carried_words(&a1, &a2, &r, 1)],
        },
    );
    assert_eq!(group.insert(add), Ok(()));
    assert!(group.is_active(a2.pk));
    assert!(group.status(a1.pk).is_none());
}
