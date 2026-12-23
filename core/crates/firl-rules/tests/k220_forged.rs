//! K220 probe (not for merge): three forged entries, dated by the colluder,
//! fed to an honest member's group state. Prints what the rules accept.

mod common;

use common::{create_with_recovery, msg, recovery_cert, rotation, Key};
use firl_protocol::records::{
    Authority, Body, EntryRef, GroupId, KeyChange, KeyChangeCancel, SOCIAL_RECOVERY_DELAY_SECS,
};
use firl_rules::{Group, Reject};

const DAY2: u64 = SOCIAL_RECOVERY_DELAY_SECS;
const WEEK: u64 = 7 * 24 * 3600;

fn setup() -> (Key, Key, Key, Key, GroupId, Group) {
    let (a, b, c, r) = (Key::new(1), Key::new(2), Key::new(3), Key::new(10));
    let f: Vec<Key> = (11..16).map(Key::new).collect();
    let fr: Vec<&Key> = f.iter().collect();
    let cert = recovery_cert(&a, Some(&r), &fr);
    let (g, create) = create_with_recovery(&a, &[&a, &b, &c], vec![cert]);
    let mut group = Group::new(g);
    group.insert(create).unwrap();
    (a, b, c, r, g, group)
}

fn put(
    group: &mut Group,
    g: GroupId,
    by: &Key,
    seq: u64,
    deps: &[(&Key, u64)],
    at: u64,
    body: Body,
) -> Result<(), Reject> {
    let r = group.insert(msg(by, g, seq, deps, at, body));
    assert!(group.matches_full_replay(), "incremental != replay");
    r
}

fn of(k: &Key, seq: u64) -> EntryRef {
    EntryRef { author: k.pk, seq }
}

/// Move b:1 dated `t`, sighting by c:1 at `t+1`, apply by b:2 at `t+1+48h`
/// citing only c:1. `now` is when the honest phone looks: a week later.
fn forged(extra_before: bool) -> (bool, Vec<Result<(), Reject>>) {
    let (a, b, c, r, g, mut group) = setup();
    let a2 = Key::new(20);
    let t = 100u64;
    if extra_before {
        // A busy group: c posts a chat a day before the move, so the
        // group's latest entry is recent; the colluder builds on the old one.
        let chat = common::chat("recent");
        put(&mut group, g, &a, 2, &[], t + DAY2 / 2, chat).unwrap();
    }
    let mv = rotation(&a, &a2, t, Authority::Words(r.pk), &[&r], None);
    let mut out = Vec::new();
    out.push(put(
        &mut group,
        g,
        &b,
        1,
        &[(&a, 1)],
        t,
        Body::KeyChange(mv),
    ));
    out.push(put(
        &mut group,
        g,
        &c,
        1,
        &[(&b, 1)],
        t + 1,
        Body::KeyChange(KeyChange::WordsSeen(of(&b, 1))),
    ));
    out.push(put(
        &mut group,
        g,
        &b,
        2,
        &[(&c, 1)],
        t + 1 + DAY2,
        Body::KeyChange(KeyChange::WordsApply(of(&b, 1))),
    ));
    let _ = WEEK;
    (group.is_active(a2.pk), out)
}

#[test]
fn k220_a_quiet_week_three_forged_entries() {
    let (active, out) = forged(false);
    eprintln!("K220 forged quiet: results {out:?}, new key active = {active}");
}

#[test]
fn k220_b_busy_group_old_floor() {
    let (active, out) = forged(true);
    eprintln!("K220 forged busy: results {out:?}, new key active = {active}");
}

#[test]
fn k220_c_old_phone_cancel_sent_at_once() {
    let (a, b, c, r, g, mut group) = setup();
    let a2 = Key::new(20);
    let t = 100u64;
    let mv = rotation(&a, &a2, t, Authority::Words(r.pk), &[&r], None);
    let _ = put(&mut group, g, &b, 1, &[(&a, 1)], t, Body::KeyChange(mv));
    let _ = put(
        &mut group,
        g,
        &c,
        1,
        &[(&b, 1)],
        t + 1,
        Body::KeyChange(KeyChange::WordsSeen(of(&b, 1))),
    );
    // The old phone sees the move at once and cancels, dated just after.
    let cancel = KeyChangeCancel::sign(a.pk, t + 2, a.signer()).unwrap();
    let c1 = put(
        &mut group,
        g,
        &a,
        2,
        &[(&b, 1)],
        t + 2,
        Body::KeyChange(KeyChange::Cancel(cancel)),
    );
    // The colluder applies without citing the cancel.
    let apply = put(
        &mut group,
        g,
        &b,
        2,
        &[(&c, 1)],
        t + 1 + DAY2,
        Body::KeyChange(KeyChange::WordsApply(of(&b, 1))),
    );
    eprintln!(
        "K220 cancel: cancel {c1:?}, apply not citing it {apply:?}, new key active = {}",
        group.is_active(a2.pk)
    );
}

