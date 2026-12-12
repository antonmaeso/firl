//! Each test is one rule of the design, played out with simulated phones.

use firl_protocol::records::Sealed;
use firl_prototype::message::Body;
use firl_prototype::metcert::{ExchangeError, QR_LIFETIME_SECS};
use firl_prototype::sim::Sim;
use firl_prototype::Reject;

// ───────────────────────── Meeting in person ─────────────────────────

#[test]
fn meeting_creates_a_cert_signed_by_both() {
    let mut sim = Sim::new(&["Alice", "Bob"]);
    let cert = sim.meet("Alice", "Bob");
    assert!(cert.verify());
    assert!(cert.connects(sim.id("Alice"), sim.id("Bob")));
    // Both phones stored it.
    assert_eq!(sim.phone("Alice").contacts.len(), 1);
    assert_eq!(sim.phone("Bob").contacts.len(), 1);
}

#[test]
fn old_qr_code_screenshot_is_refused() {
    let mut sim = Sim::new(&["Alice", "Bob"]);
    let err = sim
        .meet_with("Alice", "Bob", QR_LIFETIME_SECS + 5, -50)
        .unwrap_err();
    assert_eq!(err, ExchangeError::QrExpired);
}

#[test]
fn phones_too_far_apart_are_refused() {
    let mut sim = Sim::new(&["Alice", "Bob"]);
    let err = sim.meet_with("Alice", "Bob", 3, -95).unwrap_err();
    assert_eq!(err, ExchangeError::TooFarApart);
}

#[test]
fn a_cert_cannot_be_forged_or_edited() {
    let mut sim = Sim::new(&["Alice", "Bob", "Eve"]);
    let mut cert = sim.meet("Alice", "Bob");
    // Eve tries to swap herself in for Bob.
    let eve = sim.id("Eve");
    if cert.body.a == sim.id("Bob") {
        cert.body.a = eve
    } else {
        cert.body.b = eve
    }
    assert!(!cert.verify());
}

// ──────────────────── Groups: everyone has met everyone ────────────────────

#[test]
fn group_needs_every_pair_to_have_met() {
    let mut sim = Sim::new(&["Alice", "Bob", "Carol"]);
    sim.meet("Alice", "Bob");
    sim.meet("Alice", "Carol");
    // Bob and Carol never met.
    let err = sim
        .create_group("Alice", "Pizza", &["Bob", "Carol"])
        .unwrap_err();
    assert!(matches!(err, Reject::HaveNotMet(..)));

    sim.meet("Bob", "Carol");
    assert!(sim
        .create_group("Alice", "Pizza", &["Bob", "Carol"])
        .is_ok());
}

#[test]
fn cannot_add_someone_who_has_not_met_everyone() {
    let mut sim = Sim::new(&["Alice", "Bob", "Carol", "Eve"]);
    sim.all_meet(&["Alice", "Bob", "Carol"]);
    let g = sim
        .create_group("Alice", "Pizza", &["Bob", "Carol"])
        .unwrap();

    // Eve has met Alice and Carol, but not Bob.
    sim.meet("Eve", "Alice");
    sim.meet("Eve", "Carol");
    let err = sim.add_member("Alice", "Eve", g).unwrap_err();
    let (eve, bob) = (sim.id("Eve"), sim.id("Bob"));
    assert!(err == Reject::HaveNotMet(eve, bob) || err == Reject::HaveNotMet(bob, eve));

    // Once Eve meets Bob, she can be added.
    sim.meet("Eve", "Bob");
    sim.add_member("Carol", "Eve", g).unwrap();
    sim.send("Eve", g, "hi all!"); // Eve #2 (#1 is her `Seen` on joining)
    sim.sync("Bob", g);
    assert!(sim.texts("Bob", g).contains(&"Eve#2: hi all!".to_string()));
}

