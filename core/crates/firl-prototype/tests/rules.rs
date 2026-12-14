//! Roadmap 1.4: the rule engine, played out on simulated phones. Each test
//! ends by checking that every phone agrees (same log ⇒ same state).

use firl_protocol::records::Sealed;
use firl_protocol::records::{GroupRevocation, RemovalVote, VOTE_LIFETIME_SECS};
use firl_prototype::message::{Body, GroupId};
use firl_prototype::sim::{Sim, ACK_DELAY_SECS};
use firl_prototype::Reject;
use firl_rules::{Outcome, Status};

/// Everyone listed syncs, twice, so every phone has every message.
fn sync_all(sim: &mut Sim, g: GroupId, names: &[&str]) {
    for _ in 0..2 {
        for n in names {
            if sim.phone(n).groups.contains_key(&g) {
                sim.sync(n, g);
            }
        }
    }
}

/// Every active member's phone has the same log and the same outcome for
/// every message. "Active" as seen by the fullest log among `names`: people
/// who are out can't sync any more, so their phones may lag behind.
fn assert_agree(sim: &mut Sim, g: GroupId, names: &[&str]) {
    let mut copies = Vec::new();
    for n in names {
        if let Some(r) = sim.phone(n).groups.get(&g) {
            copies.push(r.clone());
        }
    }
    let reference = copies
        .into_iter()
        .max_by_key(|r| r.rules().order().len())
        .expect("someone holds the group");
    let mut views: Vec<(String, Vec<_>)> = Vec::new();
    for n in names {
        let id = sim.id(n);
        if reference.is_active(id) {
            let r = &sim.phone(n).groups[&g];
            views.push((n.to_string(), r.rules().outcomes_in_order()));
        }
    }
    assert!(views.len() >= 2, "nothing to compare");
    for (name, v) in &views[1..] {
        assert_eq!(v, &views[0].1, "{name} disagrees with {}", views[0].0);
    }
}

fn status(sim: &mut Sim, viewer: &str, g: GroupId, who: &str) -> Option<Status> {
    let id = sim.id(who);
    sim.phone(viewer).groups[&g].status(id)
}

// ───────────────────────── unfriend (ADR 0005) ─────────────────────────

#[test]
fn unfriender_leaves_every_shared_group_and_only_those() {
    let all = ["Alice", "Bob", "Carol", "Dan"];
    let mut sim = Sim::new(&all);
    sim.all_meet(&all);
    let with_bob = sim
        .create_group("Carol", "Climbing", &["Alice", "Bob"])
        .unwrap();
    let also_bob = sim.create_group("Dan", "Darts", &["Alice", "Bob"]).unwrap();
    let no_bob = sim
        .create_group("Carol", "Book club", &["Alice", "Dan"])
        .unwrap();

    sim.unfriend("Alice", "Bob");
    for g in [with_bob, also_bob, no_bob] {
        sync_all(&mut sim, g, &all);
    }

    for g in [with_bob, also_bob] {
        for viewer in ["Alice", "Bob"] {
            assert_eq!(status(&mut sim, viewer, g, "Alice"), Some(Status::Left));
            assert_eq!(status(&mut sim, viewer, g, "Bob"), Some(Status::Active));
        }
        assert_agree(&mut sim, g, &all);
    }
    // Alice stays in the group without Bob, and that group never hears
    // about the unfriend.
    assert_eq!(
        status(&mut sim, "Dan", no_bob, "Alice"),
        Some(Status::Active)
    );
    let alice = sim.id("Alice");
    let book_club = &sim.phone("Dan").groups[&no_bob];
    assert!(!book_club
        .range(alice, 1, 99)
        .iter()
        .any(|e| matches!(e.body, Body::Revoke(_))));
}

