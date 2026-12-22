//! Three Amigos recovery (ADR 0063): friends vouch in person for the new
//! phone of someone who lost theirs, and contacts follow the move after 48
//! hours. Phones over an in-memory transport and directory; the clock is
//! moved on by hand, so days pass in milliseconds.

mod amigos_world;

use amigos_world::*;

use firl_node::Identity;
use firl_types::PublicKey;
use std::collections::BTreeMap;

#[test]
fn three_friends_vouch_and_contacts_follow_after_48_hours() {
    let (mut sim, g) = before_the_loss();
    let n = vouched(&mut sim);
    // Not yet: the move counts 48 hours after it was made.
    sim.later(3 * DAY - 2 * DAY);
    sim.look();
    assert!(sim.knows(4, 0) && !sim.knows(4, n), "too early");
    sim.later(2 * DAY);
    sim.look();
    assert!(sim.knows(4, n) && !sim.knows(4, 0), "C follows the move");
    assert!(sim.knows(n, 4), "and the new phone knows C");
    for f in 1..4 {
        assert!(
            sim.knows(f, n) && !sim.knows(f, 0),
            "friend {f} follows too"
        );
    }
    // In the group, the new phone takes the old key's place.
    let active = |i: usize, who: usize| sim.d(i).node().group(g).unwrap().is_active(sim.id(who));
    assert!(active(4, n) && !active(4, 0));
    assert!(
        sim.d(n).node().group(g).is_some(),
        "the new phone has the group"
    );
    assert!(active(n, n), "and is in it");
}

/// 🔒 Fewer friends than needed, or someone not chosen, can't vouch.
#[test]
fn too_few_or_wrong_vouchers_are_refused() {
    let (mut sim, _) = before_the_loss();
    let (n, _) = sim.phone(false);
    sim.meet(n, 1);
    block_on(sim.d(1).vouch_for(sim.id(n), sim.id(0))).unwrap();
    let two = [sim.id(1), sim.id(2)];
    assert!(block_on(sim.d(n).choose_vouchers(&two)).is_err());
    let with_c = [sim.id(1), sim.id(2), sim.id(4)];
    assert!(block_on(sim.d(n).choose_vouchers(&with_c)).is_err());
}

/// 🔒 A contact K didn't choose can't start a recovery of K.
#[test]
fn only_a_chosen_friend_can_vouch() {
    let (mut sim, _) = before_the_loss();
    let (n, _) = sim.phone(false);
    sim.meet(n, 4);
    assert!(block_on(sim.d(4).vouch_for(sim.id(n), sim.id(0))).is_err());
    assert!(sim.d(n).node().lost_key().is_none());
}

/// 🔒 A friend vouches for one new phone of a key per 30 days: a second
/// phone claiming to be K's is refused.
#[test]
fn a_friend_vouches_for_one_new_phone_a_month() {
    let (mut sim, _) = before_the_loss();
    vouched(&mut sim);
    let (m, _) = sim.phone(false);
    sim.meet(m, 1);
    assert!(block_on(sim.d(1).vouch_for(sim.id(m), sim.id(0))).is_err());
    sim.later(31 * DAY);
    block_on(sim.d(1).vouch_for(sim.id(m), sim.id(0))).unwrap();
}

/// 🔒 A phone that is in use (it has a group) won't take another's key.
#[test]
fn a_phone_in_use_wont_take_a_lost_key() {
    let (mut sim, _) = before_the_loss();
    let (n, _) = sim.phone(false);
    sim.meet(n, 1);
    sim.meet(n, 2);
    sim.meet(1, 2);
    block_on(sim.d(n).create_group("mine", &[sim.id(1), sim.id(2)])).unwrap();
    sim.settle();
    assert!(block_on(sim.d(1).vouch_for(sim.id(n), sim.id(0))).is_err());
    assert!(sim.d(n).node().lost_key().is_none());
}

/// 🔒 Whoever holds K's unlocked phone names new friends and gets them to
/// vouch at once: contacts still go by the friends who counted when the
/// move was made, so it's refused.
#[test]
fn friends_swapped_by_a_thief_dont_count() {
    let mut sim = Sim::new();
    for _ in 0..7 {
        sim.phone(false);
    }
    // K (0), true friends 1–3, the thief's accomplices 4–6 (also K's
    // contacts), and C is 1.
    for i in 1..7 {
        sim.meet(0, i);
    }
    block_on(
        sim.d(0)
            .choose_recovery_friends(&[sim.id(1), sim.id(2), sim.id(3)], None),
    )
    .unwrap();
    sim.settle();
    sim.later(3 * DAY);
    sim.settle();
    // The thief swaps the friends and the phone goes quiet.
    block_on(
        sim.d(0)
            .choose_recovery_friends(&[sim.id(4), sim.id(5), sim.id(6)], None),
    )
    .unwrap();
    sim.settle();
    sim.lose(0);
    let (n, _) = sim.phone(false);
    // The accomplices only count for vouching after 48 hours.
    sim.meet(n, 4);
    assert!(block_on(sim.d(4).vouch_for(sim.id(n), sim.id(0))).is_err());
    let _ = n;
}