#[test]
fn every_phone_rejects_a_cheating_add() {
    // A modified app skips its own check and adds Eve anyway.
    // Honest phones check for themselves and refuse.
    let mut sim = Sim::new(&["Alice", "Bob", "Carol", "Eve"]);
    sim.all_meet(&["Alice", "Bob", "Carol"]);
    let g = sim
        .create_group("Alice", "Pizza", &["Bob", "Carol"])
        .unwrap();
    sim.meet("Eve", "Alice"); // Eve only met Alice

    let eve = sim.id("Eve");
    let certs = sim.phone("Eve").contacts.clone();
    let alice = sim.phone("Alice").identity.clone();
    let now = sim.now;
    let cheat = sim.phone("Alice").groups[&g]
        .forge(
            &alice,
            now,
            Body::Add {
                member: eve,
                certs,
                guardians: vec![],
                approvals: vec![],
                recovery: vec![],
            },
        )
        .expect("software keys always sign");

    let bob = sim.phone("Bob").groups.get_mut(&g).unwrap();
    let err = bob.insert(cheat).unwrap_err();
    assert!(matches!(err, Reject::HaveNotMet(m, _) if m == eve));
    assert!(!bob.is_active(eve));
}

// ─────────────────────────── Syncing ───────────────────────────

/// The "train" case: Carol must find Bob's message even though Alice's
/// newest message is later than it.
#[test]
fn version_vector_finds_every_gap() {
    let mut sim = Sim::new(&["Alice", "Bob", "Carol"]);
    sim.all_meet(&["Alice", "Bob", "Carol"]);
    let g = sim
        .create_group("Alice", "Pizza", &["Bob", "Carol"])
        .unwrap();

    sim.phone("Carol").online = false;
    sim.send("Alice", g, "pizza?");
    sim.send("Bob", g, "yes!"); // Bob is on a train: no sync with Alice
    sim.send("Alice", g, "ordering now");

    sim.phone("Carol").online = true;
    sim.sync("Carol", g);
    assert_eq!(
        sim.texts("Carol", g),
        vec!["Alice#2: pizza?", "Alice#3: ordering now", "Bob#1: yes!"]
    );
}

#[test]
fn same_data_on_two_phones_ask_the_first_to_respond() {
    let mut sim = Sim::new(&["Alice", "Bob", "Carol"]);
    sim.all_meet(&["Alice", "Bob", "Carol"]);
    let g = sim
        .create_group("Alice", "Pizza", &["Bob", "Carol"])
        .unwrap();
    sim.phone("Carol").online = false;
    sim.send("Alice", g, "one");
    sim.send("Alice", g, "two");
    sim.sync("Bob", g); // now Bob has Alice's messages (and posts his `Seen` #1)
    sim.phone("Carol").online = true;

    // Bob answers fastest.
    sim.phone("Bob").latency_ms = 40;
    sim.phone("Alice").latency_ms = 180;
    let report = sim.sync("Carol", g);
    assert_eq!(report.responders, vec!["Bob", "Alice"]);
    // (Order between authors follows their random keys, so compare sorted.)
    let mut fetches = report.fetches.clone();
    fetches.sort();
    assert_eq!(
        fetches,
        vec![
            ("Bob".into(), "Alice".into(), 2, 3),
            ("Bob".into(), "Bob".into(), 1, 1)
        ]
    );

    // Same again, but Alice answers fastest this time.
    let mut sim2 = Sim::new(&["Alice", "Bob", "Carol"]);
    sim2.all_meet(&["Alice", "Bob", "Carol"]);
    let g2 = sim2
        .create_group("Alice", "Pizza", &["Bob", "Carol"])
        .unwrap();
    sim2.phone("Carol").online = false;
    sim2.send("Alice", g2, "one");
    sim2.sync("Bob", g2);
    sim2.phone("Carol").online = true;
    sim2.phone("Alice").latency_ms = 30;
    sim2.phone("Bob").latency_ms = 300;
    let report = sim2.sync("Carol", g2);
    let mut fetches = report.fetches.clone();
    fetches.sort();
    assert_eq!(
        fetches,
        vec![
            ("Alice".into(), "Alice".into(), 2, 2),
            ("Bob".into(), "Bob".into(), 1, 1) // only Bob has his `Seen`
        ]
    );
}