#[test]
fn k220_d_cancel_inserted_after_the_apply() {
    let (a, b, c, r, g, mut group) = setup();
    let a2 = Key::new(20);
    let t = 100u64;
    let mv = rotation(&a, &a2, t, Authority::Words(r.pk), &[&r], None);
    let _ = put(&mut group, g, &b, 1, &[(&a, 1)], t, Body::KeyChange(mv));
    let _ = put(&mut group, g, &c, 1, &[(&b, 1)], t + 1, Body::KeyChange(KeyChange::WordsSeen(of(&b, 1))));
    let apply = put(&mut group, g, &b, 2, &[(&c, 1)], t + 1 + DAY2, Body::KeyChange(KeyChange::WordsApply(of(&b, 1))));
    let cancel = KeyChangeCancel::sign(a.pk, t + 2, a.signer()).unwrap();
    let c1 = put(&mut group, g, &a, 2, &[(&b, 1)], t + 2, Body::KeyChange(KeyChange::Cancel(cancel)));
    eprintln!("K220 reverse: apply {apply:?}, cancel inserted later {c1:?}, new key active = {}", group.is_active(a2.pk));
}

const SIGHT_B: u64 = 101;

fn move_by_b(a: &Key, b: &Key, g: GroupId, group: &mut Group, r: &Key) -> Key {
    let a2 = Key::new(20);
    let mv = rotation(a, &a2, 100, Authority::Words(r.pk), &[r], None);
    let _ = put(group, g, b, 1, &[(a, 1)], 100, Body::KeyChange(mv));
    a2
}

#[test]
fn k220_e_probe_one_dishonest_plus_honest_auto_apply() {
    let (a, b, c, r, g, mut group) = setup();
    let a2 = move_by_b(&a, &b, g, &mut group, &r);
    let sight_b = put(&mut group, g, &b, 2, &[], SIGHT_B, Body::KeyChange(KeyChange::WordsSeen(of(&b, 1))));
    let apply = put(&mut group, g, &c, 1, &[(&b, 2)], SIGHT_B + DAY2, Body::KeyChange(KeyChange::WordsApply(of(&b, 1))));
    eprintln!("K220 e (one dishonest + honest auto-apply): sighting {sight_b:?}, apply {apply:?}, active = {}", group.is_active(a2.pk));
}

#[test]
fn k220_f_probe_two_dishonest() {
    let (a, b, c, r, g, mut group) = setup();
    let a2 = move_by_b(&a, &b, g, &mut group, &r);
    let _ = put(&mut group, g, &b, 2, &[], SIGHT_B, Body::KeyChange(KeyChange::WordsSeen(of(&b, 1))));
    let _ = put(&mut group, g, &c, 1, &[(&b, 1)], SIGHT_B + 1, Body::KeyChange(KeyChange::WordsSeen(of(&b, 1))));
    let apply = put(&mut group, g, &b, 3, &[(&c, 1)], SIGHT_B + 1 + DAY2, Body::KeyChange(KeyChange::WordsApply(of(&b, 1))));
    eprintln!("K220 f (two dishonest): apply {apply:?}, active = {}", group.is_active(a2.pk));
}

