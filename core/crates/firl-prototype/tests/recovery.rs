//! Roadmap 1.5: lose a phone, recover from the 24 words, keep chatting in
//! every group (PLAN.md §3.5, ADR 0008, ADR 0023).

use firl_crypto::recovery::RecoveryError;
use firl_protocol::records::Sealed;
use firl_prototype::message::{Body, GroupId};
use firl_prototype::sim::{RecoverError, Sim};
use firl_prototype::Reject;
use firl_rules::Status;

const ALL: [&str; 4] = ["Alice", "Bob", "Carol", "Dan"];

/// Everyone has met; Alice is in "Climbing" (with Bob, Carol) and "Darts"
/// (with Dan), and both groups have some history.
fn world() -> (Sim, GroupId, GroupId) {
    let mut sim = Sim::new(&ALL);
    sim.all_meet(&ALL);
    let climbing = sim
        .create_group("Bob", "Climbing", &["Alice", "Carol"])
        .unwrap();
    let darts = sim.create_group("Dan", "Darts", &["Alice"]).unwrap();
    sim.send("Alice", climbing, "see you at the wall");
    sim.send("Alice", darts, "my round");
    sync(&mut sim, &[climbing, darts]);
    (sim, climbing, darts)
}

fn sync(sim: &mut Sim, groups: &[GroupId]) {
    for _ in 0..2 {
        for g in groups {
            for n in ALL {
                if sim.phone(n).groups.contains_key(g) {
                    sim.sync(n, *g);
                }
            }
        }
    }
}

#[test]
fn lose_a_phone_recover_and_keep_chatting_in_every_group() {
    let (mut sim, climbing, darts) = world();
    let old = sim.id("Alice");
    let words = sim.recovery_words("Alice");

    sim.lose_phone("Alice");
    sim.now += 3600;
    sim.recover_from_words("Alice", &words).unwrap();
    let new = sim.id("Alice");
    assert_ne!(old, new);

    // Her new phone is back in both groups...
    for g in [climbing, darts] {
        assert!(sim.phone("Alice").groups[&g].is_active(new));
    }
    // ...and she keeps chatting in each.
    sim.send("Alice", climbing, "new phone, who dis");
    sim.send("Alice", darts, "still my round");
    sync(&mut sim, &[climbing, darts]);
    for (g, viewer, text) in [
        (climbing, "Bob", "new phone, who dis"),
        (climbing, "Carol", "new phone, who dis"),
        (darts, "Dan", "still my round"),
    ] {
        let r = &sim.phone(viewer).groups[&g];
        assert_eq!(r.status(old), Some(Status::Moved), "{viewer}");
        assert_eq!(r.current_key(old), new, "{viewer}");
        assert!(
            sim.texts(viewer, g).iter().any(|t| t.ends_with(text)),
            "{viewer} sees {text}"
        );
    }
    // And the others' new messages reach her.
    sim.send("Bob", climbing, "welcome back");
    sync(&mut sim, &[climbing]);
    assert!(sim
        .texts("Alice", climbing)
        .iter()
        .any(|t| t.ends_with("welcome back")));
}

#[test]
fn contacts_come_back_and_still_count_for_new_groups() {
    let (mut sim, climbing, _) = world();
    let words = sim.recovery_words("Alice");
    sim.lose_phone("Alice");
    sim.recover_from_words("Alice", &words).unwrap();
    // The contacts handed their MetCerts back: one per person.
    assert_eq!(sim.phone("Alice").contacts.len(), 3);
    // Meetings with the old key count for the new one: Bob can add Dan,
    // who met Alice's old key, to the group with Alice's new key.
    sync(&mut sim, &[climbing]);
    sim.add_member("Bob", "Dan", climbing).unwrap();
    let dan = sim.id("Dan");
    assert!(sim.phone("Bob").groups[&climbing].is_active(dan));
}

#[test]
fn a_thief_with_the_old_phone_is_cut_off() {
    let (mut sim, climbing, _) = world();
    let words = sim.recovery_words("Alice");
    let stolen = sim.phone("Alice").groups[&climbing].clone();
    let thief = sim.lose_phone("Alice");
    sim.recover_from_words("Alice", &words).unwrap();
    sync(&mut sim, &[climbing]);
    // The thief writes as Alice's old key, not having seen the move.
    let msg = stolen
        .forge(
            &thief,
            sim.now,
            Body::Chat(Sealed {
                session: [0; 32],
                ciphertext: "send me money".as_bytes().to_vec(),
            }),
        )
        .unwrap();
    let r = sim
        .phone("Bob")
        .groups
        .get_mut(&climbing)
        .unwrap()
        .insert(msg);
    assert!(matches!(r, Err(Reject::Removed { .. })), "{r:?}");
    assert!(!sim
        .texts("Bob", climbing)
        .iter()
        .any(|t| t.contains("money")));
}

