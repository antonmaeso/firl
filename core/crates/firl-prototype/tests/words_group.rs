//! Words moves in groups (ADR 0069, K220), played out with simulated phones.
//! The members' phones sight a move and apply it by themselves; the rule is
//! that another member's sighting, 48 hours before the apply, must exist.

use firl_protocol::records::SOCIAL_RECOVERY_DELAY_SECS;
use firl_prototype::identity::Identity;
use firl_prototype::message::Body;
use firl_prototype::sim::Sim;
use firl_prototype::GroupId;

const HOUR: u64 = 3600;

/// Everyone in `names` has met everyone, and `founder` made the group.
fn sim_with_group(names: &[&str], founder: &str, members: &[&str]) -> (Sim, GroupId) {
    let mut sim = Sim::new(names);
    for (i, a) in names.iter().enumerate() {
        for b in &names[i + 1..] {
            sim.meet(a, b);
        }
    }
    let g = sim.create_group(founder, "Group", members).unwrap();
    sync_all(&mut sim, names, g);
    (sim, g)
}

fn sync_all(sim: &mut Sim, names: &[&str], g: GroupId) {
    for _ in 0..2 {
        for n in names {
            sim.sync(n, g);
        }
    }
}

/// One hour passes: every online phone does what is due, then syncs.
fn hour(sim: &mut Sim, names: &[&str], g: GroupId) {
    sim.tick(HOUR);
    sync_all(sim, names, g);
}

fn active(sim: &mut Sim, who: &str, g: GroupId, key: &str) -> bool {
    let k = sim.id(key);
    sim.phone(who).groups[&g].rules().is_active(k)
}

/// The thief's new key, and the words move of `alice` made with `words`.
fn move_of(
    sim: &Sim,
    words: &str,
    created_at: u64,
) -> (Identity, firl_protocol::records::KeyChange) {
    let new_key = Identity::generate();
    let mv = sim
        .words_move("Alice", words, &new_key, created_at)
        .unwrap();
    (new_key, mv)
}

#[test]
fn a_backdated_move_waits_for_another_member_to_sight_it() {
    let names = ["Alice", "Bob", "Carol"];
    let (mut sim, g) = sim_with_group(&names, "Alice", &["Bob", "Carol"]);
    let words = sim.recovery_words("Alice");
    // The thief backdates the move a week, and a member relays it.
    let (new_key, mv) = move_of(&sim, &words, 1);
    let _ = sim.compose("Bob", g, Body::KeyChange(mv));
    sync_all(&mut sim, &names, g);
    for _ in 0..(SOCIAL_RECOVERY_DELAY_SECS / HOUR - 2) {
        hour(&mut sim, &names, g);
    }
    // 46 hours after the first sighting, nothing counts yet.
    assert!(active(&mut sim, "Carol", g, "Alice"));
    for _ in 0..4 {
        hour(&mut sim, &names, g);
    }
    assert!(!active(&mut sim, "Carol", g, "Alice"));
    let new_id = new_key.id();
    assert!(sim.phone("Carol").groups[&g].rules().is_active(new_id));
}

#[test]
fn in_a_two_person_chat_the_other_member_sights_and_applies() {
    let names = ["Alice", "Bob"];
    let (mut sim, g) = sim_with_group(&names, "Alice", &["Bob"]);
    let words = sim.recovery_words("Alice");
    let (new_key, mv) = move_of(&sim, &words, 1);
    let _ = sim.compose("Bob", g, Body::KeyChange(mv));
    sync_all(&mut sim, &names, g);
    for _ in 0..(SOCIAL_RECOVERY_DELAY_SECS / HOUR - 2) {
        hour(&mut sim, &names, g);
    }
    assert!(active(&mut sim, "Bob", g, "Alice"));
    for _ in 0..4 {
        hour(&mut sim, &names, g);
    }
    assert!(!active(&mut sim, "Bob", g, "Alice"));
    assert!(sim.phone("Bob").groups[&g].rules().is_active(new_key.id()));
}

#[test]
fn a_quiet_group_waits_until_a_member_is_online() {
    let names = ["Alice", "Bob", "Carol"];
    let (mut sim, g) = sim_with_group(&names, "Alice", &["Bob", "Carol"]);
    let words = sim.recovery_words("Alice");
    let (_new_key, mv) = move_of(&sim, &words, 1);
    let _ = sim.compose("Bob", g, Body::KeyChange(mv));
    sync_all(&mut sim, &names, g);
    sim.set_online("Bob", false);
    sim.set_online("Carol", false);
    for _ in 0..60 {
        hour(&mut sim, &names, g);
    }
    // Nobody online: nobody sights the move, so nothing is applied.
    sim.set_online("Carol", true);
    for _ in 0..(SOCIAL_RECOVERY_DELAY_SECS / HOUR + 4) {
        hour(&mut sim, &names, g);
    }
    // K220: one sighting is not more than half of the two other members, so
    // Carol alone can't move the key, however long she waits.
    assert!(active(&mut sim, "Carol", g, "Alice"));
    // Bob comes back and sights the move; 48 hours after his sighting it applies.
    sim.set_online("Bob", true);
    for _ in 0..(SOCIAL_RECOVERY_DELAY_SECS / HOUR + 4) {
        hour(&mut sim, &names, g);
    }
    assert!(!active(&mut sim, "Carol", g, "Alice"));
}

#[test]
fn the_old_phone_cancels_a_move_during_the_wait() {
    let names = ["Alice", "Bob", "Carol"];
    let (mut sim, g) = sim_with_group(&names, "Alice", &["Bob", "Carol"]);
    let words = sim.recovery_words("Alice");
    let (_new_key, mv) = move_of(&sim, &words, 1);
    let _ = sim.compose("Bob", g, Body::KeyChange(mv));
    sync_all(&mut sim, &names, g);
    // The members sight it; the old phone hears of it and cancels.
    hour(&mut sim, &names, g);
    sim.cancel_key_change("Alice", g).unwrap();
    sync_all(&mut sim, &names, g);
    for _ in 0..(SOCIAL_RECOVERY_DELAY_SECS / HOUR + 4) {
        hour(&mut sim, &names, g);
    }
    assert!(active(&mut sim, "Carol", g, "Alice"));
    assert!(active(&mut sim, "Bob", g, "Alice"));
}