#[test]
fn unfriended_person_added_later_makes_the_unfriender_leave() {
    let all = ["Alice", "Bob", "Carol"];
    let mut sim = Sim::new(&all);
    sim.all_meet(&all);
    let g = sim.create_group("Carol", "Pizza", &["Alice"]).unwrap();
    sim.unfriend("Alice", "Bob"); // not posted: Bob isn't in this group
                                  // Carol (who doesn't know) adds Bob. They still have a valid MetCert.
    sim.add_member("Carol", "Bob", g).unwrap();
    sync_all(&mut sim, g, &all);
    // Alice's phone saw Bob arrive and posted her unfriend: she leaves, so the
    // two never share the group.
    assert_eq!(status(&mut sim, "Carol", g, "Alice"), Some(Status::Left));
    assert_eq!(status(&mut sim, "Carol", g, "Bob"), Some(Status::Active));
    assert_agree(&mut sim, g, &all);
}

#[test]
fn unfriend_cancels_the_meeting_for_future_adds() {
    // Alice and Bob are in a group; Alice unfriends Bob and leaves. Carol
    // then tries to add Alice back: the unfriend is in the log, so the
    // Alice–Bob meeting no longer counts.
    let all = ["Alice", "Bob", "Carol"];
    let mut sim = Sim::new(&all);
    sim.all_meet(&all);
    let g = sim
        .create_group("Carol", "Pizza", &["Alice", "Bob"])
        .unwrap();
    sim.unfriend("Alice", "Bob");
    sync_all(&mut sim, g, &all);
    let err = sim.add_member("Carol", "Alice", g).unwrap_err();
    assert!(matches!(err, Reject::HaveNotMet(_, _)));
    // Meeting again in person makes it count again.
    sim.now += 60;
    sim.meet("Alice", "Bob");
    sim.add_member("Carol", "Alice", g).unwrap();
    sync_all(&mut sim, g, &all);
    assert_eq!(status(&mut sim, "Bob", g, "Alice"), Some(Status::Active));
    assert_agree(&mut sim, g, &all);
}

// ───────────────────────── approval revoked (ADR 0009) ─────────────────────────

/// Mum supervises Kid; Kid, Sam, Carol and Eve have all met; Mum approved
/// them all.
fn family() -> Sim {
    let mut sim = Sim::new(&["Mum", "Kid", "Sam", "Carol", "Eve"]);
    sim.make_guardian("Mum", "Kid");
    sim.all_meet(&["Kid", "Sam", "Carol", "Eve"]);
    for c in ["Sam", "Carol", "Eve"] {
        sim.approve("Mum", "Kid", c);
    }
    sim
}

const FAMILY: [&str; 5] = ["Mum", "Kid", "Sam", "Carol", "Eve"];

#[test]
fn revoked_approval_makes_the_child_leave_groups_with_that_contact() {
    let mut sim = family();
    let with_sam = sim.create_group("Carol", "Park", &["Kid", "Sam"]).unwrap();
    let without = sim.create_group("Carol", "Chess", &["Kid", "Eve"]).unwrap();
    sim.now += 10;
    sim.revoke_approval("Mum", "Kid", "Sam");
    for g in [with_sam, without] {
        sync_all(&mut sim, g, &FAMILY);
        assert_agree(&mut sim, g, &FAMILY);
    }
    assert_eq!(status(&mut sim, "Sam", with_sam, "Kid"), Some(Status::Left));
    assert_eq!(
        status(&mut sim, "Sam", with_sam, "Sam"),
        Some(Status::Active)
    );
    assert_eq!(
        status(&mut sim, "Eve", without, "Kid"),
        Some(Status::Active)
    );
    // And Kid can't be put back in with Sam.
    let err = sim.add_member("Carol", "Kid", with_sam).unwrap_err();
    assert!(matches!(err, Reject::NotApprovedByParent { .. }));
}

