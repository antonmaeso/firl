//! Key changes in a group: recovery, lost phones, conflicts (ADR 0023).

mod common;

use common::{
    chat, create_with_recovery, guardian, met, msg, recovery_cert, revocation, rotation, texts, Key,
};
use firl_protocol::records::{
    Authority, Body, CarriedMove, GroupId, KeyChange, KeyChangeCancel, RecoveryCert,
    SOCIAL_RECOVERY_DELAY_SECS,
};
use firl_rules::{Group, Reject, Status};

/// a, b, c in a group. a's recovery key is `r`; a's chosen friends are f1–f5.
struct World {
    a: Key,
    b: Key,
    c: Key,
    r: Key,
    friends: Vec<Key>,
    g: GroupId,
    group: Group,
}

fn world() -> World {
    world_with_friends(5)
}

/// The same group, with `n` chosen friends (keys 11, 12, …).
fn world_with_friends(n: u8) -> World {
    let (a, b, c, r) = (Key::new(1), Key::new(2), Key::new(3), Key::new(10));
    let friends: Vec<Key> = (11..11 + n).map(Key::new).collect();
    let fr: Vec<&Key> = friends.iter().collect();
    let cert = recovery_cert(&a, Some(&r), &fr);
    let (g, create) = create_with_recovery(&a, &[&a, &b, &c], vec![cert]);
    let mut group = Group::new(g);
    group.insert(create).unwrap();
    World {
        a,
        b,
        c,
        r,
        friends,
        g,
        group,
    }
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
fn the_recovery_key_moves_a_member_to_a_new_key() {
    let mut w = world();
    let a2 = Key::new(20);
    let mv = rotation(&w.a, &a2, 5, Authority::RecoveryKey(w.r.pk), &[&w.r], None);
    let (a, b) = (w.a.pk, w.b.pk);
    post(&mut w.group, w.g, &Key::new(2), 1, &[(&w.a, 1)], 5, mv).unwrap();
    assert_eq!(w.group.status(a), Some(Status::Moved));
    assert!(w.group.is_active(a2.pk));
    assert_eq!(w.group.current_key(a), a2.pk);
    // The new key writes; the old key's racing message is void.
    let hi = msg(&a2, w.g, 1, &[(&w.a, 1), (&w.b, 1)], 6, chat("back!"));
    w.group.insert(hi).unwrap();
    let thief = msg(&w.a, w.g, 2, &[], 7, chat("send money"));
    assert!(matches!(w.group.insert(thief), Err(Reject::Removed { .. })));
    let texts = texts(&w.group);
    assert_eq!(texts, vec!["back!"]);
    assert!(w.group.is_active(b));
}

#[test]
fn a_recovery_key_that_isnt_registered_has_no_power() {
    let mut w = world();
    let (a2, fake) = (Key::new(20), Key::new(99));
    let mv = rotation(
        &w.a,
        &a2,
        5,
        Authority::RecoveryKey(fake.pk),
        &[&fake],
        None,
    );
    let b = Key::new(2);
    assert_eq!(
        post(&mut w.group, w.g, &b, 1, &[(&w.a, 1)], 5, mv),
        Err(Reject::NoAuthority)
    );
    assert!(w.group.is_active(w.a.pk));
    assert!(!w.group.is_active(a2.pk));
}

#[test]
fn the_new_key_can_bring_its_own_move() {
    let mut w = world();
    let a2 = Key::new(20);
    let mv = rotation(&w.a, &a2, 5, Authority::RecoveryKey(w.r.pk), &[&w.r], None);
    let a1 = Key::new(1);
    post(&mut w.group, w.g, &a2, 1, &[(&a1, 1)], 5, mv).unwrap();
    assert!(w.group.is_active(a2.pk));
}

#[test]
fn a_stranger_cannot_bring_a_move_of_someone_not_in_the_group() {
    let mut w = world();
    let (x, x2) = (Key::new(50), Key::new(51));
    let mv = rotation(&x, &x2, 5, Authority::Device, &[], None);
    post(&mut w.group, w.g, &x2, 1, &[], 5, mv).unwrap();
    assert!(!w.group.has(x2.pk, 1), "never stored");
}

/// The thief (holding a's phone) moves a to their key with `Device`; the
/// owner moves a with the recovery key. `thief_first`: the owner's move saw
/// the thief's.
fn thief_vs_owner(thief_first: bool) -> (World, Key, Key) {
    let mut w = world();
    let (t, a2) = (Key::new(30), Key::new(20));
    let steal = rotation(&w.a, &t, 5, Authority::Device, &[], None);
    let rescue = rotation(&w.a, &a2, 6, Authority::RecoveryKey(w.r.pk), &[&w.r], None);
    let a1 = Key::new(1);
    if thief_first {
        post(&mut w.group, w.g, &t, 1, &[(&a1, 1)], 5, steal).unwrap();
        post(
            &mut w.group,
            w.g,
            &a2,
            1,
            &[(&a1, 1), (&Key::new(30), 1)],
            6,
            rescue,
        )
        .unwrap();
    } else {
        post(&mut w.group, w.g, &a2, 1, &[(&a1, 1)], 6, rescue).unwrap();
        let r = post(
            &mut w.group,
            w.g,
            &t,
            1,
            &[(&a1, 1), (&Key::new(20), 1)],
            // Posted after seeing the rescue (6), so not before it (ADR 0027).
            6,
            steal,
        );
        assert_eq!(r, Err(Reject::KeyChanged(a1.pk)));
    }
    (w, t, a2)
}

#[test]
fn the_recovery_key_beats_a_thief_with_the_old_phone_in_either_order() {
    for thief_first in [true, false] {
        let (w, t, a2) = thief_vs_owner(thief_first);
        assert!(w.group.is_active(a2.pk), "thief_first={thief_first}");
        assert!(!w.group.is_active(t.pk), "thief_first={thief_first}");
        assert_eq!(w.group.current_key(w.a.pk), a2.pk);
    }
}

#[test]
fn a_device_rotation_cannot_overrule_a_recovery() {
    let (mut w, _, a2) = thief_vs_owner(false);
    // Even posted later, the thief's Device move of the old key is void.
    let t2 = Key::new(31);
    let steal = rotation(&w.a, &t2, 9, Authority::Device, &[], None);
    let a1 = Key::new(1);
    let r = post(&mut w.group, w.g, &t2, 1, &[(&a1, 1), (&a2, 1)], 9, steal);
    assert_eq!(r, Err(Reject::KeyChanged(a1.pk)));
    assert!(w.group.is_active(a2.pk));
}

fn friends_move(w: &World, created_at: u64, signers: &[usize]) -> (KeyChange, Key) {
    let a2 = Key::new(20);
    let mut ks: Vec<&Key> = signers.iter().map(|i| &w.friends[*i]).collect();
    ks.sort_by_key(|k| k.pk);
    let auth = Authority::Friends(ks.iter().map(|k| k.pk).collect());
    (rotation(&w.a, &a2, created_at, auth, &ks, None), a2)
}

#[test]
fn friends_need_to_wait_48_hours() {
    let mut w = world();
    let (mv, a2) = friends_move(&w, 100, &[0, 2, 4]);
    let due = 100 + SOCIAL_RECOVERY_DELAY_SECS;
    let b = Key::new(2);
    assert_eq!(
        post(&mut w.group, w.g, &b, 1, &[(&w.a, 1)], due - 1, mv.clone()),
        Err(Reject::NotYetEffective)
    );
    post(&mut w.group, w.g, &b, 2, &[(&w.a, 1)], due, mv).unwrap();
    assert!(w.group.is_active(a2.pk));
}

#[test]
fn the_old_key_can_cancel_during_the_wait() {
    let mut w = world();
    let (mv, a2) = friends_move(&w, 100, &[0, 1, 2]);
    let cancel = KeyChangeCancel::sign(w.a.pk, 200, w.a.signer()).unwrap();
    let a1 = Key::new(1);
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
    let b = Key::new(2);
    assert_eq!(
        post(&mut w.group, w.g, &b, 1, &[(&a1, 2)], due, mv),
        Err(Reject::Cancelled)
    );
    assert!(!w.group.is_active(a2.pk));
}

#[test]
fn a_cancel_signed_before_the_move_does_not_count() {
    // A thief can't pre-sign cancels for moves that don't exist yet.
    let mut w = world();
    let early = KeyChangeCancel::sign(w.a.pk, 50, w.a.signer()).unwrap();
    let a1 = Key::new(1);
    post(&mut w.group, w.g, &a1, 2, &[], 50, KeyChange::Cancel(early)).unwrap();
    let (mv, a2) = friends_move(&w, 100, &[0, 1, 2]);
    let b = Key::new(2);
    post(
        &mut w.group,
        w.g,
        &b,
        1,
        &[(&a1, 2)],
        100 + SOCIAL_RECOVERY_DELAY_SECS,
        mv,
    )
    .unwrap();
    assert!(w.group.is_active(a2.pk));
}

#[test]
fn friends_who_were_not_chosen_have_no_power() {
    let mut w = world();
    let outsiders: Vec<Key> = (60..63).map(Key::new).collect();
    let mut ks: Vec<&Key> = outsiders.iter().collect();
    ks.sort_by_key(|k| k.pk);
    let auth = Authority::Friends(ks.iter().map(|k| k.pk).collect());
    let mv = rotation(&w.a, &Key::new(20), 0, auth, &ks, None);
    let b = Key::new(2);
    let at = SOCIAL_RECOVERY_DELAY_SECS;
    assert_eq!(
        post(&mut w.group, w.g, &b, 1, &[(&w.a, 1)], at, mv),
        Err(Reject::NoAuthority)
    );
}

/// Posts a friends-signed move of `a` by the friends at `signers`, after the
/// wait.
fn post_friends_move(n_chosen: u8, signers: &[usize]) -> (Result<(), Reject>, World, Key) {
    let mut w = world_with_friends(n_chosen);
    let (mv, a2) = friends_move(&w, 100, signers);
    let due = 100 + SOCIAL_RECOVERY_DELAY_SECS;
    let b = Key::new(2);
    let r = post(&mut w.group, w.g, &b, 1, &[(&w.a, 1)], due, mv);
    (r, w, a2)
}

#[test]
fn social_recovery_needs_a_majority_of_the_chosen_friends_k70() {
    // K70, ADR 0050: a majority of the chosen friends, at least 3.
    for (chosen, signers, ok) in [
        (3, vec![0, 1, 2], true),
        (5, vec![0, 2, 4], true),
        (6, vec![0, 1, 2], false),
        (6, vec![0, 1, 2, 5], true),
        (7, vec![0, 1, 2], false),
        (7, vec![3, 4, 5, 6], true),
        (9, vec![0, 1, 2, 3], false),
        (9, vec![0, 1, 2, 3, 8], true),
    ] {
        let (r, w, a2) = post_friends_move(chosen, &signers);
        if ok {
            assert_eq!(r, Ok(()), "{} of {chosen}", signers.len());
            assert!(w.group.is_active(a2.pk));
        } else {
            assert_eq!(r, Err(Reject::NoAuthority), "{} of {chosen}", signers.len());
            assert!(w.group.is_active(w.a.pk));
            assert!(!w.group.is_active(a2.pk));
        }
    }
}

#[test]
fn three_of_seven_friends_cant_revoke_a_key_but_four_can_k70() {
    // The same threshold holds for a friends-signed revocation (lost phone,
    // no new key).
    for (signers, ok) in [(vec![0usize, 3, 6], false), (vec![0, 3, 5, 6], true)] {
        let mut w = world_with_friends(7);
        let mut ks: Vec<&Key> = signers.iter().map(|i| &w.friends[*i]).collect();
        ks.sort_by_key(|k| k.pk);
        let auth = Authority::Friends(ks.iter().map(|k| k.pk).collect());
        let rev = revocation(&w.a, 100, auth, &ks);
        let due = 100 + SOCIAL_RECOVERY_DELAY_SECS;
        let b = Key::new(2);
        let r = post(&mut w.group, w.g, &b, 1, &[(&w.a, 1)], due, rev);
        if ok {
            assert_eq!(r, Ok(()));
            assert_eq!(w.group.status(w.a.pk), Some(Status::Revoked));
        } else {
            assert_eq!(r, Err(Reject::NoAuthority));
            assert!(w.group.is_active(w.a.pk));
        }
    }
}

#[test]
fn a_parent_can_move_their_child_and_nobody_else_can() {
    let (p, kid, kid2, stranger) = (Key::new(40), Key::new(41), Key::new(42), Key::new(43));
    let salt = [7; 16];
    let g = GroupId::derive(p.pk, &salt, "Family");
    let mut members = vec![p.pk, kid.pk];
    members.sort();
    let body = Body::Create {
        name: "Family".into(),
        salt,
        members,
        certs: vec![met(&p, &kid, 1)],
        guardians: vec![guardian(&p, &kid)],
        approvals: vec![],
        recovery: vec![],
        moves: Vec::new(),
    };
    let mut group = Group::new(g);
    group.insert(msg(&p, g, 1, &[], 1, body)).unwrap();
    let fake = rotation(
        &kid,
        &kid2,
        5,
        Authority::Parent(stranger.pk),
        &[&stranger],
        None,
    );
    let env = msg(&p, g, 2, &[], 5, Body::KeyChange(fake));
    assert_eq!(group.insert(env), Err(Reject::NoAuthority));
    let real = rotation(&kid, &kid2, 6, Authority::Parent(p.pk), &[&p], None);
    group
        .insert(msg(&p, g, 3, &[], 6, Body::KeyChange(real)))
        .unwrap();
    assert!(group.is_active(kid2.pk));
    assert_eq!(group.status(kid.pk), Some(Status::Moved));
}

#[test]
fn a_revoked_key_is_out_and_its_later_messages_void() {
    let mut w = world();
    let dead = revocation(&w.a, 5, Authority::Device, &[]);
    let b = Key::new(2);
    post(&mut w.group, w.g, &b, 1, &[(&w.a, 1)], 5, dead).unwrap();
    assert_eq!(w.group.status(w.a.pk), Some(Status::Revoked));
    let late = msg(&w.a, w.g, 2, &[], 6, chat("hi"));
    assert!(matches!(w.group.insert(late), Err(Reject::Removed { .. })));
}

#[test]
fn the_first_recovery_cert_for_a_key_wins() {
    // d is added carrying a cert that claims a's recovery key is the
    // attacker's: only the newcomer's own cert is registered.
    let mut w = world();
    let (d, evil) = (Key::new(4), Key::new(66));
    let fake = recovery_cert(&w.a, Some(&evil), &[]);
    let add = Body::Add {
        member: d.pk,
        certs: vec![met(&d, &w.a, 1), met(&d, &w.b, 1), met(&d, &w.c, 1)],
        guardians: vec![],
        approvals: vec![],
        recovery: vec![fake, recovery_cert(&d, Some(&evil), &[])],
        moves: Vec::new(),
    };
    let b = Key::new(2);
    w.group
        .insert(msg(&b, w.g, 1, &[(&w.a, 1)], 2, add))
        .unwrap();
    assert_eq!(
        w.group.recovery_cert(w.a.pk).unwrap().body.recovery,
        Some(w.r.pk)
    );
    let mv = rotation(
        &w.a,
        &Key::new(67),
        5,
        Authority::RecoveryKey(evil.pk),
        &[&evil],
        None,
    );
    assert_eq!(
        post(&mut w.group, w.g, &b, 2, &[(&w.a, 1)], 5, mv),
        Err(Reject::NoAuthority)
    );
}

#[test]
fn meetings_with_the_old_key_count_for_the_new_one() {
    let mut w = world();
    let a2 = Key::new(20);
    let mv = rotation(&w.a, &a2, 5, Authority::RecoveryKey(w.r.pk), &[&w.r], None);
    let b = Key::new(2);
    post(&mut w.group, w.g, &b, 1, &[(&w.a, 1)], 5, mv).unwrap();
    // d met a (old key), b and c: enough to join a group with a2.
    let d = Key::new(4);
    let add = Body::Add {
        member: d.pk,
        certs: vec![met(&d, &w.a, 1), met(&d, &w.b, 1), met(&d, &w.c, 1)],
        guardians: vec![],
        approvals: vec![],
        recovery: vec![],
        moves: Vec::new(),
    };
    w.group
        .insert(msg(&b, w.g, 2, &[(&w.a, 1)], 6, add))
        .unwrap();
    assert!(w.group.is_active(d.pk));
}

#[test]
fn a_moved_key_cannot_be_added_back() {
    let mut w = world();
    let a2 = Key::new(20);
    let mv = rotation(&w.a, &a2, 5, Authority::RecoveryKey(w.r.pk), &[&w.r], None);
    let b = Key::new(2);
    post(&mut w.group, w.g, &b, 1, &[(&w.a, 1)], 5, mv).unwrap();
    let add = Body::Add {
        member: w.a.pk,
        certs: vec![met(&w.a, &w.b, 1), met(&w.a, &w.c, 1), met(&w.a, &a2, 1)],
        guardians: vec![],
        approvals: vec![],
        recovery: vec![],
        moves: Vec::new(),
    };
    let r = w.group.insert(msg(&b, w.g, 2, &[(&w.a, 1)], 6, add));
    assert_eq!(r, Err(Reject::KeyChanged(w.a.pk)));
}

// ── Carrying a move into a new group (K15, ADR 0031) ──

/// a's move to `new`, as carried in a `Create`/`Add`.
fn carried(change: KeyChange, old_cert: Option<RecoveryCert>) -> CarriedMove {
    let KeyChange::Rotation { rotation, .. } = change else {
        unreachable!()
    };
    CarriedMove { rotation, old_cert }
}

/// b founds a new group with `members`, whose MetCerts were all made with
/// a's old key, carrying `moves`.
fn found_after_move(
    w: &World,
    members: &[&Key],
    moves: Vec<CarriedMove>,
) -> (GroupId, Group, Result<(), Reject>) {
    let salt = [8; 16];
    let g = GroupId::derive(w.b.pk, &salt, "After");
    let mut ids: Vec<_> = members.iter().map(|k| k.pk).collect();
    ids.sort();
    let body = Body::Create {
        name: "After".into(),
        salt,
        members: ids,
        certs: vec![met(&w.a, &w.b, 1), met(&w.a, &w.c, 1), met(&w.b, &w.c, 1)],
        guardians: vec![],
        approvals: vec![],
        recovery: vec![],
        moves,
    };
    let mut group = Group::new(g);
    let r = group.insert(msg(&w.b, g, 1, &[], 10, body));
    assert!(group.matches_full_replay());
    (g, group, r)
}

fn recovery_move(w: &World, a2: &Key) -> CarriedMove {
    let mv = rotation(&w.a, a2, 5, Authority::RecoveryKey(w.r.pk), &[&w.r], None);
    carried(mv, Some(recovery_cert(&w.a, Some(&w.r), &[])))
}

#[test]
fn a_new_group_counts_metcerts_made_before_a_recovery() {
    let w = world();
    let a2 = Key::new(20);
    let (_, group, r) = found_after_move(&w, &[&a2, &w.b, &w.c], vec![recovery_move(&w, &a2)]);
    r.unwrap();
    assert!(group.is_active(a2.pk));
    assert_eq!(group.status(w.a.pk), Some(Status::Moved));
    assert_eq!(group.current_key(w.a.pk), a2.pk);
}

#[test]
fn without_the_move_old_metcerts_dont_count() {
    let w = world();
    let a2 = Key::new(20);
    let (_, group, r) = found_after_move(&w, &[&a2, &w.b, &w.c], vec![]);
    assert!(matches!(r, Err(Reject::HaveNotMet(_, _))));
    assert!(!group.is_active(a2.pk));
}

#[test]
fn a_carried_move_must_prove_itself() {
    let w = world();
    let a2 = Key::new(20);
    let members = [&a2, &w.b, &w.c];
    let by_r = |cert| {
        let mv = rotation(&w.a, &a2, 5, Authority::RecoveryKey(w.r.pk), &[&w.r], None);
        carried(mv, cert)
    };
    // No cert tying the recovery key to the old key.
    assert!(found_after_move(&w, &members, vec![by_r(None)]).2.is_err());
    // A cert naming another recovery key.
    let other = Key::new(30);
    let wrong = recovery_cert(&w.a, Some(&other), &[]);
    assert!(found_after_move(&w, &members, vec![by_r(Some(wrong))])
        .2
        .is_err());
    // A cert for another key.
    let bs = recovery_cert(&w.b, Some(&w.r), &[]);
    assert!(found_after_move(&w, &members, vec![by_r(Some(bs))])
        .2
        .is_err());
    // Friends-signed moves need the group's view of cancels: not carried.
    let fr: Vec<&Key> = w.friends.iter().take(3).collect();
    let pks: Vec<_> = fr.iter().map(|k| k.pk).collect();
    let mv = rotation(&w.a, &a2, 5, Authority::Friends(pks), &fr, None);
    assert!(found_after_move(&w, &members, vec![carried(mv, None)])
        .2
        .is_err());
    // Dated after the message carrying it (ADR 0027).
    let mv = rotation(&w.a, &a2, 11, Authority::RecoveryKey(w.r.pk), &[&w.r], None);
    let future = carried(mv, Some(recovery_cert(&w.a, Some(&w.r), &[])));
    assert!(found_after_move(&w, &members, vec![future]).2.is_err());
}

#[test]
fn a_move_by_the_old_key_itself_can_be_carried() {
    let w = world();
    let a2 = Key::new(20);
    let mv = rotation(&w.a, &a2, 5, Authority::Device, &[], None);
    let (_, group, r) = found_after_move(&w, &[&a2, &w.b, &w.c], vec![carried(mv, None)]);
    r.unwrap();
    assert_eq!(group.current_key(w.a.pk), a2.pk);
}

#[test]
fn the_old_key_cant_join_once_its_move_was_carried() {
    let w = world();
    let a2 = Key::new(20);
    let (g, mut group, r) = found_after_move(&w, &[&a2, &w.b, &w.c], vec![recovery_move(&w, &a2)]);
    r.unwrap();
    let add = Body::Add {
        member: w.a.pk,
        certs: vec![met(&w.a, &w.b, 1), met(&w.a, &w.c, 1), met(&w.a, &a2, 1)],
        guardians: vec![],
        approvals: vec![],
        recovery: vec![],
        moves: Vec::new(),
    };
    let r = group.insert(msg(&w.c, g, 1, &[(&w.b, 1)], 12, add));
    assert_eq!(r, Err(Reject::KeyChanged(w.a.pk)));
    // Nor can a weaker change of the old key overrule the carried move.
    let thief = Key::new(40);
    let grab = rotation(&w.a, &thief, 12, Authority::Device, &[], None);
    let r = post(&mut group, g, &w.c, 2, &[(&w.b, 1)], 13, grab);
    assert_eq!(r, Err(Reject::KeyChanged(w.a.pk)));
    assert_eq!(group.current_key(w.a.pk), a2.pk);
}

#[test]
fn an_add_can_carry_the_newcomers_move() {
    let w = world();
    let a2 = Key::new(20);
    // b and c are in a group; a2 (a's new key) is added.
    let salt = [9; 16];
    let g = GroupId::derive(w.b.pk, &salt, "Two");
    let mut ids = vec![w.b.pk, w.c.pk];
    ids.sort();
    let create = Body::Create {
        name: "Two".into(),
        salt,
        members: ids,
        certs: vec![met(&w.b, &w.c, 1)],
        guardians: vec![],
        approvals: vec![],
        recovery: vec![],
        moves: Vec::new(),
    };
    let mut group = Group::new(g);
    group.insert(msg(&w.b, g, 1, &[], 10, create)).unwrap();
    let add = |moves| Body::Add {
        member: a2.pk,
        certs: vec![met(&w.a, &w.b, 1), met(&w.a, &w.c, 1)],
        guardians: vec![],
        approvals: vec![],
        recovery: vec![],
        moves,
    };
    let mut without = group.clone();
    let r = without.insert(msg(&w.c, g, 1, &[(&w.b, 1)], 11, add(vec![])));
    assert!(matches!(r, Err(Reject::HaveNotMet(_, _))));
    let r = group.insert(msg(
        &w.c,
        g,
        1,
        &[(&w.b, 1)],
        11,
        add(vec![recovery_move(&w, &a2)]),
    ));
    r.unwrap();
    assert!(group.is_active(a2.pk));
    assert!(group.matches_full_replay());
}

#[test]
fn a_carried_move_of_someone_not_joining_is_ignored() {
    // A move whose new key isn't being admitted changes nothing: here a
    // joins with the old key itself.
    let w = world();
    let a2 = Key::new(20);
    let (_, group, r) = found_after_move(&w, &[&w.a, &w.b, &w.c], vec![recovery_move(&w, &a2)]);
    r.unwrap();
    assert!(group.is_active(w.a.pk));
    assert_eq!(group.status(a2.pk), None);
}