#[test]
fn k220_g_probe_cancel_order_independence() {
    // Two sightings (b, c), then old key a cancels dated 110, apply by b dated later without citing the cancel.
    for cancel_first in [true, false] {
        let (a, b, c, r, g, mut group) = setup();
        let a2 = move_by_b(&a, &b, g, &mut group, &r);
        let _ = put(&mut group, g, &b, 2, &[], SIGHT_B, Body::KeyChange(KeyChange::WordsSeen(of(&b, 1))));
        let _ = put(&mut group, g, &c, 1, &[(&b, 1)], SIGHT_B + 1, Body::KeyChange(KeyChange::WordsSeen(of(&b, 1))));
        let cancel = KeyChangeCancel::sign(a.pk, 110, a.signer()).unwrap();
        let (apply, cancel_res) = if cancel_first {
            let cr = put(&mut group, g, &a, 2, &[], 110, Body::KeyChange(KeyChange::Cancel(cancel)));
            let ap = put(&mut group, g, &b, 3, &[(&c, 1)], SIGHT_B + 1 + DAY2, Body::KeyChange(KeyChange::WordsApply(of(&b, 1))));
            (ap, cr)
        } else {
            let ap = put(&mut group, g, &b, 3, &[(&c, 1)], SIGHT_B + 1 + DAY2, Body::KeyChange(KeyChange::WordsApply(of(&b, 1))));
            let cr = put(&mut group, g, &a, 2, &[], 110, Body::KeyChange(KeyChange::Cancel(cancel)));
            (ap, cr)
        };
        eprintln!("K220 g (cancel_first={cancel_first}): cancel {cancel_res:?}, apply {apply:?}, new key active = {}", group.is_active(a2.pk));
    }
}

#[test]
fn k220_h_probe_two_person_chat() {
    let (a, b, r) = (Key::new(1), Key::new(2), Key::new(10));
    let f: Vec<Key> = (11..16).map(Key::new).collect();
    let fr: Vec<&Key> = f.iter().collect();
    let cert = recovery_cert(&a, Some(&r), &fr);
    let (g, create) = create_with_recovery(&a, &[&a, &b], vec![cert]);
    let mut group = Group::new(g);
    group.insert(create).unwrap();
    let a2 = Key::new(20);
    let mv = rotation(&a, &a2, 100, Authority::Words(r.pk), &[&r], None);
    let _ = put(&mut group, g, &b, 1, &[(&a, 1)], 100, Body::KeyChange(mv));
    let _ = put(&mut group, g, &b, 2, &[], SIGHT_B, Body::KeyChange(KeyChange::WordsSeen(of(&b, 1))));
    let apply = put(&mut group, g, &b, 3, &[], SIGHT_B + DAY2, Body::KeyChange(KeyChange::WordsApply(of(&b, 1))));
    eprintln!("K220 h (two-person chat, one member): apply {apply:?}, active = {}", group.is_active(a2.pk));
}

#[test]
fn k220_i_backdated_cancel_after_an_honest_recovery() {
    // Honest recovery: two sightings (b, c), apply by b at SIGHT+DAY2.
    for inside_wait in [true, false] {
        let (a, b, c, r, g, mut group) = setup();
        let a2 = move_by_b(&a, &b, g, &mut group, &r);
        let _ = put(&mut group, g, &b, 2, &[], SIGHT_B, Body::KeyChange(KeyChange::WordsSeen(of(&b, 1))));
        let _ = put(&mut group, g, &c, 1, &[(&b, 1)], SIGHT_B + 1, Body::KeyChange(KeyChange::WordsSeen(of(&b, 1))));
        let apply = put(&mut group, g, &b, 3, &[(&c, 1)], SIGHT_B + 1 + DAY2, Body::KeyChange(KeyChange::WordsApply(of(&b, 1))));
        assert!(group.is_active(a2.pk), "honest recovery applied");
        // Thief with the old phone signs a cancel later, dated inside or after the wait.
        let date = if inside_wait { 110 } else { SIGHT_B + 2 + DAY2 };
        let cancel = KeyChangeCancel::sign(a.pk, date, a.signer()).unwrap();
        let res = put(&mut group, g, &a, 2, &[], date, Body::KeyChange(KeyChange::Cancel(cancel)));
        eprintln!("K220 i (cancel dated {date}, inside wait={inside_wait}): apply {apply:?}, forged cancel {res:?}, new key active = {}", group.is_active(a2.pk));
    }
}