#[test]
fn approving_again_lets_the_child_back_in_with_that_contact() {
    // PLAN.md §4: after a revoked approval the child can't be re-added with
    // that contact "unless the parent approves again".
    let mut sim = family();
    let g = sim.create_group("Carol", "Park", &["Kid", "Sam"]).unwrap();
    sim.now += 10;
    sim.revoke_approval("Mum", "Kid", "Sam");
    sync_all(&mut sim, g, &FAMILY);
    assert_eq!(status(&mut sim, "Carol", g, "Kid"), Some(Status::Left));
    sim.now += 10;
    sim.approve("Mum", "Kid", "Sam");
    sim.add_member("Carol", "Kid", g).unwrap();
    sync_all(&mut sim, g, &FAMILY);
    assert_agree(&mut sim, g, &FAMILY);
    for viewer in ["Carol", "Kid", "Sam"] {
        assert_eq!(
            status(&mut sim, viewer, g, "Kid"),
            Some(Status::Active),
            "{viewer}"
        );
    }
}

#[test]
fn revocation_wins_over_a_racing_add() {
    // Carol adds Sam while, at the same moment, Mum revokes Sam for Kid.
    // Neither phone has seen the other's action. Revocations win: the add is
    // void on every phone, Kid stays, Sam is not in.
    let mut sim = family();
    let g = sim.create_group("Carol", "Park", &["Kid", "Eve"]).unwrap();
    sim.phone("Kid").online = false;
    sim.add_member("Carol", "Sam", g).unwrap(); // Carol's phone: Sam is in
    sim.phone("Carol").online = false;
    sim.phone("Kid").online = true;
    sim.now += 5;
    sim.revoke_approval("Mum", "Kid", "Sam"); // Kid's phone posts it
    sim.phone("Carol").online = true;
    sync_all(&mut sim, g, &FAMILY);
    assert_agree(&mut sim, g, &["Carol", "Kid", "Eve"]);

    for viewer in ["Carol", "Kid", "Eve"] {
        assert_eq!(
            status(&mut sim, viewer, g, "Kid"),
            Some(Status::Active),
            "{viewer}"
        );
        assert_ne!(
            status(&mut sim, viewer, g, "Sam"),
            Some(Status::Active),
            "{viewer}"
        );
    }
    let carol = sim.id("Carol");
    let add = sim.phone("Kid").groups[&g].outcome(carol, 2).cloned();
    assert!(matches!(add, Some(Outcome::Void(_))), "{add:?}");
    assert_agree(&mut sim, g, &FAMILY);
}

#[test]
fn revocation_after_the_add_makes_the_child_leave() {
    // Same, but Kid's phone had already seen Sam's add: the add stands and
    // Kid leaves instead.
    let mut sim = family();
    let g = sim.create_group("Carol", "Park", &["Kid", "Eve"]).unwrap();
    sim.add_member("Carol", "Sam", g).unwrap();
    sync_all(&mut sim, g, &FAMILY);
    sim.now += 5;
    sim.revoke_approval("Mum", "Kid", "Sam");
    sync_all(&mut sim, g, &FAMILY);
    assert_eq!(status(&mut sim, "Eve", g, "Sam"), Some(Status::Active));
    assert_eq!(status(&mut sim, "Eve", g, "Kid"), Some(Status::Left));
    assert_agree(&mut sim, g, &FAMILY);
}

#[test]
fn ended_guardianship_frees_the_child() {
    let mut sim = Sim::new(&["Mum", "Kid", "Sam", "Carol"]);
    sim.make_guardian("Mum", "Kid");
    sim.all_meet(&["Kid", "Sam", "Carol"]);
    sim.approve("Mum", "Kid", "Carol");
    let g = sim.create_group("Carol", "Band", &["Kid"]).unwrap();
    assert!(matches!(
        sim.add_member("Carol", "Sam", g).unwrap_err(),
        Reject::NotApprovedByParent { .. }
    ));
    sim.now += 10;
    sim.end_guardianship("Mum", "Kid");
    sync_all(&mut sim, g, &["Kid", "Carol"]);
    sim.add_member("Carol", "Sam", g).unwrap();
    sync_all(&mut sim, g, &["Kid", "Carol", "Sam"]);
    assert_eq!(status(&mut sim, "Kid", g, "Sam"), Some(Status::Active));
    assert_agree(&mut sim, g, &["Kid", "Carol", "Sam"]);
}

