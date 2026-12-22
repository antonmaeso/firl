//! The words authority (ADR 0069): a move signed by the recovery key `R` of a
//! words cert (one that names chosen friends), after 48 hours, cancellable.

mod common;

use common::{create_with_recovery, msg, recovery_cert, rotation, Key};
use firl_protocol::records::{
    Authority, Body, GroupId, KeyChange, KeyChangeCancel, SOCIAL_RECOVERY_DELAY_SECS,
};
use firl_rules::{Group, Reject};
use proptest::prelude::*;

/// a, b, c in a group. a's recovery key is `r`; `friends` are a's chosen
/// friends (empty for a recovery-only cert, which the words path must refuse).
struct World {
    a: Key,
    b: Key,
    r: Key,
    g: GroupId,
    group: Group,
}

fn world(n_friends: u8) -> World {
    let (a, b, c, r) = (Key::new(1), Key::new(2), Key::new(3), Key::new(10));
    let friends: Vec<Key> = (11..11 + n_friends).map(Key::new).collect();
    let fr: Vec<&Key> = friends.iter().collect();
    let cert = recovery_cert(&a, Some(&r), &fr);
    let (g, create) = create_with_recovery(&a, &[&a, &b, &c], vec![cert]);
    let mut group = Group::new(g);
    group.insert(create).unwrap();
    World { a, b, r, g, group }
}

/// The new key `a2` for `a`, moved by `r` with the words at `created_at`.
fn words_move(w: &World, created_at: u64) -> (KeyChange, Key) {
    let a2 = Key::new(20);
    let auth = Authority::Words(w.r.pk);
    (rotation(&w.a, &a2, created_at, auth, &[&w.r], None), a2)
}

fn post(
    group: &mut Group,
    g: GroupId,
    by: &Key,
    seq: u64,
    deps: &[(&Key, u64)],
    at: u64,
    change: KeyChange,
) -> Result<(), Reject> {
    let r = group.insert(msg(by, g, seq, deps, at, Body::KeyChange(change)));
    assert!(
        group.matches_full_replay(),
        "incremental state != full replay"
    );
    r
}

#[test]
fn a_words_move_waits_48_hours_then_takes_effect() {
    let mut w = world(5);
    let (mv, a2) = words_move(&w, 100);
    let due = 100 + SOCIAL_RECOVERY_DELAY_SECS;
    assert_eq!(
        post(
            &mut w.group,
            w.g,
            &w.b,
            1,
            &[(&w.a, 1)],
            due - 1,
            mv.clone()
        ),
        Err(Reject::NotYetEffective)
    );
    post(&mut w.group, w.g, &w.b, 2, &[(&w.a, 1)], due, mv).unwrap();
    assert!(w.group.is_active(a2.pk));
    assert!(!w.group.is_active(w.a.pk));
}

#[test]
fn the_old_phone_can_cancel_a_words_move_during_the_wait() {
    let mut w = world(5);
    let (mv, _) = words_move(&w, 100);
    let a1 = Key::new(1);
    let cancel = KeyChangeCancel::sign(w.a.pk, 200, w.a.signer()).unwrap();
    post(
        &mut w.group,
        w.g,
        &a1,
        2,
        &[],
        200,
        KeyChange::Cancel(cancel),
    )
    .unwrap();
    let due = 100 + SOCIAL_RECOVERY_DELAY_SECS;
    assert_eq!(
        post(&mut w.group, w.g, &w.b, 1, &[(&a1, 2)], due, mv),
        Err(Reject::Cancelled)
    );
    assert!(w.group.is_active(w.a.pk));
}

#[test]
fn a_key_other_than_the_recovery_key_cannot_move_by_words() {
    let mut w = world(5);
    let stranger = Key::new(40);
    let a2 = Key::new(20);
    let mv = rotation(
        &w.a,
        &a2,
        100,
        Authority::Words(stranger.pk),
        &[&stranger],
        None,
    );
    assert_eq!(
        post(
            &mut w.group,
            w.g,
            &w.b,
            1,
            &[(&w.a, 1)],
            100 + SOCIAL_RECOVERY_DELAY_SECS,
            mv
        ),
        Err(Reject::NoAuthority)
    );
}