#[test]
fn each_gap_goes_to_the_fastest_phone_that_has_it() {
    let mut sim = Sim::new(&["Alice", "Bob", "Carol"]);
    sim.all_meet(&["Alice", "Bob", "Carol"]);
    let g = sim
        .create_group("Alice", "Pizza", &["Bob", "Carol"])
        .unwrap();
    sim.phone("Carol").online = false;
    sim.send("Alice", g, "a"); // Alice #2
    sim.sync("Bob", g); // Bob gets Alice #2 only
    sim.send("Alice", g, "b"); // Alice #3, Bob doesn't have it
    sim.phone("Carol").online = true;
    sim.phone("Bob").latency_ms = 40;
    sim.phone("Alice").latency_ms = 180;

    let report = sim.sync("Carol", g);
    // (Order between authors follows their random keys, so compare sorted.)
    let mut fetches = report.fetches.clone();
    fetches.sort();
    assert_eq!(
        fetches,
        vec![
            ("Alice".into(), "Alice".into(), 3, 3),
            ("Bob".into(), "Alice".into(), 2, 2),
            ("Bob".into(), "Bob".into(), 1, 1), // Bob's `Seen`
        ]
    );
    assert_eq!(sim.texts("Carol", g).len(), 2);
}

#[test]
fn if_the_fastest_phone_drops_out_the_next_one_takes_over() {
    let mut sim = Sim::new(&["Alice", "Bob", "Carol"]);
    sim.all_meet(&["Alice", "Bob", "Carol"]);
    let g = sim
        .create_group("Alice", "Pizza", &["Bob", "Carol"])
        .unwrap();
    sim.phone("Carol").online = false;
    sim.send("Alice", g, "hello");
    sim.sync("Bob", g);
    sim.phone("Carol").online = true;
    sim.phone("Bob").latency_ms = 40;
    sim.phone("Alice").latency_ms = 180;
    sim.phone("Bob").fetches_before_dropping = Some(0); // walks away immediately

    let report = sim.sync("Carol", g);
    assert_eq!(report.dropped, vec!["Bob"]);
    assert_eq!(report.fetches.last().unwrap().0, "Alice");
    assert_eq!(sim.texts("Carol", g), vec!["Alice#2: hello"]);
}

#[test]
fn messages_hop_between_phones_over_bluetooth_without_internet() {
    let mut sim = Sim::new(&["Alice", "Bob", "Carol"]);
    sim.all_meet(&["Alice", "Bob", "Carol"]);
    let g = sim
        .create_group("Alice", "Pizza", &["Bob", "Carol"])
        .unwrap();
    sim.send("Alice", g, "meet at 6?");

    // On the bus: only Alice and Bob are in range.
    sim.only_links(&[("Alice", "Bob")]);
    sim.sync("Bob", g);
    // At school: only Bob and Carol are in range. Alice is nowhere near.
    sim.only_links(&[("Bob", "Carol")]);
    let report = sim.sync("Carol", g);

    assert_eq!(report.responders, vec!["Bob"]);
    assert_eq!(sim.texts("Carol", g), vec!["Alice#2: meet at 6?"]);
}

#[test]
fn tampered_messages_are_rejected_and_fetched_elsewhere() {
    let mut sim = Sim::new(&["Alice", "Bob", "Carol"]);
    sim.all_meet(&["Alice", "Bob", "Carol"]);
    let g = sim
        .create_group("Alice", "Pizza", &["Bob", "Carol"])
        .unwrap();
    sim.phone("Carol").online = false;
    sim.send("Alice", g, "I owe you £5");
    sim.sync("Bob", g);
    sim.phone("Carol").online = true;
    sim.phone("Bob").tamper = true; // Bob's phone edits what it passes on
    sim.phone("Bob").latency_ms = 10;

    let report = sim.sync("Carol", g);
    assert_eq!(report.rejected.len(), 1);
    assert_eq!(report.rejected[0].3, Reject::BadSignature);
    // The real message was then fetched from Alice.
    assert_eq!(sim.texts("Carol", g), vec!["Alice#2: I owe you £5"]);
}