// ───────────────────────── majority vote (ADR 0010) ─────────────────────────

const FOUR: [&str; 4] = ["Alice", "Bob", "Carol", "Dan"];

fn four() -> (Sim, GroupId) {
    let mut sim = Sim::new(&FOUR);
    sim.all_meet(&FOUR);
    let g = sim
        .create_group("Alice", "Flat", &["Bob", "Carol", "Dan"])
        .unwrap();
    (sim, g)
}

#[test]
fn removal_needs_more_than_half_of_the_others() {
    let (mut sim, g) = four();
    sim.vote("Alice", "Dan", g).unwrap();
    sync_all(&mut sim, g, &FOUR);
    assert_eq!(
        status(&mut sim, "Bob", g, "Dan"),
        Some(Status::Active),
        "1 of 3"
    );
    sim.vote("Bob", "Dan", g).unwrap();
    sync_all(&mut sim, g, &FOUR);
    for viewer in ["Alice", "Bob", "Carol"] {
        assert_eq!(status(&mut sim, viewer, g, "Dan"), Some(Status::Removed));
    }
    assert_agree(&mut sim, g, &["Alice", "Bob", "Carol"]);
    // Dan can't sync any more, and anything he still writes is refused.
    assert_eq!(sim.sync("Dan", g).denied_by.len(), 3);
    let dan = sim.phone("Dan").identity.clone();
    let late = sim.phone("Dan").groups[&g]
        .forge(
            &dan,
            0,
            Body::Chat(Sealed {
                session: [0; 32],
                ciphertext: "hello?".as_bytes().to_vec(),
            }),
        )
        .unwrap();
    let err = sim.phone("Alice").groups.get_mut(&g).unwrap().insert(late);
    assert!(matches!(err, Err(Reject::Removed { .. })), "{err:?}");
}

#[test]
fn concurrent_votes_count_once_synced() {
    let (mut sim, g) = four();
    sim.phone("Bob").online = false;
    sim.vote("Alice", "Dan", g).unwrap();
    sim.phone("Bob").online = true;
    sim.vote("Bob", "Dan", g).unwrap(); // hadn't seen Alice's vote
    sync_all(&mut sim, g, &FOUR);
    for viewer in ["Alice", "Bob", "Carol"] {
        assert_eq!(status(&mut sim, viewer, g, "Dan"), Some(Status::Removed));
    }
    assert_agree(&mut sim, g, &["Alice", "Bob", "Carol"]);
}

#[test]
fn votes_expire_after_seven_days() {
    let (mut sim, g) = four();
    sim.vote("Alice", "Dan", g).unwrap();
    sync_all(&mut sim, g, &FOUR);
    sim.now += VOTE_LIFETIME_SECS; // Alice's vote has just expired
    sim.vote("Bob", "Dan", g).unwrap();
    sync_all(&mut sim, g, &FOUR);
    assert_eq!(status(&mut sim, "Carol", g, "Dan"), Some(Status::Active));
    sim.now += 60; // Bob's vote is still live
    sim.vote("Carol", "Dan", g).unwrap();
    sync_all(&mut sim, g, &FOUR);
    assert_eq!(status(&mut sim, "Alice", g, "Dan"), Some(Status::Removed));
    assert_agree(&mut sim, g, &["Alice", "Bob", "Carol"]);
}