/// The recovery under way survives the new phone restarting.
#[test]
fn a_recovery_under_way_survives_a_restart() {
    let (mut sim, _) = before_the_loss();
    let (n, _) = sim.phone(false);
    sim.meet(n, 1);
    block_on(sim.d(1).vouch_for(sim.id(n), sim.id(0))).unwrap();
    block_on(sim.d(n).choose_vouchers(&[sim.id(1), sim.id(2), sim.id(3)])).unwrap();
    sim.restart(n);
    let lost = sim.d(n).node().lost_key().unwrap();
    assert_eq!(lost.signed, vec![sim.id(1)]);
    assert_eq!(lost.vouchers.len(), 3);
}

/// 🔒 A rotation signed by people K didn't choose, left in K's vouched
/// slots, is ignored by contacts.
#[test]
fn a_forged_rotation_in_the_directory_is_ignored() {
    use firl_node::directory;
    use firl_ports::Directory;
    use firl_protocol::records::{Authority, KeyRotation, RotationBody};
    use firl_protocol::ProtocolVersion;
    let mut sim = Sim::new();
    for _ in 0..8 {
        sim.phone(false);
    }
    // K (0), friends 1–3, contact C (4), forgers 5–7 (K's contacts too).
    for i in 1..8 {
        sim.meet(0, i);
    }
    block_on(
        sim.d(0)
            .choose_recovery_friends(&[sim.id(1), sim.id(2), sim.id(3)], None),
    )
    .unwrap();
    sim.settle();
    sim.lose(0);
    let (n, _) = sim.phone(false);
    let mut forgers = vec![sim.id(5), sim.id(6), sim.id(7)];
    forgers.sort();
    let body = RotationBody {
        version: ProtocolVersion::CURRENT,
        old: sim.id(0),
        new: sim.id(n),
        created_at: sim.now(),
        authority: Authority::Friends(forgers),
    };
    let by: BTreeMap<PublicKey, Identity> = (5..8)
        .chain([n])
        .map(|i| (sim.id(i), sim.phones[i].identity.clone()))
        .collect();
    let rotation = KeyRotation::sign(body, |k, b| by[&k].sign(b)).unwrap();
    for f in 1..4 {
        let (slot, value) = directory::seal_vouched(&sim.id(f), &rotation).unwrap();
        block_on(sim.dir.publish(slot, value)).unwrap();
    }
    sim.later(4 * DAY);
    // What C finds in K's vouched slots: the forged rotation, and nothing
    // that counts.
    let k = sim.id(0);
    let found: Vec<_> = (1..4)
        .map(|f| {
            let slot = directory::vouched_slot(&k, &sim.id(f));
            (slot, block_on(sim.dir.lookup(slot)).unwrap())
        })
        .collect();
    assert_eq!(
        directory::open_vouched(&k, &found[0].0, &found[0].1).len(),
        1
    );
    let now = sim.now();
    assert_eq!(sim.d(4).node().on_vouched_lookup(k, &found, now), None);
    // The same rotation by the chosen friends would count (the control).
    let mut friends = vec![sim.id(1), sim.id(2), sim.id(3)];
    friends.sort();
    let mut body = rotation.body.clone();
    body.authority = Authority::Friends(friends);
    let by: BTreeMap<PublicKey, Identity> = (1..4)
        .chain([n])
        .map(|i| (sim.id(i), sim.phones[i].identity.clone()))
        .collect();
    let real = KeyRotation::sign(body, |k, b| by[&k].sign(b)).unwrap();
    let (slot, value) = directory::seal_vouched(&sim.id(1), &real).unwrap();
    let found = vec![(slot, vec![value])];
    assert_eq!(
        sim.d(4).node().on_vouched_lookup(k, &found, now),
        Some(sim.id(n))
    );
}

/// 🔒 In a group made before the friends were chosen, they count two days
/// later: a move vouched for at once is refused there.
#[test]
fn friends_chosen_just_now_dont_move_an_older_group() {
    let mut sim = Sim::new();
    for _ in 0..5 {
        sim.phone(false);
    }
    for i in 1..5 {
        sim.meet(0, i);
    }
    sim.meet(1, 4);
    let g = block_on(sim.d(0).create_group("us", &[sim.id(1), sim.id(4)])).unwrap();
    sim.settle();
    block_on(
        sim.d(0)
            .choose_recovery_friends(&[sim.id(1), sim.id(2), sim.id(3)], None),
    )
    .unwrap();
    sim.settle();
    sim.lose(0);
    let n = vouched(&mut sim);
    sim.later(4 * DAY);
    sim.look();
    let active = |i: usize, who: usize| sim.d(i).node().group(g).unwrap().is_active(sim.id(who));
    assert!(!active(4, n), "the group refuses the move");
    assert!(active(4, 0));
}

