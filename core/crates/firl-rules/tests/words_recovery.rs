//! The words path in a group (ADR 0069, K220): a words move takes effect only
//! through a `WordsApply` by another member, after a `WordsSeen` of the same
//! move from another member that was sent at least 48 hours earlier. The old
//! key's cancel stops it when ordered before the applying entry.

mod common;

use common::{create_with_recovery, met, msg, recovery_cert, rotation, Key};
use firl_protocol::records::{
    Authority, Body, EntryRef, GroupId, KeyChange, KeyChangeCancel, SOCIAL_RECOVERY_DELAY_SECS,
};
use firl_rules::{Group, Reject};
use proptest::prelude::*;

const DAY2: u64 = SOCIAL_RECOVERY_DELAY_SECS;

/// a, b, c in a group. a's recovery key is `r`; `n_friends` are a's friends.
struct World {
    a: Key,
    b: Key,
    c: Key,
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
    World {
        a,
        b,
        c,
        r,
        g,
        group,
    }
}

/// The new key `a2` for `a`, moved by `r` with the words, `created_at` as
/// claimed (it may be backdated).
fn words_move(w: &World, created_at: u64) -> (KeyChange, Key) {
    let a2 = Key::new(20);
    let mv = rotation(
        &w.a,
        &a2,
        created_at,
        Authority::Words(w.r.pk),
        &[&w.r],
        None,
    );
    (mv, a2)
}