#[test]
fn a_backdated_vote_cannot_revive_an_expired_one() {
    // K2 / ADR 0027: Bob's modified app dates his vote back to when Alice's
    // vote was still live, after having seen newer messages.
    let (mut sim, g) = four();
    let voted_at = sim.now;
    sim.vote("Alice", "Dan", g).unwrap();
    sync_all(&mut sim, g, &FOUR);
    sim.now += VOTE_LIFETIME_SECS + 60; // Alice's vote has expired
    sim.send("Carol", g, "still here");
    sync_all(&mut sim, g, &FOUR);
    let (bob, dan) = (sim.phone("Bob").identity.clone(), sim.id("Dan"));
    let vote = RemovalVote::sign(g, bob.id(), dan, voted_at + 1, |b| bob.sign(b)).unwrap();
    let cheat = sim.phone("Bob").groups[&g]
        .forge(&bob, voted_at + 1, Body::Vote(vote))
        .unwrap();
    let err = sim.phone("Alice").groups.get_mut(&g).unwrap().insert(cheat);
    assert_eq!(err, Err(Reject::Backdated));
    assert_eq!(status(&mut sim, "Alice", g, "Dan"), Some(Status::Active));
}

#[test]
fn a_phone_whose_clock_is_behind_still_sends() {
    // An honest phone never sends a void message: if its clock is behind
    // what it has seen, it uses the latest time seen (ADR 0027).
    let (mut sim, g) = four();
    sim.send("Alice", g, "from the future");
    sync_all(&mut sim, g, &FOUR);
    sim.phone("Bob").clock_offset = -3600; // Bob's clock is an hour behind
    sim.send("Bob", g, "hello");
    sync_all(&mut sim, g, &FOUR);
    let texts = sim.texts("Carol", g);
    assert!(texts.iter().any(|t| t.ends_with("hello")), "{texts:?}");
    // Its votes count too.
    sim.vote("Bob", "Dan", g).unwrap();
    sync_all(&mut sim, g, &FOUR);
    sim.vote("Carol", "Dan", g).unwrap();
    sync_all(&mut sim, g, &FOUR);
    assert_eq!(status(&mut sim, "Alice", g, "Dan"), Some(Status::Removed));
    // Bob's phone holds back what others date an hour ahead of its clock
    // (K29) until its clock is right again.
    assert_eq!(status(&mut sim, "Bob", g, "Dan"), Some(Status::Active));
    sim.phone("Bob").clock_offset = 0;
    sync_all(&mut sim, g, &FOUR);
    assert_agree(&mut sim, g, &["Alice", "Bob", "Carol"]);
}

#[test]
fn a_message_dated_far_ahead_doesnt_spread_until_its_time() {
    // K29: a member dates a message a day ahead. Honest phones hold it
    // back, so it doesn't drag their own times forward; once the day has
    // come, it arrives like any other message.
    let (mut sim, g) = four();
    let alice = sim.phone("Alice").identity.clone();
    let day = 86_400;
    let ahead = sim.now + day;
    let rep = sim.phone("Alice").groups.get_mut(&g).unwrap();
    let env = rep.forge(&alice, ahead, Body::Leave).unwrap();
    rep.insert(env).unwrap();
    let report = sim.sync("Bob", g);
    assert_eq!(report.too_early, 1);
    let alice_id = sim.id("Alice");
    assert!(!sim.phone("Bob").groups[&g].has(alice_id, 2));
    // Bob's next message is dated by his own clock, not a day ahead.
    sim.send("Bob", g, "today");
    let bob = sim.id("Bob");
    let latest = sim.phone("Bob").groups[&g].rules().latest_time();
    assert!(latest < ahead, "{latest} vs {ahead}");
    // Carol can't get it from Bob either; only from Alice, and not yet.
    sim.phone("Alice").online = false;
    sim.sync("Carol", g);
    assert!(!sim.phone("Carol").groups[&g].has(alice_id, 2));
    assert!(sim.phone("Carol").groups[&g].has(bob, 1));
    // A day later it is accepted everywhere.
    sim.phone("Alice").online = true;
    sim.now += day;
    sync_all(&mut sim, g, &FOUR);
    assert_eq!(status(&mut sim, "Bob", g, "Alice"), Some(Status::Left));
    assert_agree(&mut sim, g, &FOUR);
}

