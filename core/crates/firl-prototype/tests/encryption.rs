//! Roadmap 1.6: end-to-end encryption in groups (PLAN.md §5, ADR 0004,
//! ADR 0024). Done when: a removed member can't decrypt new messages, and
//! relaying phones can't read anything.

use firl_engine::sessions::{OpenError, Sessions};
use firl_protocol::records::Sealed;
use firl_protocol::to_frame;
use firl_prototype::message::GroupId;
use firl_prototype::sim::Sim;
use firl_prototype::{Envelope, PublicId};

const ALL: [&str; 4] = ["Alice", "Bob", "Carol", "Dan"];

/// Everyone has met; "Climbing" has Alice, Bob and Carol.
fn world() -> (Sim, GroupId) {
    let mut sim = Sim::new(&ALL);
    sim.all_meet(&ALL);
    let g = sim
        .create_group("Alice", "Climbing", &["Bob", "Carol"])
        .unwrap();
    (sim, g)
}

fn sync_all(sim: &mut Sim, g: GroupId) {
    for _ in 0..2 {
        for n in ALL {
            if sim.phone(n).groups.contains_key(&g) {
                sim.sync(n, g);
            }
        }
    }
}

/// `viewer`'s copy of `author`'s latest chat message.
fn latest(sim: &mut Sim, viewer: &str, g: GroupId, author: &str) -> Sealed {
    let a = sim.id(author);
    sim.phone(viewer).groups[&g]
        .chats()
        .into_iter()
        .filter(|(x, _, _)| *x == a)
        .max_by_key(|(_, s, _)| *s)
        .map(|(_, _, sealed)| sealed.clone())
        .expect("a message")
}