#[test]
fn wrong_words_recover_nothing() {
    let (mut sim, _, _) = world();
    let words = sim.recovery_words("Alice");
    sim.lose_phone("Alice");
    let typo = words.replacen(words.split(' ').next().unwrap(), "zzz", 1);
    assert_eq!(
        sim.recover_from_words("Alice", &typo),
        Err(RecoverError::Words(RecoveryError::UnknownWord(1)))
    );
    assert!(sim.phone("Alice").groups.is_empty());
}

#[test]
fn someone_elses_words_move_that_person_not_you() {
    // The words are as powerful as the phone: whoever has Bob's words can
    // move Bob's identity. (Keep them safe, PLAN.md §3.5.)
    let (mut sim, climbing, _) = world();
    let bob_words = sim.recovery_words("Bob");
    let bob = sim.id("Bob");
    sim.lose_phone("Carol");
    sim.recover_from_words("Carol", &bob_words).unwrap();
    let carols_new_phone = sim.id("Carol");
    sync(&mut sim, &[climbing]);
    let r = &sim.phone("Alice").groups[&climbing];
    assert_eq!(r.current_key(bob), carols_new_phone);
}

#[test]
fn recovering_with_nobody_reachable_waits() {
    let (mut sim, _, _) = world();
    let words = sim.recovery_words("Alice");
    sim.lose_phone("Alice");
    for n in ["Bob", "Carol", "Dan"] {
        sim.phone(n).online = false;
    }
    assert_eq!(
        sim.recover_from_words("Alice", &words),
        Err(RecoverError::NobodyKnowsThisKey)
    );
}

#[test]
fn a_contact_missed_at_recovery_gets_the_key_when_they_meet_again() {
    // K22: Carol is away when Alice recovers, so Alice's new phone has no
    // pairwise session with her and her first session's key can't reach
    // Carol. When they meet again, the key is sent without a rotation.
    let (mut sim, climbing, _) = world();
    let words = sim.recovery_words("Alice");
    sim.lose_phone("Alice");
    sim.phone("Carol").online = false;
    sim.recover_from_words("Alice", &words).unwrap();
    sim.send("Alice", climbing, "while you were away");
    sim.phone("Carol").online = true;
    sync(&mut sim, &[climbing]);
    let alice = sim.id("Alice");
    assert!(sim.phone("Carol").groups[&climbing].is_active(alice));
    assert!(sim
        .locked("Carol", climbing)
        .iter()
        .any(|m| m.starts_with("Alice#")));

    sim.meet("Alice", "Carol");
    sim.send("Alice", climbing, "now you can read me");
    sync(&mut sim, &[climbing]);
    let texts = sim.texts("Carol", climbing);
    assert!(
        texts.iter().any(|t| t.ends_with("now you can read me")),
        "{texts:?}"
    );
    // What was sent before the key arrived stays locked.
    assert!(!texts.iter().any(|t| t.ends_with("while you were away")));
}

#[test]
fn new_groups_after_recovery_need_no_new_meeting() {
    // K15: after recovering, Alice's MetCerts are all with her old key. A
    // group made afterwards never saw her move, so it gets it carried in
    // its Create / Add (ADR 0031).
    let (mut sim, _, _) = world();
    let words = sim.recovery_words("Alice");
    let old = sim.id("Alice");
    sim.lose_phone("Alice");
    sim.recover_from_words("Alice", &words).unwrap();
    let new = sim.id("Alice");

    // Bob founds a new group with Alice and Carol...
    let g = sim
        .create_group("Bob", "Bouldering", &["Alice", "Carol"])
        .unwrap();
    sim.send("Alice", g, "count me in");
    sim.sync("Carol", g);
    assert!(sim
        .texts("Carol", g)
        .iter()
        .any(|t| t.ends_with("count me in")));
    let r = &sim.phone("Carol").groups[&g];
    assert!(r.is_active(new));
    assert_eq!(r.status(old), Some(Status::Moved));

    // ...and Dan adds her to a group of his.
    let h = sim.create_group("Dan", "Chess", &["Bob"]).unwrap();
    sim.add_member("Dan", "Alice", h).unwrap();
    sim.sync("Bob", h);
    assert!(sim.phone("Bob").groups[&h].is_active(new));
}