#[test]
fn removed_members_racing_messages_are_void() {
    let (mut sim, g) = four();
    sim.send("Dan", g, "before");
    sync_all(&mut sim, g, &FOUR);
    sim.phone("Dan").online = false;
    sim.vote("Alice", "Dan", g).unwrap();
    sim.sync("Bob", g);
    sim.vote("Bob", "Dan", g).unwrap();
    sim.send("Dan", g, "racing"); // Dan hasn't seen the votes
    sim.phone("Dan").online = true;
    // Dan's phone is still allowed to answer (it thinks Dan is a member),
    // so others receive "racing", but it doesn't count.
    sync_all(&mut sim, g, &["Alice", "Bob", "Carol"]);
    for viewer in ["Alice", "Bob", "Carol"] {
        let texts = sim.texts(viewer, g);
        assert!(texts.iter().any(|t| t.ends_with("before")), "{viewer}");
        assert!(!texts.iter().any(|t| t.ends_with("racing")), "{viewer}");
    }
    assert_agree(&mut sim, g, &["Alice", "Bob", "Carol"]);
}

#[test]
fn anyone_can_leave() {
    let (mut sim, g) = four();
    sim.leave("Carol", g).unwrap();
    assert!(sim.leave("Carol", g).is_err(), "can't leave twice");
    sync_all(&mut sim, g, &FOUR);
    assert_eq!(status(&mut sim, "Alice", g, "Carol"), Some(Status::Left));
    // A modified app sending more as Carol: refused.
    let carol = sim.phone("Carol").identity.clone();
    let late = sim.phone("Carol").groups[&g]
        .forge(
            &carol,
            0,
            Body::Chat(Sealed {
                session: [0; 32],
                ciphertext: "still here".as_bytes().to_vec(),
            }),
        )
        .unwrap();
    let err = sim.phone("Alice").groups.get_mut(&g).unwrap().insert(late);
    assert!(matches!(err, Err(Reject::Removed { .. })));
}

// ───────────────────────── racing adds ─────────────────────────

#[test]
fn racing_adds_that_break_all_pairs_keep_exactly_one() {
    // Alice adds Dan while Bob adds Erin. Dan and Erin never met, so they
    // can't both be in. Every phone keeps the same one.
    let all = ["Alice", "Bob", "Dan", "Erin"];
    let mut sim = Sim::new(&all);
    sim.all_meet(&["Alice", "Bob", "Dan"]);
    sim.meet("Erin", "Alice");
    sim.meet("Erin", "Bob");
    let g = sim.create_group("Alice", "Pizza", &["Bob"]).unwrap();
    sim.phone("Bob").online = false;
    sim.add_member("Alice", "Dan", g).unwrap();
    sim.phone("Bob").online = true;
    sim.phone("Alice").online = false;
    sim.add_member("Bob", "Erin", g).unwrap();
    sim.phone("Alice").online = true;
    sync_all(&mut sim, g, &all);

    let dan = status(&mut sim, "Alice", g, "Dan") == Some(Status::Active);
    let erin = status(&mut sim, "Alice", g, "Erin") == Some(Status::Active);
    assert!(
        dan ^ erin,
        "exactly one of them is in (dan={dan}, erin={erin})"
    );
    assert_agree(&mut sim, g, &all);
}