/// K153 (ADR 0063 part 7): the old phone, still in hand, finds a move its
/// recovery friends signed that it didn't make, and cancels it in the
/// groups it shares. Phone 0 is not lost here: it is the one that cancels.
#[test]
fn the_old_phone_cancels_a_move_it_did_not_make() {
    let (mut sim, g) = before_the_loss_alive();
    // A new phone (5) takes the move, vouched by friends 1, 2 and 3.
    vouched(&mut sim);
    sim.look();
    // Phone 0 looked at its own vouched slots: the move is waiting, kept.
    let pending = sim.d(0).node().pending_move().map(|r| r.body.new);
    assert_eq!(pending, Some(sim.id(5)));
    // The person cancels: posted into the group 0 shares with 1 and 4.
    let posted = block_on(sim.d(0).cancel_move()).unwrap();
    assert_eq!(posted, 1);
    assert!(sim.d(0).node().pending_move().is_none());
    sim.settle();
    // Phone 1 has the cancel, and the group still counts 0 as a member.
    let k = sim.id(0);
    let seen = sim.d(1).node().group(g).unwrap().last_seq(k);
    assert_eq!(seen, sim.d(0).node().group(g).unwrap().last_seq(k));
    assert!(sim.d(1).node().group(g).unwrap().is_active(k));
    // After the 48 hours, the move doesn't take effect in the group.
    sim.later(3 * DAY);
    sim.settle();
    sim.look();
    assert!(sim.d(1).node().group(g).unwrap().is_active(k));
}

/// Nothing to cancel without a move, and no cancel after it took effect.
#[test]
fn a_cancel_needs_a_move_that_is_still_waiting() {
    let (mut sim, _) = before_the_loss_alive();
    assert!(block_on(sim.d(0).cancel_move()).is_err());
    vouched(&mut sim);
    sim.look();
    assert!(sim.d(0).node().pending_move().is_some());
    sim.later(3 * DAY);
    sim.look();
    assert!(block_on(sim.d(0).cancel_move()).is_err());
}

/// The setup of `before_the_loss`, but phone 0 keeps its key.
fn before_the_loss_alive() -> (Sim, firl_protocol::records::GroupId) {
    let mut sim = Sim::new();
    for _ in 0..5 {
        sim.phone(false);
    }
    for i in 1..5 {
        sim.meet(0, i);
    }
    sim.meet(1, 4);
    let g = block_on(sim.d(0).create_group("us", &[sim.id(1), sim.id(4)])).unwrap();
    sim.settle();
    let friends = [sim.id(1), sim.id(2), sim.id(3)];
    block_on(sim.d(0).choose_recovery_friends(&friends, None)).unwrap();
    sim.settle();
    sim.later(2 * DAY);
    sim.settle();
    (sim, g)
}

/// 🔒 K153: a move signed by strangers in K's own vouched slots isn't kept
/// for the person to cancel, so nobody is asked about a forgery.
#[test]
fn a_forged_move_in_the_old_phones_own_slots_is_not_kept() {
    use firl_node::directory;
    use firl_ports::Directory;
    use firl_protocol::records::{Authority, KeyRotation, RotationBody};
    use firl_protocol::ProtocolVersion;
    let (mut sim, _) = before_the_loss_alive();
    // Strangers 5 and 6 (not K's friends) sign a move to 7.
    sim.phone(false);
    sim.phone(false);
    sim.phone(false);
    let mut forgers = vec![sim.id(5), sim.id(6)];
    forgers.sort();
    let body = RotationBody {
        version: ProtocolVersion::CURRENT,
        old: sim.id(0),
        new: sim.id(7),
        created_at: sim.now(),
        authority: Authority::Friends(forgers),
    };
    let by: BTreeMap<PublicKey, Identity> = [5, 6, 7]
        .into_iter()
        .map(|i| (sim.id(i), sim.phones[i].identity.clone()))
        .collect();
    let rotation = KeyRotation::sign(body, |k, b| by[&k].sign(b)).unwrap();
    for f in 1..4 {
        let (slot, value) = directory::seal_vouched(&sim.id(f), &rotation).unwrap();
        block_on(sim.dir.publish(slot, value)).unwrap();
    }
    let k = sim.id(0);
    let found: Vec<_> = (1..4)
        .map(|f| {
            let slot = directory::vouched_slot(&k, &sim.id(f));
            (slot, block_on(sim.dir.lookup(slot)).unwrap())
        })
        .collect();
    let now = sim.now();
    assert!(!sim.d(0).node().on_own_move_found(&found, now).unwrap());
    assert!(sim.d(0).node().pending_move().is_none());
}