#[test]
fn removed_member_is_cut_off() {
    let mut sim = Sim::new(&["Alice", "Bob", "Carol"]);
    sim.all_meet(&["Alice", "Bob", "Carol"]);
    let g = sim
        .create_group("Alice", "Pizza", &["Bob", "Carol"])
        .unwrap();
    sim.send("Carol", g, "bye");
    sim.sync("Alice", g);
    let carol = sim.id("Carol");
    // Removal needs more than half of the others: Alice and Bob (ADR 0010).
    sim.vote("Alice", "Carol", g).unwrap();
    sim.sync("Bob", g);
    assert!(
        sim.phone("Bob").groups[&g].is_active(carol),
        "one vote isn't enough"
    );
    sim.vote("Bob", "Carol", g).unwrap();
    assert!(!sim.phone("Bob").groups[&g].is_active(carol));
    sim.sync("Alice", g);

    // Carol can no longer sync.
    sim.send("Alice", g, "secret plans");
    let report = sim.sync("Carol", g);
    assert_eq!(report.denied_by, vec!["Alice", "Bob"]);
    assert!(!sim.texts("Carol", g).iter().any(|t| t.contains("secret")));

    // A message Carol writes after removal (her phone doesn't know yet, so
    // it doesn't depend on the votes) is refused by the others.
    let carol_id = sim.phone("Carol").identity.clone();
    let late = sim.phone("Carol").groups[&g]
        .forge(
            &carol_id,
            0,
            Body::Chat(Sealed {
                session: [0; 32],
                ciphertext: "still here".as_bytes().to_vec(),
            }),
        )
        .expect("software keys always sign");
    let err = sim
        .phone("Bob")
        .groups
        .get_mut(&g)
        .unwrap()
        .insert(late)
        .unwrap_err();
    assert_eq!(
        err,
        Reject::Removed {
            author: carol,
            seq: 2
        }
    );
    // Her message from before removal is kept.
    assert!(sim.texts("Bob", g).contains(&"Carol#1: bye".to_string()));
}

#[test]
fn messages_from_a_new_member_wait_until_their_add_arrives() {
    let mut sim = Sim::new(&["Alice", "Bob", "Carol", "Dan"]);
    sim.all_meet(&["Alice", "Bob", "Carol", "Dan"]);
    let g = sim
        .create_group("Alice", "Pizza", &["Bob", "Carol"])
        .unwrap();
    sim.add_member("Alice", "Dan", g).unwrap();
    sim.send("Dan", g, "hey I'm new"); // Dan #2 (#1 is his `Seen`)

    // Bob gets Dan's messages before hearing that Dan was added.
    let dan = sim.id("Dan");
    let dans_msgs = sim.phone("Dan").groups[&g].range(dan, 1, 2);
    let bob = sim.phone("Bob").groups.get_mut(&g).unwrap();
    for m in dans_msgs {
        bob.insert(m).unwrap();
    }
    assert_eq!(bob.pending_count(), 2);
    assert!(bob.chats().is_empty());

    // After syncing (which brings Alice's "Add Dan"), it shows up.
    sim.sync("Bob", g);
    assert!(sim
        .texts("Bob", g)
        .contains(&"Dan#2: hey I'm new".to_string()));
    assert_eq!(sim.phone("Bob").groups[&g].pending_count(), 0);
}

#[test]
fn same_number_different_content_is_caught() {
    let mut sim = Sim::new(&["Alice", "Bob"]);
    sim.meet("Alice", "Bob");
    let g = sim.create_group("Alice", "Pizza", &["Bob"]).unwrap();
    sim.send("Alice", g, "meet at 6");
    sim.sync("Bob", g);
    // Alice's phone signs a different message #2 (a buggy or dishonest client).
    let alice = sim.phone("Alice").identity.clone();
    let other = alice
        .envelope(
            g,
            2,
            Default::default(),
            0,
            Body::Chat(Sealed {
                session: [0; 32],
                ciphertext: "meet at 9".as_bytes().to_vec(),
            }),
        )
        .expect("software keys always sign");
    let err = sim
        .phone("Bob")
        .groups
        .get_mut(&g)
        .unwrap()
        .insert(other)
        .unwrap_err();
    assert!(matches!(err, Reject::Equivocation { seq: 2, .. }));
}