/// Each Add carries the MetCerts between the newcomer and the members its
/// author knew of. Two racing adds therefore can't prove the two newcomers
/// met, even if they did: the later one in the order is void (safe), and the
/// adder adds again once synced, now with the newcomers' MetCert.
#[test]
fn racing_adds_of_people_who_met_succeed_on_a_second_try() {
    let all = ["Alice", "Bob", "Dan", "Erin"];
    let mut sim = Sim::new(&all);
    sim.all_meet(&all);
    let g = sim.create_group("Alice", "Pizza", &["Bob"]).unwrap();
    sim.phone("Bob").online = false;
    sim.add_member("Alice", "Dan", g).unwrap();
    sim.phone("Bob").online = true;
    sim.phone("Alice").online = false;
    sim.add_member("Bob", "Erin", g).unwrap();
    sim.phone("Alice").online = true;
    sync_all(&mut sim, g, &all);
    let dan = status(&mut sim, "Alice", g, "Dan") == Some(Status::Active);
    let erin = status(&mut sim, "Alice", g, "Erin") == Some(Status::Active);
    assert!(dan ^ erin, "one add was void");
    let (adder, lost) = if dan {
        ("Bob", "Erin")
    } else {
        ("Alice", "Dan")
    };
    sim.add_member(adder, lost, g).unwrap();
    sync_all(&mut sim, g, &all);
    for viewer in ["Alice", "Bob", "Dan", "Erin"] {
        for who in ["Dan", "Erin"] {
            assert_eq!(status(&mut sim, viewer, g, who), Some(Status::Active));
        }
    }
    assert_agree(&mut sim, g, &all);
}

// ───────────────────────── finality (ADR 0022) ─────────────────────────

/// Carol adds Dan while Alice is away. Alice, still not knowing, unfriends
/// Dan. `settled`: the others acknowledged the add before Alice's unfriend
/// reached anyone.
fn away_unfriend(settled: bool) -> Sim {
    let all = ["Alice", "Bob", "Carol", "Dan"];
    let mut sim = Sim::new(&all);
    sim.all_meet(&all);
    let g = sim
        .create_group("Carol", "Pizza", &["Alice", "Bob"])
        .unwrap();
    sync_all(&mut sim, g, &all);
    sim.phone("Alice").online = false;
    if !settled {
        sim.phone("Bob").online = false;
    }
    sim.add_member("Carol", "Dan", g).unwrap(); // Dan acknowledges on joining
    sim.sync("Dan", g);
    sim.sync("Bob", g); // offline unless settled
    sim.tick(ACK_DELAY_SECS); // the online phones post their `Seen`s (K9)
                              // Alice's phone (or a hacked one claiming so) hasn't seen the add.
    let (alice, dan, now) = (sim.phone("Alice").identity.clone(), sim.id("Dan"), sim.now);
    let r = alice.unfriend(dan, now).unwrap();
    sim.compose("Alice", g, Body::Revoke(GroupRevocation::Contact(r)))
        .unwrap();
    sim.phone("Alice").online = true;
    sim.phone("Bob").online = true;
    sync_all(&mut sim, g, &all);
    sim
}

#[test]
fn an_unfriend_cannot_undo_an_add_everyone_had_accepted() {
    let mut sim = away_unfriend(true);
    let g = *sim.phone("Carol").groups.keys().next().unwrap();
    for viewer in ["Bob", "Carol", "Dan"] {
        assert_eq!(status(&mut sim, viewer, g, "Dan"), Some(Status::Active));
        assert_eq!(status(&mut sim, viewer, g, "Alice"), Some(Status::Left));
    }
    assert_agree(&mut sim, g, &["Bob", "Carol", "Dan"]);
}

#[test]
fn an_unfriend_racing_an_unsettled_add_still_wins() {
    let mut sim = away_unfriend(false);
    let g = *sim.phone("Carol").groups.keys().next().unwrap();
    for viewer in ["Alice", "Bob", "Carol"] {
        assert_ne!(status(&mut sim, viewer, g, "Dan"), Some(Status::Active));
        assert_eq!(status(&mut sim, viewer, g, "Alice"), Some(Status::Active));
    }
    assert_agree(&mut sim, g, &["Alice", "Bob", "Carol"]);
}