#[test]
fn a_recovery_only_cert_without_friends_cannot_move_by_words() {
    // The words path needs the words cert: the chosen friends are its proof
    // that the secret was split. A cert with no friends has none.
    let (a, b, c, r) = (Key::new(1), Key::new(2), Key::new(3), Key::new(10));
    let cert = recovery_cert(&a, Some(&r), &[]);
    let (g, create) = create_with_recovery(&a, &[&a, &b, &c], vec![cert]);
    let mut group = Group::new(g);
    group.insert(create).unwrap();
    let a2 = Key::new(20);
    let mv = rotation(&a, &a2, 100, Authority::Words(r.pk), &[&r], None);
    assert_eq!(
        post(
            &mut group,
            g,
            &b,
            1,
            &[(&a, 1)],
            100 + SOCIAL_RECOVERY_DELAY_SECS,
            mv
        ),
        Err(Reject::NoAuthority)
    );
}

#[test]
fn a_device_rotation_cannot_overrule_a_words_move() {
    let mut w = world(5);
    let (mv, a2) = words_move(&w, 100);
    let due = 100 + SOCIAL_RECOVERY_DELAY_SECS;
    post(&mut w.group, w.g, &w.b, 1, &[(&w.a, 1)], due, mv).unwrap();
    assert!(w.group.is_active(a2.pk));
    // The old phone (or a thief holding it) signs a Device move afterwards.
    let thief = Key::new(41);
    let steal = rotation(&w.a, &thief, due + 1, Authority::Device, &[], None);
    let r = post(&mut w.group, w.g, &thief, 1, &[(&w.a, 1)], due + 1, steal);
    assert!(r.is_err());
    assert!(w.group.is_active(a2.pk));
}

proptest! {
    /// For any time the move is posted: before the wait it is refused as not
    /// yet effective; at or after it, it counts unless a cancel signed during
    /// the wait (`created_at ≤ cancel < effective`) is in the group.
    #[test]
    fn the_wait_and_the_cancel_decide_a_words_move(
        created in 1u64..1_000_000,
        posted_off in 0u64..(3 * SOCIAL_RECOVERY_DELAY_SECS),
        cancel_off in proptest::option::of(0u64..SOCIAL_RECOVERY_DELAY_SECS),
    ) {
        let mut w = world(5);
        let (mv, a2) = words_move(&w, created);
        let effective = created + SOCIAL_RECOVERY_DELAY_SECS;
        let a1 = Key::new(1);
        let mut cancelled = false;
        if let Some(off) = cancel_off {
            let at = created + off;
            let cancel = KeyChangeCancel::sign(w.a.pk, at, w.a.signer()).unwrap();
            post(&mut w.group, w.g, &a1, 2, &[], at, KeyChange::Cancel(cancel)).unwrap();
            cancelled = true;
        }
        // A move that depends on the cancel is sent after it (sent_at may not
        // go below the causal past, ADR 0027).
        let posted = match cancel_off {
            Some(off) => (created + posted_off).max(created + off),
            None => created + posted_off,
        };
        // The move depends on the owner's latest message: the cancel, if any.
        let r = if cancelled {
            post(&mut w.group, w.g, &w.b, 1, &[(&a1, 2)], posted, mv)
        } else {
            post(&mut w.group, w.g, &w.b, 1, &[(&w.a, 1)], posted, mv)
        };
        if posted < effective {
            prop_assert_eq!(r, Err(Reject::NotYetEffective));
            prop_assert!(w.group.is_active(w.a.pk));
        } else if cancelled {
            prop_assert_eq!(r, Err(Reject::Cancelled));
            prop_assert!(w.group.is_active(w.a.pk));
        } else {
            prop_assert!(r.is_ok());
            prop_assert!(w.group.is_active(a2.pk));
        }
    }
}