/// Every message of the group as the frames that cross the network.
fn frames(sim: &mut Sim, viewer: &str, g: GroupId) -> Vec<Vec<u8>> {
    let r = &sim.phone(viewer).groups[&g];
    let all: Vec<Envelope> = r
        .version_vector()
        .0
        .iter()
        .flat_map(|(a, n)| r.range(*a, 1, *n))
        .collect();
    all.iter().map(to_frame).collect()
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

#[test]
fn members_read_each_other() {
    let (mut sim, g) = world();
    sim.send("Alice", g, "climbing at 6?");
    sim.send("Bob", g, "yes");
    sync_all(&mut sim, g);
    for n in ["Alice", "Bob", "Carol"] {
        let t = sim.texts(n, g);
        assert!(
            t.iter().any(|t| t.ends_with("climbing at 6?")),
            "{n}: {t:?}"
        );
        assert!(t.iter().any(|t| t.ends_with("yes")), "{n}: {t:?}");
        assert!(sim.locked(n, g).is_empty(), "{n}");
    }
}

#[test]
fn relaying_phones_see_only_ciphertext() {
    let (mut sim, g) = world();
    sim.send("Alice", g, "the key is under the mat");
    sync_all(&mut sim, g);
    // Nothing that crosses the network contains the text...
    for f in frames(&mut sim, "Bob", g) {
        assert!(!contains(&f, b"under the mat"));
    }
    // ...and a phone that isn't a member (here Dan, who met everyone)
    // can't open it even holding the message.
    let sealed = latest(&mut sim, "Bob", g, "Alice");
    let alice = sim.id("Alice");
    assert_eq!(
        sim.phone("Dan").crypto.open(g, alice, &sealed),
        Err(OpenError::NoKey)
    );
}

#[test]
fn a_removed_member_cant_decrypt_new_messages() {
    let (mut sim, g) = world();
    sim.send("Alice", g, "before");
    sync_all(&mut sim, g);
    assert!(sim.texts("Carol", g).iter().any(|t| t.ends_with("before")));
    // Alice and Bob vote Carol out.
    sim.vote("Alice", "Carol", g).unwrap();
    sim.vote("Bob", "Carol", g).unwrap();
    sync_all(&mut sim, g);
    let carol = sim.id("Carol");
    assert!(!sim.phone("Alice").groups[&g].is_active(carol));
    sim.send("Alice", g, "after");
    sim.send("Bob", g, "after too");
    sync_all(&mut sim, g);
    assert!(sim.texts("Bob", g).iter().any(|t| t.ends_with("after")));
    // Even if someone passes Carol the messages, she has no key for them.
    for author in ["Alice", "Bob"] {
        let sealed = latest(&mut sim, "Bob", g, author);
        let a = sim.id(author);
        assert_eq!(
            sim.phone("Carol").crypto.open(g, a, &sealed),
            Err(OpenError::NoKey),
            "{author}"
        );
    }
}

#[test]
fn someone_who_left_cant_decrypt_new_messages() {
    let (mut sim, g) = world();
    sim.send("Alice", g, "hi");
    sync_all(&mut sim, g);
    sim.leave("Carol", g).unwrap();
    sync_all(&mut sim, g);
    sim.send("Alice", g, "she's gone");
    sync_all(&mut sim, g);
    let sealed = latest(&mut sim, "Bob", g, "Alice");
    let alice = sim.id("Alice");
    assert_eq!(
        sim.phone("Carol").crypto.open(g, alice, &sealed),
        Err(OpenError::NoKey)
    );
}

#[test]
fn a_newcomer_reads_from_when_they_joined() {
    let (mut sim, g) = world();
    sim.send("Alice", g, "before Dan");
    sync_all(&mut sim, g);
    sim.add_member("Bob", "Dan", g).unwrap();
    sync_all(&mut sim, g);
    sim.send("Alice", g, "welcome Dan");
    sync_all(&mut sim, g);
    let texts = sim.texts("Dan", g);
    assert!(
        texts.iter().any(|t| t.ends_with("welcome Dan")),
        "{texts:?}"
    );
    assert!(!texts.iter().any(|t| t.ends_with("before Dan")));
    assert_eq!(
        sim.locked("Dan", g).len(),
        1,
        "the earlier message stays locked"
    );
}

#[test]
fn keys_wait_for_offline_members() {
    let (mut sim, g) = world();
    sim.phone("Carol").online = false;
    sim.send("Alice", g, "are you there?");
    sync_all(&mut sim, g);
    assert!(!sim.mail.is_empty(), "Carol's key waits");
    sim.phone("Carol").online = true;
    sim.sync("Carol", g);
    assert!(sim
        .texts("Carol", g)
        .iter()
        .any(|t| t.ends_with("are you there?")));
}

#[test]
fn a_recovered_phone_starts_fresh() {
    // PLAN.md §3.5: old history is not re-shared after recovery (K13).
    let (mut sim, g) = world();
    sim.send("Bob", g, "old news");
    sync_all(&mut sim, g);
    let words = sim.recovery_words("Alice");
    sim.lose_phone("Alice");
    sim.recover_from_words("Alice", &words).unwrap();
    sync_all(&mut sim, g);
    // The new phone has the log (to know who's in the group) but can't read it.
    assert!(!sim
        .texts("Alice", g)
        .iter()
        .any(|t| t.ends_with("old news")));
    assert!(sim.locked("Alice", g).iter().any(|t| t.starts_with("Bob#")));
    // New messages are readable both ways.
    sim.send("Bob", g, "new news");
    sim.send("Alice", g, "back");
    sync_all(&mut sim, g);
    assert!(sim
        .texts("Alice", g)
        .iter()
        .any(|t| t.ends_with("new news")));
    assert!(sim.texts("Carol", g).iter().any(|t| t.ends_with("back")));
}

#[test]
fn a_thief_with_the_old_phone_cant_read_after_recovery() {
    let (mut sim, g) = world();
    sim.send("Bob", g, "before");
    sync_all(&mut sim, g);
    // The thief keeps the old phone's encryption state.
    let alice = sim.id("Alice");
    let mut stolen = std::mem::replace(&mut sim.phone("Alice").crypto, Sessions::new(alice));
    let bob: PublicId = sim.id("Bob");
    let before = latest(&mut sim, "Bob", g, "Bob");
    assert!(
        stolen.open(g, bob, &before).is_ok(),
        "the old phone could read"
    );
    let words = sim.recovery_words("Alice");
    sim.lose_phone("Alice");
    sim.recover_from_words("Alice", &words).unwrap();
    sync_all(&mut sim, g);
    sim.send("Bob", g, "after");
    sync_all(&mut sim, g);
    let after = latest(&mut sim, "Bob", g, "Bob");
    assert_eq!(stolen.open(g, bob, &after), Err(OpenError::NoKey));
}

#[test]
fn a_tampered_ciphertext_is_refused() {
    let (mut sim, g) = world();
    sim.send("Alice", g, "hello");
    sim.phone("Alice").tamper = true;
    let report = sim.sync("Bob", g);
    assert!(!report.rejected.is_empty());
    assert!(!sim.texts("Bob", g).iter().any(|t| t.ends_with("hello")));
}

#[test]
fn a_member_who_missed_a_removal_catches_up_before_sending() {
    // K21: Carol was away when Alice and Bob voted Dan out. Her phone syncs
    // before sending, so her new session key doesn't go to Dan.
    let (mut sim, g) = world();
    sim.add_member("Alice", "Dan", g).unwrap();
    sync_all(&mut sim, g);
    sim.phone("Carol").online = false;
    sim.vote("Alice", "Dan", g).unwrap();
    sim.sync("Bob", g);
    sim.vote("Bob", "Dan", g).unwrap();
    sim.sync("Alice", g);
    let dan = sim.id("Dan");
    assert!(!sim.phone("Alice").groups[&g].is_active(dan));
    sim.phone("Carol").online = true;
    assert!(
        sim.phone("Carol").groups[&g].is_active(dan),
        "not heard yet"
    );

    sim.send("Carol", g, "just us now");
    assert!(!sim.phone("Carol").groups[&g].is_active(dan));
    let sealed = latest(&mut sim, "Carol", g, "Carol");
    let carol = sim.id("Carol");
    sim.deliver_mail();
    assert_eq!(
        sim.phone("Dan").crypto.open(g, carol, &sealed),
        Err(OpenError::NoKey)
    );
    sync_all(&mut sim, g);
    assert!(sim
        .texts("Bob", g)
        .iter()
        .any(|t| t.ends_with("just us now")));
}

#[test]
fn sync_replies_hide_membership_from_passing_phones() {
    // K23: the log's membership messages (the group's name, who is in it,
    // votes) are readable in the frames themselves, so sync replies are
    // sealed to the member who asked (ADR 0030).
    let (mut sim, g) = world();
    sim.send("Alice", g, "hello");
    sim.vote("Alice", "Carol", g).unwrap();
    sim.wire.clear();
    sync_all(&mut sim, g);
    let all = frames(&mut sim, "Alice", g);
    assert!(
        all.iter().any(|f| contains(f, b"Climbing")),
        "the frames hold the name in the clear"
    );
    assert!(!sim.wire.is_empty(), "replies crossed the network");
    let carol = sim.id("Carol");
    for d in &sim.wire {
        assert!(!contains(&d.ciphertext, b"Climbing"));
        if d.to != carol && d.from != carol {
            // A vote naming Carol, seen only as ciphertext.
            assert!(!contains(&d.ciphertext, carol.as_bytes()));
        }
        // Dan, a contact of everyone but not a member, can't open it.
        let dan = sim.id("Dan");
        assert_ne!(d.to, dan);
    }
}