#[test]
fn k220_j_five_members_two_and_three_dishonest() {
    let (a, b, c, d, e, r) = (Key::new(1), Key::new(2), Key::new(3), Key::new(4), Key::new(5), Key::new(10));
    let f: Vec<Key> = (11..16).map(Key::new).collect();
    let fr: Vec<&Key> = f.iter().collect();
    let cert = recovery_cert(&a, Some(&r), &fr);
    let (g, create) = create_with_recovery(&a, &[&a, &b, &c, &d, &e], vec![cert]);
    let mut group = Group::new(g);
    group.insert(create).unwrap();
    let a2 = move_by_b(&a, &b, g, &mut group, &r);
    // Two dishonest sightings (b, c) and an apply by d: refused (2 of 4 others is not more than half).
    let _ = put(&mut group, g, &b, 2, &[], SIGHT_B, Body::KeyChange(KeyChange::WordsSeen(of(&b, 1))));
    let _ = put(&mut group, g, &c, 1, &[(&b, 1)], SIGHT_B + 1, Body::KeyChange(KeyChange::WordsSeen(of(&b, 1))));
    let two = put(&mut group, g, &d, 1, &[(&c, 1)], SIGHT_B + 1 + DAY2, Body::KeyChange(KeyChange::WordsApply(of(&b, 1))));
    eprintln!("K220 j (5 members, 2 sightings): apply {two:?}, active = {}", group.is_active(a2.pk));
    // A third sighting (d) by an honest member, then apply by e.
    let sd = put(&mut group, g, &d, 2, &[(&c, 1), (&d, 1)], SIGHT_B + 2, Body::KeyChange(KeyChange::WordsSeen(of(&b, 1))));
    eprintln!("K220 j third sighting: {sd:?}");
    let three = put(&mut group, g, &e, 1, &[(&d, 2)], SIGHT_B + 2 + DAY2, Body::KeyChange(KeyChange::WordsApply(of(&b, 1))));
    eprintln!("K220 j (5 members, 3 sightings): apply {three:?}, active = {}", group.is_active(a2.pk));
}

#[test]
fn k220_l_missing_dependency_is_buffered() {
    let (a, b, c, d, e, r) = (Key::new(1), Key::new(2), Key::new(3), Key::new(4), Key::new(5), Key::new(10));
    let f: Vec<Key> = (11..16).map(Key::new).collect();
    let fr: Vec<&Key> = f.iter().collect();
    let cert = recovery_cert(&a, Some(&r), &fr);
    let (g, create) = create_with_recovery(&a, &[&a, &b, &c, &d, &e], vec![cert]);
    let mut group = Group::new(g);
    group.insert(create).unwrap();
    let a2 = move_by_b(&a, &b, g, &mut group, &r);
    let _ = put(&mut group, g, &b, 2, &[], SIGHT_B, Body::KeyChange(KeyChange::WordsSeen(of(&b, 1))));
    let _ = put(&mut group, g, &c, 1, &[(&b, 1)], SIGHT_B + 1, Body::KeyChange(KeyChange::WordsSeen(of(&b, 1))));
    let _ = put(&mut group, g, &d, 1, &[(&c, 1)], SIGHT_B + 2, Body::KeyChange(KeyChange::WordsSeen(of(&b, 1))));
    let r2 = put(&mut group, g, &e, 1, &[(&d, 1), (&b, 9)], SIGHT_B + 2 + DAY2, Body::KeyChange(KeyChange::WordsApply(of(&b, 1))));
    eprintln!("K220 l: apply with a missing dependency {r2:?}, active = {}", group.is_active(a2.pk));
}

#[test]
fn k220_k_five_members_clean_three_sightings() {
    let (a, b, c, d, e, r) = (Key::new(1), Key::new(2), Key::new(3), Key::new(4), Key::new(5), Key::new(10));
    let f: Vec<Key> = (11..16).map(Key::new).collect();
    let fr: Vec<&Key> = f.iter().collect();
    let cert = recovery_cert(&a, Some(&r), &fr);
    let (g, create) = create_with_recovery(&a, &[&a, &b, &c, &d, &e], vec![cert]);
    let mut group = Group::new(g);
    group.insert(create).unwrap();
    let a2 = move_by_b(&a, &b, g, &mut group, &r);
    let s_b = put(&mut group, g, &b, 2, &[], SIGHT_B, Body::KeyChange(KeyChange::WordsSeen(of(&b, 1))));
    let s_c = put(&mut group, g, &c, 1, &[(&b, 1)], SIGHT_B + 1, Body::KeyChange(KeyChange::WordsSeen(of(&b, 1))));
    let s_d = put(&mut group, g, &d, 1, &[(&c, 1)], SIGHT_B + 2, Body::KeyChange(KeyChange::WordsSeen(of(&b, 1))));
    eprintln!("K220 k sightings: b {s_b:?} c {s_c:?} d {s_d:?}");
    let apply = put(&mut group, g, &e, 1, &[(&d, 1), (&b, 2)], SIGHT_B + 2 + DAY2, Body::KeyChange(KeyChange::WordsApply(of(&b, 1))));
    eprintln!("K220 k: apply {apply:?}, active = {}, awaiting = {}", group.is_active(a2.pk), group.words_awaiting().len());
}