/// K153: a contact who finds the old phone's cancel in the vouched slots
/// refuses the move; the same move, looked at before the cancel was
/// published, is still followed (the control).
#[test]
fn a_contact_refuses_a_move_the_old_phone_cancelled() {
    use firl_node::directory;
    use firl_ports::Directory;
    let (mut sim, _) = before_the_loss_alive();
    vouched(&mut sim);
    sim.look();
    let k = sim.id(0);
    let found = |sim: &Sim| -> Vec<_> {
        (1..4)
            .map(|f| {
                let slot = directory::vouched_slot(&k, &sim.id(f));
                (slot, block_on(sim.dir.lookup(slot)).unwrap())
            })
            .collect()
    };
    // Before the cancel: a snapshot of the cards, and the cancel itself.
    let before = found(&sim);
    block_on(sim.d(0).cancel_move()).unwrap();
    let after = found(&sim);
    // Past the 48 hours: the snapshot without the cancel is followed (the
    // control), the cards with it are refused by contact K's contact 4.
    sim.later(3 * DAY);
    let now = sim.now();
    assert_eq!(
        sim.d(4).node().on_vouched_lookup(k, &before, now),
        Some(sim.id(5))
    );
    assert_eq!(sim.d(4).node().on_vouched_lookup(k, &after, now), None);
}

/// K153: a kept move, and the cancel after it, survive the old phone
/// restarting.
#[test]
fn the_kept_move_survives_a_restart() {
    let (mut sim, _) = before_the_loss_alive();
    vouched(&mut sim);
    sim.look();
    assert!(sim.d(0).node().pending_move().is_some());
    sim.restart(0);
    assert!(sim.d(0).node().pending_move().is_some());
    block_on(sim.d(0).cancel_move()).unwrap();
    sim.restart(0);
    assert!(sim.d(0).node().pending_move().is_none());
    // The cancel is still there for the friends' cards to be cancelled again.
    assert!(!sim.d(0).node().own_cancel_values().is_empty());
}

/// ADR 0069 item 4: a contact that has seen a words move hints the lost key
/// to contacts that share a chat with it. A hint makes the next lookup of
/// that key happen at once, even though the contact was just looked at (the
/// usual schedule would wait a day).
#[test]
fn a_move_hint_makes_the_next_lookup_of_the_lost_key_happen_at_once() {
    let (sim, _) = before_the_loss_alive();
    let owner = sim.id(0);
    sim.look();
    let now = sim.now();
    // Phone 4 shares a chat with the owner, and was just looked at: nothing due.
    assert!(!sim
        .d(4)
        .node()
        .vouch_lookups(now)
        .iter()
        .any(|(k, _)| *k == owner));
    // Phone 1 (also in the chat) hints; phone 4 hears it.
    let targets = sim.d(1).node().move_hint_targets(owner);
    assert!(targets.contains(&sim.id(4)), "a chat-mate is hinted");
    assert!(!targets.contains(&sim.id(2)) && !targets.contains(&sim.id(3)));
    let mut to_sync = Vec::new();
    let (answer, _) = sim
        .d(4)
        .node()
        .handle(
            sim.id(1),
            firl_protocol::records::Packet::MoveHint { old: owner },
            now,
            &mut to_sync,
        )
        .unwrap();
    assert!(matches!(answer, firl_protocol::records::Packet::Ack));
    // Now it's due at once, and the hint is spent by that lookup.
    assert!(sim
        .d(4)
        .node()
        .vouch_lookups(now)
        .iter()
        .any(|(k, _)| *k == owner));
    assert!(!sim
        .d(4)
        .node()
        .vouch_lookups(now)
        .iter()
        .any(|(k, _)| *k == owner));
}

/// A hint from someone who is not a contact is refused, and changes nothing.
#[test]
fn a_move_hint_from_a_stranger_is_refused() {
    let (mut sim, _) = before_the_loss_alive();
    let owner = sim.id(0);
    let now = sim.now();
    sim.phone(false);
    let stranger = sim.id(5);
    let mut to_sync = Vec::new();
    let (answer, _) = sim
        .d(4)
        .node()
        .handle(
            stranger,
            firl_protocol::records::Packet::MoveHint { old: owner },
            now,
            &mut to_sync,
        )
        .unwrap();
    assert!(matches!(answer, firl_protocol::records::Packet::Refused));
    assert!(!sim
        .d(4)
        .node()
        .vouch_lookups(now)
        .iter()
        .any(|(k, _)| *k == owner));
}