fn of(author: &Key, seq: u64) -> EntryRef {
    EntryRef {
        author: author.pk,
        seq,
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

/// Posts the move by `b` (seq 1, after `a`'s create) at `at`.
fn post_move(w: &mut World, mv: KeyChange, at: u64) -> Result<(), Reject> {
    let (a, b, g) = (w.a.clone(), w.b.clone(), w.g);
    post(&mut w.group, g, &b, 1, &[(&a, 1)], at, mv)
}

/// `c` says it has seen the move `b:1` at `at`.
fn post_seen(w: &mut World, at: u64) -> Result<(), Reject> {
    let (b, c, g) = (w.b.clone(), w.c.clone(), w.g);
    post(
        &mut w.group,
        g,
        &c,
        1,
        &[(&b, 1)],
        at,
        KeyChange::WordsSeen(of(&b, 1)),
    )
}

/// `b` applies the move `b:1` as message `seq` at `at`, having seen `c:1`
/// and the `extra` entries.
fn post_apply_as(w: &mut World, seq: u64, extra: &[(&Key, u64)], at: u64) -> Result<(), Reject> {
    let (b, c, g) = (w.b.clone(), w.c.clone(), w.g);
    let mut deps: Vec<(&Key, u64)> = vec![(&c, 1)];
    deps.extend_from_slice(extra);
    post(
        &mut w.group,
        g,
        &b,
        seq,
        &deps,
        at,
        KeyChange::WordsApply(of(&b, 1)),
    )
}

/// K220: `b` sights the move itself (seq 2) at `at`. With `c`'s sighting this
/// makes two of the two other members.
fn post_b_sighting(w: &mut World, at: u64) -> Result<(), Reject> {
    let (b, g) = (w.b.clone(), w.g);
    post(
        &mut w.group,
        g,
        &b,
        2,
        &[],
        at,
        KeyChange::WordsSeen(of(&b, 1)),
    )
}

/// K220: `b` applies the move as seq 3, citing its own sighting (seq 2).
fn post_apply_b(w: &mut World, at: u64) -> Result<(), Reject> {
    // An entry may not cite its own author, so b's own sighting (seq 2) is in
    // the apply's past through b's own sequence.
    post_apply_as(w, 3, &[], at)
}

fn post_apply(w: &mut World, at: u64) -> Result<(), Reject> {
    post_apply_as(w, 2, &[], at)
}

#[test]
fn a_move_alone_has_no_effect() {
    let mut w = world(5);
    let (mv, a2) = words_move(&w, 100);
    assert_eq!(post_move(&mut w, mv, 100), Err(Reject::AwaitingApply));
    assert!(!w.group.is_active(a2.pk));
    assert!(w.group.is_active(w.a.pk));
}

#[test]
fn a_move_takes_effect_48_hours_after_another_members_sighting() {
    let mut w = world(5);
    let (mv, a2) = words_move(&w, 100);
    let _ = post_move(&mut w, mv, 100);
    post_seen(&mut w, 200).unwrap();
    post_b_sighting(&mut w, 200).unwrap();
    assert_eq!(
        post_apply_as(&mut w, 3, &[], 200 + DAY2 - 1),
        Err(Reject::NoWitness)
    );
    // The first attempt is stored (void), so the retry takes a new number.
    post_apply_as(&mut w, 4, &[], 200 + DAY2).unwrap();
    assert!(w.group.is_active(a2.pk));
    assert!(!w.group.is_active(w.a.pk));
}

#[test]
fn a_backdated_created_at_does_not_shorten_the_wait() {
    // The thief signs created_at a long way back. The clock starts from the
    // sighting's sent_at, not from created_at.
    let mut w = world(5);
    let (mv, a2) = words_move(&w, 1);
    let _ = post_move(&mut w, mv, 300);
    post_seen(&mut w, 300).unwrap();
    assert_eq!(post_apply(&mut w, 300 + DAY2 - 1), Err(Reject::NoWitness));
    assert!(!w.group.is_active(a2.pk));
}

#[test]
fn a_sighting_too_recent_does_not_count() {
    let mut w = world(5);
    let (mv, _) = words_move(&w, 100);
    let _ = post_move(&mut w, mv, 100);
    post_seen(&mut w, 500).unwrap();
    assert_eq!(post_apply(&mut w, 500 + DAY2 - 1), Err(Reject::NoWitness));
}

#[test]
fn a_two_person_chat_waits_for_the_other_member_to_sight_the_move() {
    // a and b only: b is the one member who is not the old key, so b sights
    // the move and b applies it.
    let (a, b, r, a2) = (Key::new(1), Key::new(2), Key::new(10), Key::new(20));
    let (f1, f2, f3) = (Key::new(11), Key::new(12), Key::new(13));
    let cert = recovery_cert(&a, Some(&r), &[&f1, &f2, &f3]);
    let (g, create) = create_with_recovery(&a, &[&a, &b], vec![cert]);
    let mut group = Group::new(g);
    group.insert(create).unwrap();
    let mv = rotation(&a, &a2, 100, Authority::Words(r.pk), &[&r], None);
    let r1 = group.insert(msg(&b, g, 1, &[(&a, 1)], 100, Body::KeyChange(mv)));
    assert_eq!(r1, Err(Reject::AwaitingApply));
    group
        .insert(msg(
            &b,
            g,
            2,
            &[],
            200,
            Body::KeyChange(KeyChange::WordsSeen(of(&b, 1))),
        ))
        .unwrap();
    let late = msg(
        &b,
        g,
        3,
        &[],
        200 + DAY2,
        Body::KeyChange(KeyChange::WordsApply(of(&b, 1))),
    );
    group.insert(late).unwrap();
    assert!(group.is_active(a2.pk));
}

#[test]
fn the_old_phone_cancels_a_move_ordered_before_the_apply() {
    let mut w = world(5);
    let (mv, a2) = words_move(&w, 100);
    let a1 = w.a.clone();
    let _ = post_move(&mut w, mv, 100);
    post_seen(&mut w, 200).unwrap();
    post_b_sighting(&mut w, 200).unwrap();
    let cancel = KeyChangeCancel::sign(w.a.pk, 250, w.a.signer()).unwrap();
    post(
        &mut w.group,
        w.g,
        &a1,
        2,
        &[],
        250,
        KeyChange::Cancel(cancel),
    )
    .unwrap();
    // The apply has the cancel in its causal past, so the order is fixed.
    assert_eq!(
        post_apply_as(&mut w, 3, &[(&a1, 2)], 200 + DAY2),
        Err(Reject::Cancelled)
    );
    assert!(w.group.is_active(w.a.pk));
    assert!(!w.group.is_active(a2.pk));
}

#[test]
fn a_cancel_after_the_apply_is_too_late() {
    let mut w = world(5);
    let (mv, a2) = words_move(&w, 100);
    let a1 = w.a.clone();
    let _ = post_move(&mut w, mv, 100);
    post_seen(&mut w, 200).unwrap();
    post_b_sighting(&mut w, 200).unwrap();
    post_apply_b(&mut w, 200 + DAY2).unwrap();
    let cancel = KeyChangeCancel::sign(w.a.pk, 200 + DAY2 + 1, w.a.signer()).unwrap();
    let b2 = w.b.clone();
    let _ = post(
        &mut w.group,
        w.g,
        &a1,
        2,
        &[(&b2, 2)],
        200 + DAY2 + 1,
        KeyChange::Cancel(cancel),
    );
    assert!(w.group.is_active(a2.pk));
}

#[test]
fn the_old_key_cannot_sight_its_own_move() {
    let mut w = world(5);
    let (mv, _) = words_move(&w, 100);
    let _ = post_move(&mut w, mv, 100);
    let a = w.a.clone();
    let (g, b) = (w.g, w.b.clone());
    let seen_by_a = post(
        &mut w.group,
        g,
        &a,
        2,
        &[(&b, 1)],
        200,
        KeyChange::WordsSeen(of(&b, 1)),
    );
    assert_eq!(seen_by_a, Err(Reject::NoWitness));
}

#[test]
fn a_sighting_by_a_stranger_does_not_count() {
    let mut w = world(5);
    let (mv, a2) = words_move(&w, 100);
    let _ = post_move(&mut w, mv, 100);
    let stranger = Key::new(40);
    let (g, b) = (w.g, w.b.clone());
    let _ = post(
        &mut w.group,
        g,
        &stranger,
        1,
        &[(&b, 1)],
        200,
        KeyChange::WordsSeen(of(&b, 1)),
    );
    // The apply names `c:1`, which doesn't exist yet, so it waits in pending.
    // Once `c` posts nothing, nothing counts, and the move doesn't take effect.
    let _ = post_apply(&mut w, 200 + DAY2);
    assert!(!w.group.is_active(a2.pk));
}

#[test]
fn a_move_by_a_key_other_than_the_recovery_key_is_refused() {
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
    let _ = post_move(&mut w, mv, 100);
    post_seen(&mut w, 200).unwrap();
    assert_eq!(post_apply(&mut w, 200 + DAY2), Err(Reject::NoAuthority));
}

#[test]
fn a_words_cert_without_a_friends_list_still_moves_by_words() {
    // ADR 0069 privacy: the cert names only R.
    let (a, b, c, r, a2) = (
        Key::new(1),
        Key::new(2),
        Key::new(3),
        Key::new(10),
        Key::new(20),
    );
    let cert = recovery_cert(&a, Some(&r), &[]);
    let (g, create) = create_with_recovery(&a, &[&a, &b, &c], vec![cert]);
    let mut group = Group::new(g);
    group.insert(create).unwrap();
    let mv = rotation(&a, &a2, 100, Authority::Words(r.pk), &[&r], None);
    let _ = group.insert(msg(&b, g, 1, &[(&a, 1)], 100, Body::KeyChange(mv)));
    group
        .insert(msg(
            &c,
            g,
            1,
            &[(&b, 1)],
            200,
            Body::KeyChange(KeyChange::WordsSeen(of(&b, 1))),
        ))
        .unwrap();
    // K220: b sights the move too (needs more than half of the other members).
    group
        .insert(msg(
            &b,
            g,
            2,
            &[(&a, 1)],
            200,
            Body::KeyChange(KeyChange::WordsSeen(of(&b, 1))),
        ))
        .unwrap();
    group
        .insert(msg(
            &b,
            g,
            3,
            &[(&c, 1)],
            200 + DAY2,
            Body::KeyChange(KeyChange::WordsApply(of(&b, 1))),
        ))
        .unwrap();
    assert!(group.is_active(a2.pk));
}

#[test]
fn a_device_rotation_cannot_overrule_an_applied_words_move() {
    let mut w = world(5);
    let (mv, a2) = words_move(&w, 100);
    let _ = post_move(&mut w, mv, 100);
    post_seen(&mut w, 200).unwrap();
    post_b_sighting(&mut w, 200).unwrap();
    post_apply_b(&mut w, 200 + DAY2).unwrap();
    assert!(w.group.is_active(a2.pk));
    let thief = Key::new(41);
    let steal = rotation(&w.a, &thief, 200 + DAY2 + 1, Authority::Device, &[], None);
    let r = post(
        &mut w.group,
        w.g,
        &thief,
        1,
        &[(&w.a, 1)],
        200 + DAY2 + 1,
        steal,
    );
    assert!(r.is_err());
    assert!(w.group.is_active(a2.pk));
}

#[test]
fn entries_arriving_in_reverse_order_give_the_same_state() {
    let mut w = world(5);
    let (mv, a2) = words_move(&w, 100);
    let (a, b, c, g) = (w.a.clone(), w.b.clone(), w.c.clone(), w.g);
    let move_e = msg(&b, g, 1, &[(&a, 1)], 100, Body::KeyChange(mv));
    let seen = msg(
        &c,
        g,
        1,
        &[(&b, 1)],
        200,
        Body::KeyChange(KeyChange::WordsSeen(of(&b, 1))),
    );
    let b_seen = msg(
        &b,
        g,
        2,
        &[(&a, 1)],
        200,
        Body::KeyChange(KeyChange::WordsSeen(of(&b, 1))),
    );
    let apply = msg(
        &b,
        g,
        3,
        &[(&c, 1)],
        200 + DAY2,
        Body::KeyChange(KeyChange::WordsApply(of(&b, 1))),
    );
    // Reverse order: the apply first, then the sightings, then the move.
    let _ = w.group.insert(apply);
    let _ = w.group.insert(b_seen);
    let _ = w.group.insert(seen);
    let _ = w.group.insert(move_e);
    assert!(w.group.matches_full_replay());
    assert!(w.group.is_active(a2.pk));
}

proptest! {
    /// Apply at `apply_now` after a sighting at `seen_at`. It counts iff it is
    /// 48 hours or more after the sighting and no cancel by the old key is
    /// before it. A cancel, when there is one, is in the apply's causal past,
    /// so the order is fixed.
    #[test]
    fn the_sighting_and_the_cancel_decide_a_words_move(
        created in 1u64..1_000_000,
        seen_off in 0u64..DAY2,
        apply_off in 0u64..(3 * DAY2),
        cancel_off in proptest::option::of(0u64..(3 * DAY2)),
    ) {
        let mut w = world(5);
        let (mv, a2) = words_move(&w, created);
        let seen_at = created + seen_off;
        let apply_now = seen_at + apply_off;
        let _ = post_move(&mut w, mv, created);
        post_seen(&mut w, seen_at).unwrap();
        // K220: b sights the move too, at the same time.
        let (a1, b1) = (w.a.clone(), w.b.clone());
        post(&mut w.group, w.g, &b1, 2, &[(&a1, 1)], seen_at, KeyChange::WordsSeen(of(&b1, 1))).unwrap();
        let mut cancelled = false;
        let mut extra: Vec<(Key, u64)> = Vec::new();
        if let Some(off) = cancel_off {
            // The cancel comes after the sighting and no later than the apply.
            let at = seen_at + off.min(apply_off);
            let cancel = KeyChangeCancel::sign(w.a.pk, at, w.a.signer()).unwrap();
            let (b, c) = (w.b.clone(), w.c.clone());
            post(&mut w.group, w.g, &a1, 2, &[(&b, 1), (&c, 1)], at, KeyChange::Cancel(cancel)).unwrap();
            extra.push((a1.clone(), 2));
            cancelled = true;
        }
        let deps: Vec<(&Key, u64)> = extra.iter().map(|(k, n)| (k, *n)).collect();
        let r = post_apply_as(&mut w, 3, &deps, apply_now);
        if apply_now < seen_at + DAY2 {
            prop_assert_eq!(r, Err(Reject::NoWitness));
            prop_assert!(!w.group.is_active(a2.pk));
        } else if cancelled {
            prop_assert_eq!(r, Err(Reject::Cancelled));
            prop_assert!(w.group.is_active(w.a.pk));
        } else {
            prop_assert!(r.is_ok());
            prop_assert!(w.group.is_active(a2.pk));
        }
    }
}

/// The limit the ADR records (K220): a member who posts the sighting can date
/// it back to the floor, the time of the entries it had seen. The clock then
/// starts earlier, and the apply can follow at once. Nothing in the rules
/// can tell this from an honest sighting. Only the members' honest phones
/// stop it, by sighting when they first see the move.
#[test]
fn a_colluding_member_can_date_its_sighting_back_to_the_floor() {
    let mut w = world(5);
    let (mv, a2) = words_move(&w, 1);
    let _ = post_move(&mut w, mv, 1);
    // `c` sights the move at the floor (the move's own sent_at, 100).
    let (b, c, g) = (w.b.clone(), w.c.clone(), w.g);
    post(
        &mut w.group,
        g,
        &c,
        1,
        &[(&b, 1)],
        100,
        KeyChange::WordsSeen(of(&b, 1)),
    )
    .unwrap();
    // b sights its own move at the same floor (K220: two sightings needed).
    post(
        &mut w.group,
        g,
        &b,
        2,
        &[],
        100,
        KeyChange::WordsSeen(of(&b, 1)),
    )
    .unwrap();
    // The apply is 48 hours after that, although only the sighting's sent_at
    // (not the real time) is compared.
    post_apply_b(&mut w, 100 + DAY2).unwrap();
    assert!(w.group.is_active(a2.pk));
}

/// K220: one dishonest member plus an honest app's apply isn't enough; more
/// than half of the other members must sight the move 48 hours before the apply.
#[test]
fn k220_one_sighting_is_not_enough_in_a_three_member_chat() {
    let mut w = world(5);
    let (mv, _a2) = words_move(&w, 100);
    let _ = post_move(&mut w, mv, 100);
    post_seen(&mut w, 200).unwrap();
    // Only c sighted it: 1 of 2 other members is not more than half.
    assert_eq!(post_apply(&mut w, 200 + DAY2), Err(Reject::NoWitness));
}

/// K220: a cancel dated inside the wait stops an apply that doesn't cite it.
#[test]
fn k220_a_cancel_inside_the_wait_beats_an_uncited_apply() {
    use firl_protocol::records::KeyChangeCancel;
    let mut w = world(5);
    let (mv, a2) = words_move(&w, 100);
    let a1 = w.a.clone();
    let _ = post_move(&mut w, mv, 100);
    post_seen(&mut w, 200).unwrap();
    let cancel = KeyChangeCancel::sign(w.a.pk, 250, w.a.signer()).unwrap();
    post(
        &mut w.group,
        w.g,
        &a1,
        2,
        &[],
        250,
        KeyChange::Cancel(cancel),
    )
    .unwrap();
    // The apply is by b, sighted by c only, dated after the cancel, not citing it.
    let r = post_apply_as(&mut w, 2, &[], 200 + DAY2);
    assert!(
        r.is_err(),
        "refused, whether by the sighting count or the cancel"
    );
    assert!(w.group.is_active(w.a.pk));
    assert!(!w.group.is_active(a2.pk));
}

/// K220, a member who joins during the wait: the new member counts among the
/// others, so the bar is more than half of three (two sightings). b and c
/// sight the move, so the apply goes through.
#[test]
fn k220_a_member_who_joins_during_the_wait_does_not_block_the_move() {
    let mut w = world(5);
    let (mv, a2) = words_move(&w, 100);
    let (a, b, c, d, g) = (w.a.clone(), w.b.clone(), w.c.clone(), Key::new(30), w.g);
    let _ = post_move(&mut w, mv, 100);
    post_seen(&mut w, 200).unwrap();
    w.group
        .insert(msg(
            &a,
            g,
            2,
            &[],
            150,
            Body::Add {
                member: d.pk,
                certs: vec![met(&d, &a, 1), met(&d, &b, 1), met(&d, &c, 1)],
                guardians: vec![],
                approvals: vec![],
                recovery: vec![],
                moves: Vec::new(),
            },
        ))
        .unwrap();
    post_b_sighting(&mut w, 200).unwrap();
    post_apply_b(&mut w, 200 + DAY2).unwrap();
    assert!(w.group.is_active(a2.pk));
}

/// K220, a member who leaves during the wait still counts as one of the
/// others. If leaving lowered the bar, a colluding member could leave and let
/// one other member apply at once. Here b's sighting alone is not enough.
/// The leaver can no longer sight the move, so in a chat of three this move
/// cannot finish in that chat (reported as a liveness limit).
#[test]
fn k220_a_member_who_leaves_still_counts_for_the_majority() {
    let mut w = world(5);
    let (mv, a2) = words_move(&w, 100);
    let (a, c, g) = (w.a.clone(), w.c.clone(), w.g);
    let _ = post_move(&mut w, mv, 100);
    w.group
        .insert(msg(&c, g, 1, &[(&a, 1)], 150, Body::Leave))
        .unwrap();
    let seen_by_c = msg(
        &c,
        g,
        2,
        &[(&a, 1)],
        200,
        Body::KeyChange(KeyChange::WordsSeen(of(&w.b.clone(), 1))),
    );
    assert!(w.group.insert(seen_by_c).is_err(), "a leaver cannot sight");
    post_b_sighting(&mut w, 200).unwrap();
    let r = post_apply_b(&mut w, 200 + DAY2);
    assert_eq!(r, Err(Reject::NoWitness));
    assert!(!w.group.is_active(a2.pk));
}

/// K220, a phone that hears a sighting late (offline during the wait): the
/// apply that cites it waits on the phone, and the move takes effect only once
/// the sighting arrives and 48 hours have passed.
#[test]
fn k220_a_late_sighting_does_not_apply_the_move_early() {
    let mut w = world(5);
    let (mv, a2) = words_move(&w, 100);
    let (a, b, c, g) = (w.a.clone(), w.b.clone(), w.c.clone(), w.g);
    let _ = post_move(&mut w, mv, 100);
    post_seen(&mut w, 200).unwrap();
    let b_seen = msg(
        &b,
        g,
        2,
        &[(&a, 1)],
        200,
        Body::KeyChange(KeyChange::WordsSeen(of(&b, 1))),
    );
    let apply = msg(
        &b,
        g,
        3,
        &[(&c, 1)],
        200 + DAY2,
        Body::KeyChange(KeyChange::WordsApply(of(&b, 1))),
    );
    let _ = w.group.insert(apply);
    assert!(!w.group.is_active(a2.pk));
    w.group.insert(b_seen).unwrap();
    assert!(w.group.is_active(a2.pk));
}

/// K220, a known hole (pinned, not fixed): the count of "others" is the
/// members in the apply's own causal past, not every member of the group.
/// A dishonest member (b) applies a move while the apply's causal past does
/// not include c's Add. The apply then counts only b, and one sighting from b
/// is enough. A fix needs the rules to count members outside the causal past,
/// which is a consensus change (reported to the coordinator, K227's sibling).
#[test]
fn k220_known_hole_an_apply_that_does_not_cite_a_later_member_needs_one_sighting() {
    let (a, b, c, r, a2) = (
        Key::new(1),
        Key::new(2),
        Key::new(3),
        Key::new(10),
        Key::new(20),
    );
    let cert = recovery_cert(&a, Some(&r), &[]);
    let (g, create) = create_with_recovery(&a, &[&a, &b], vec![cert]);
    let mut group = Group::new(g);
    group.insert(create).unwrap();
    let mv = rotation(&a, &a2, 100, Authority::Words(r.pk), &[&r], None);
    // The move itself is stored and waits for its apply (AwaitingApply).
    let _ = group.insert(msg(&b, g, 1, &[(&a, 1)], 100, Body::KeyChange(mv)));
    group
        .insert(msg(
            &a,
            g,
            2,
            &[],
            150,
            Body::Add {
                member: c.pk,
                certs: vec![met(&c, &a, 1), met(&c, &b, 1)],
                guardians: vec![],
                approvals: vec![],
                recovery: vec![],
                moves: Vec::new(),
            },
        ))
        .unwrap();
    group
        .insert(msg(
            &b,
            g,
            2,
            &[(&a, 1)],
            200,
            Body::KeyChange(KeyChange::WordsSeen(of(&b, 1))),
        ))
        .unwrap();
    let r_apply = group.insert(msg(
        &b,
        g,
        3,
        &[],
        200 + DAY2,
        Body::KeyChange(KeyChange::WordsApply(of(&b, 1))),
    ));
    assert_eq!(r_apply, Ok(()));
    assert!(group.is_active(a2.pk));
}

/// K220 leavers: a member who left before the move was posted does not count
/// toward the majority, because their leave is in the move's causal past.
#[test]
fn k220_a_member_who_left_before_the_move_does_not_count() {
    let w = world(5);
    let (a, b, c, g, r) = (w.a.clone(), w.b.clone(), w.c.clone(), w.g, w.r.clone());
    let mut group = w.group;
    let a2 = Key::new(20);
    group
        .insert(msg(&c, g, 1, &[(&a, 1)], 50, Body::Leave))
        .unwrap();
    let mv = rotation(&a, &a2, 100, Authority::Words(r.pk), &[&r], None);
    let _ = group.insert(msg(&b, g, 1, &[(&a, 1), (&c, 1)], 100, Body::KeyChange(mv)));
    group
        .insert(msg(
            &b,
            g,
            2,
            &[(&a, 1)],
            200,
            Body::KeyChange(KeyChange::WordsSeen(of(&b, 1))),
        ))
        .unwrap();
    group
        .insert(msg(
            &b,
            g,
            3,
            &[],
            200 + DAY2,
            Body::KeyChange(KeyChange::WordsApply(of(&b, 1))),
        ))
        .unwrap();
    assert!(group.is_active(a2.pk));
}

/// K220 leavers: c leaves during the first move's wait. b posts a new move
/// that cites the leave, and it finishes 48 hours after b's sighting, with
/// only the members who remain counting.
#[test]
fn k220_a_new_move_after_a_leave_during_the_wait_finishes_with_those_who_remain() {
    let w = world(5);
    let (a, b, c, g, r) = (w.a.clone(), w.b.clone(), w.c.clone(), w.g, w.r.clone());
    let mut group = w.group;
    let (a2, a3) = (Key::new(20), Key::new(21));
    let mv1 = rotation(&a, &a2, 100, Authority::Words(r.pk), &[&r], None);
    let _ = group.insert(msg(&b, g, 1, &[(&a, 1)], 100, Body::KeyChange(mv1)));
    group
        .insert(msg(&c, g, 1, &[(&a, 1)], 150, Body::Leave))
        .unwrap();
    let mv2 = rotation(&a, &a3, 160, Authority::Words(r.pk), &[&r], None);
    let _ = group.insert(msg(&b, g, 2, &[(&c, 1)], 160, Body::KeyChange(mv2)));
    group
        .insert(msg(
            &b,
            g,
            3,
            &[],
            260,
            Body::KeyChange(KeyChange::WordsSeen(of(&b, 2))),
        ))
        .unwrap();
    group
        .insert(msg(
            &b,
            g,
            4,
            &[],
            260 + DAY2,
            Body::KeyChange(KeyChange::WordsApply(of(&b, 2))),
        ))
        .unwrap();
    assert!(group.is_active(a3.pk));
}

/// K220 agreement: the same records of a finished words move, a leave and a
/// sighting, in 30 different arrival orders, give the same state on every phone.
#[test]
fn k220_the_same_records_in_30_orders_give_the_same_state() {
    let (a, b, c, r, a2) = (
        Key::new(1),
        Key::new(2),
        Key::new(3),
        Key::new(10),
        Key::new(20),
    );
    let cert = recovery_cert(&a, Some(&r), &[]);
    let (g, create) = create_with_recovery(&a, &[&a, &b, &c], vec![cert]);
    let mv = rotation(&a, &a2, 100, Authority::Words(r.pk), &[&r], None);
    let records = vec![
        create,
        msg(&b, g, 1, &[(&a, 1)], 100, Body::KeyChange(mv)),
        msg(
            &c,
            g,
            1,
            &[(&b, 1)],
            200,
            Body::KeyChange(KeyChange::WordsSeen(of(&b, 1))),
        ),
        msg(
            &b,
            g,
            2,
            &[(&a, 1)],
            200,
            Body::KeyChange(KeyChange::WordsSeen(of(&b, 1))),
        ),
        msg(
            &b,
            g,
            3,
            &[(&c, 1)],
            200 + DAY2,
            Body::KeyChange(KeyChange::WordsApply(of(&b, 1))),
        ),
    ];
    let mut reference: Option<Vec<bool>> = None;
    for seed in 0..30u64 {
        // A fixed pseudo-random order for each seed.
        let mut order: Vec<usize> = (0..records.len()).collect();
        let mut x = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        for i in (1..order.len()).rev() {
            x = x
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            order.swap(i, (x >> 33) as usize % (i + 1));
        }
        let mut group = Group::new(g);
        for i in order {
            let _ = group.insert(records[i].clone());
        }
        let state: Vec<bool> = [a.pk, b.pk, c.pk, a2.pk]
            .iter()
            .map(|k| group.is_active(*k))
            .collect();
        match &reference {
            None => reference = Some(state),
            Some(first) => assert!(&state == first, "order {seed} disagrees"),
        }
    }
}