#[test]
fn a_chat_message_soon_after_a_change_carries_the_acknowledgement() {
    // K9: Bob receives the group's Create and chats within a minute: no
    // separate `Seen`, and the change is acknowledged all the same.
    let (mut sim, g) = four();
    sim.sync("Bob", g);
    let bob = sim.id("Bob");
    assert!(sim.phone("Bob").groups[&g].needs_ack(bob));
    sim.tick(ACK_DELAY_SECS / 2);
    sim.send("Bob", g, "hi");
    sim.tick(ACK_DELAY_SECS);
    let rep = &sim.phone("Bob").groups[&g];
    assert_eq!(rep.last_seq(bob), 1, "only the chat message");
    assert!(!rep.needs_ack(bob));
}

#[test]
fn without_a_chat_message_a_seen_goes_out_after_the_delay() {
    let (mut sim, g) = four();
    sim.sync("Carol", g);
    let carol = sim.id("Carol");
    sim.tick(ACK_DELAY_SECS - 1);
    assert_eq!(sim.phone("Carol").groups[&g].last_seq(carol), 0);
    sim.tick(1);
    let rep = &sim.phone("Carol").groups[&g];
    assert_eq!(rep.last_seq(carol), 1);
    assert!(matches!(rep.range(carol, 1, 1)[0].body, Body::Seen));
    assert!(!rep.needs_ack(carol));
    // Nothing more is owed, so no second `Seen`.
    sim.tick(ACK_DELAY_SECS);
    assert_eq!(sim.phone("Carol").groups[&g].last_seq(carol), 1);
}

#[test]
fn a_removed_member_learns_it_from_a_refusal() {
    // K5: Dan is voted out while away. When he syncs, the others refuse
    // him, with the signed messages that removed him; his own phone checks
    // them and now agrees he is out.
    let (mut sim, g) = four();
    sync_all(&mut sim, g, &FOUR);
    sim.phone("Dan").online = false;
    sim.vote("Alice", "Dan", g).unwrap();
    sim.sync("Bob", g);
    sim.vote("Bob", "Dan", g).unwrap();
    sync_all(&mut sim, g, &["Alice", "Bob", "Carol"]);
    sim.send("Alice", g, "after Dan left");
    sim.phone("Dan").online = true;
    assert_eq!(status(&mut sim, "Dan", g, "Dan"), Some(Status::Active));

    let report = sim.sync("Dan", g);
    assert!(report.out);
    assert_eq!(report.denied_by.len(), 3);
    assert_eq!(status(&mut sim, "Dan", g, "Dan"), Some(Status::Removed));
    // The proof is what removed him: nothing written after it.
    let alice = sim.id("Alice");
    assert!(sim
        .texts("Alice", g)
        .iter()
        .any(|t| t.ends_with("after Dan left")));
    let alices = sim.phone("Alice").groups[&g].last_seq(alice);
    assert!(sim.phone("Dan").groups[&g].last_seq(alice) < alices);
}

#[test]
fn the_loser_of_a_racing_add_learns_it() {
    let all = ["Alice", "Bob", "Dan", "Erin"];
    let mut sim = Sim::new(&all);
    sim.all_meet(&["Alice", "Bob", "Dan"]);
    sim.meet("Erin", "Alice");
    sim.meet("Erin", "Bob");
    let g = sim.create_group("Alice", "Pizza", &["Bob"]).unwrap();
    sim.phone("Bob").online = false;
    sim.add_member("Alice", "Dan", g).unwrap();
    sim.phone("Bob").online = true;
    sim.phone("Alice").online = false;
    sim.add_member("Bob", "Erin", g).unwrap();
    sim.phone("Alice").online = true;
    sync_all(&mut sim, g, &["Alice", "Bob"]);
    let loser = if status(&mut sim, "Alice", g, "Dan") == Some(Status::Active) {
        "Erin"
    } else {
        "Dan"
    };
    // The loser's phone still thinks it's in, until it syncs.
    assert_eq!(status(&mut sim, loser, g, loser), Some(Status::Active));
    let report = sim.sync(loser, g);
    assert!(report.out);
    assert_ne!(status(&mut sim, loser, g, loser), Some(Status::Active));
}