#[test]
fn the_carried_move_survives_a_restart() {
    let (mut sim, _, _) = world();
    let words = sim.recovery_words("Alice");
    sim.lose_phone("Alice");
    sim.recover_from_words("Alice", &words).unwrap();
    sim.attach_store("Alice", Box::new(firl_ports::MemoryStore::new()));
    sim.restart("Alice").unwrap();
    assert_eq!(sim.phone("Alice").own_moves.len(), 1);
    sim.create_group("Alice", "Bouldering", &["Bob"]).unwrap();
}

#[test]
fn a_recovered_phone_gets_a_group_its_move_reached_later() {
    // Found by a random run (roadmap 1.10, seed 26): Bob and Carol are away
    // when Alice recovers, so only Dan takes her move, and Dan isn't in
    // "Climbing" yet. When Bob adds Dan, Dan posts the move there, and
    // Alice's new key is a member; her phone must be handed the group, or
    // it never learns it exists.
    let (mut sim, climbing, _) = world();
    let words = sim.recovery_words("Alice");
    sim.lose_phone("Alice");
    sim.phone("Bob").online = false;
    sim.phone("Carol").online = false;
    sim.recover_from_words("Alice", &words).unwrap();
    assert!(!sim.phone("Alice").groups.contains_key(&climbing));
    sim.phone("Bob").online = true;
    sim.phone("Carol").online = true;
    sim.add_member("Bob", "Dan", climbing).unwrap();
    sync(&mut sim, &[climbing]);
    let alice = sim.id("Alice");
    assert!(sim.phone("Bob").groups[&climbing].is_active(alice));
    assert!(sim.phone("Alice").groups.contains_key(&climbing));
    assert!(sim.phone("Alice").groups[&climbing].is_active(alice));
    let vv =
        |sim: &mut Sim, n: &str| format!("{:?}", sim.phone(n).groups[&climbing].version_vector());
    assert_eq!(vv(&mut sim, "Alice"), vv(&mut sim, "Bob"));
}

#[test]
fn an_unfriend_follows_the_unfriended_key_when_it_moves() {
    // Found by a random run (roadmap 1.10, seed 747): Carol unfriends Alice
    // while they share no group, so her phone holds the record. Alice then
    // recovers to a new key, and Dan adds Carol to "Darts", where Alice's
    // new key is a member. Carol's held unfriend names Alice's old key; it
    // must still apply, so Carol leaves "Darts" (ADR 0005).
    let (mut sim, _, darts) = world();
    sim.unfriend("Carol", "Alice");
    let words = sim.recovery_words("Alice");
    sim.lose_phone("Alice");
    sim.recover_from_words("Alice", &words).unwrap();
    sim.add_member("Dan", "Carol", darts).unwrap();
    for _ in 0..2 {
        for n in ["Alice", "Carol", "Dan"] {
            sim.sync(n, darts);
        }
    }
    let (alice, carol) = (sim.id("Alice"), sim.id("Carol"));
    let dan = &sim.phone("Dan").groups[&darts];
    assert!(dan.is_active(alice));
    assert_eq!(dan.status(carol), Some(Status::Left));
}

#[test]
fn a_lost_phone_revoked_with_the_words_gets_no_new_keys() {
    // Roadmap 1.10: the thief holding Alice's lost phone gets every key
    // still sent to its key (`Sim::lost`). Until the revocation reaches
    // the group, Bob still seals for that key; after it, never again.
    let (mut sim, climbing, _) = world();
    let words = sim.recovery_words("Alice");
    let old = sim.id("Alice");
    sim.lose_phone("Alice");
    sim.send("Bob", climbing, "before the revocation");
    sim.revoke_lost_key("Alice", &words).unwrap();
    sync(&mut sim, &[climbing]);
    assert_eq!(
        sim.phone("Bob").groups[&climbing].status(old),
        Some(Status::Revoked)
    );
    sim.send("Bob", climbing, "after the revocation");
    let bob = sim.id("Bob");
    let readable: Vec<bool> = sim
        .sealed_log
        .clone()
        .iter()
        .filter(|m| m.group == climbing && m.author == bob)
        .map(|m| {
            assert_eq!(m.readers.contains(&old), !m.barred.contains(&old));
            sim.lost[0]
                .crypto
                .open(m.group, m.author, &m.sealed)
                .is_ok()
        })
        .collect();
    assert_eq!(readable, vec![true, false]);
    // Alice (new phone, no recovery) is no longer in the group.
    assert!(!sim.phone("Alice").groups.contains_key(&climbing));
}
