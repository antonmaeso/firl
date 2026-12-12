//! Roadmap 1.7: kill the app, start it again, and everything is still there
//! (PLAN.md §8). Done when: the kill-and-restart scenario keeps all state.

use firl_ports::{MemoryStore, Store};
use firl_prototype::message::GroupId;
use firl_prototype::persist::LoadError;
use firl_prototype::sim::Sim;
use firl_store_sqlcipher::SqlCipherStore;

const ALL: [&str; 5] = ["Alice", "Bob", "Carol", "Dan", "Kid"];

/// A world with something of everything: contacts, two groups with
/// history, a parent and an approved child, a held unfriend, recovery certs.
fn world(sim: &mut Sim) -> (GroupId, GroupId) {
    sim.all_meet(&["Alice", "Bob", "Carol", "Dan"]);
    sim.make_guardian("Dan", "Kid");
    sim.meet("Kid", "Dan");
    sim.meet("Kid", "Alice");
    sim.approve("Dan", "Kid", "Alice");
    let climbing = sim
        .create_group("Alice", "Climbing", &["Bob", "Carol"])
        .unwrap();
    let family = sim
        .create_group("Dan", "Family", &["Kid", "Alice"])
        .unwrap();
    sim.send("Alice", climbing, "6pm?");
    sim.send("Bob", climbing, "yes");
    sim.send("Kid", family, "hi dad");
    for _ in 0..2 {
        for n in ALL {
            for g in [climbing, family] {
                if sim.phone(n).groups.contains_key(&g) {
                    sim.sync(n, g);
                }
            }
        }
    }
    sim.unfriend("Carol", "Dan"); // held: posted if they ever share a group
    (climbing, family)
}

/// Everything observable about `who`'s phone, as text.
fn state(sim: &mut Sim, who: &str) -> String {
    let mut groups: Vec<GroupId> = sim.phone(who).groups.keys().copied().collect();
    groups.sort();
    let mut out = String::new();
    for g in groups {
        let texts = sim.texts(who, g);
        let locked = sim.locked(who, g);
        let r = &sim.phone(who).groups[&g];
        let mut active = r.active_members();
        active.sort();
        out += &format!(
            "{g:?} {:?} vv={:?} active={active:?} order={:?} texts={texts:?} locked={locked:?}\n",
            r.name(),
            r.version_vector(),
            r.rules().outcomes_in_order(),
        );
    }
    let p = sim.phone(who);
    out += &format!(
        "contacts={:?}\nguardians={:?}\napprovals={:?}\nrecovery={:?}\ncontact_recovery={:?}\nheld={:?}\nmoves={:?}\ndevice={:?}\n",
        p.contacts, p.guardians, p.approvals, p.recovery_cert, p.contact_recovery, p.held, p.moves, p.device_keys
    );
    out
}

fn kill_and_restart_everyone(sim: &mut Sim) {
    for n in ALL {
        let before = state(sim, n);
        sim.restart(n).unwrap();
        assert_eq!(state(sim, n), before, "{n} after restart");
    }
}

fn keep_chatting(sim: &mut Sim, climbing: GroupId, family: GroupId) {
    sim.send("Alice", climbing, "after the restart");
    sim.send("Kid", family, "still here");
    for n in ALL {
        for g in [climbing, family] {
            if sim.phone(n).groups.contains_key(&g) {
                sim.sync(n, g);
            }
        }
    }
    for n in ["Bob", "Carol"] {
        assert!(
            sim.texts(n, climbing)
                .iter()
                .any(|t| t.ends_with("after the restart")),
            "{n}"
        );
    }
    assert!(sim
        .texts("Dan", family)
        .iter()
        .any(|t| t.ends_with("still here")));
}

#[test]
fn kill_and_restart_keeps_all_state() {
    let mut sim = Sim::new(&ALL);
    for n in ALL {
        sim.attach_store(n, Box::new(MemoryStore::new()));
    }
    let (climbing, family) = world(&mut sim);
    kill_and_restart_everyone(&mut sim);
    keep_chatting(&mut sim, climbing, family);
    // And again, after more has happened.
    kill_and_restart_everyone(&mut sim);
    keep_chatting(&mut sim, climbing, family);
}

#[test]
fn kill_and_restart_with_the_encrypted_database() {
    let dir = tempfile::tempdir().unwrap();
    let mut sim = Sim::new(&ALL);
    for (i, n) in ALL.iter().enumerate() {
        let key = [i as u8 + 1; 32];
        let store = SqlCipherStore::open(&dir.path().join(format!("{n}.db")), &key).unwrap();
        sim.attach_store(n, Box::new(store));
    }
    let (climbing, family) = world(&mut sim);
    kill_and_restart_everyone(&mut sim);
    keep_chatting(&mut sim, climbing, family);
    // Nothing readable in the database files.
    for n in ALL {
        let raw = std::fs::read(dir.path().join(format!("{n}.db"))).unwrap();
        assert!(!raw.windows(4).any(|w| w == b"6pm?"), "{n}");
    }
}

#[test]
fn a_restart_while_keys_are_in_the_post() {
    let mut sim = Sim::new(&ALL);
    for n in ALL {
        sim.attach_store(n, Box::new(MemoryStore::new()));
    }
    world(&mut sim);
    // Carol is offline when Alice starts a session in a new group: her key
    // waits in the post. Both phones restart before it's delivered.
    sim.phone("Carol").online = false;
    let trip = sim
        .create_group("Alice", "Trip", &["Bob", "Carol"])
        .unwrap();
    sim.send("Alice", trip, "while you were out");
    assert!(!sim.mail.is_empty());
    sim.restart("Carol").unwrap();
    sim.restart("Alice").unwrap();
    sim.phone("Carol").online = true;
    sim.sync("Carol", trip);
    assert!(sim
        .texts("Carol", trip)
        .iter()
        .any(|t| t.ends_with("while you were out")));
}

#[test]
fn without_a_store_a_restart_loses_everything() {
    let mut sim = Sim::new(&ALL);
    world(&mut sim);
    assert_eq!(sim.restart("Alice"), Err(LoadError::Empty));
    assert!(sim.phone("Alice").groups.is_empty());
    assert!(sim.phone("Alice").contacts.is_empty());
}

#[test]
fn someone_elses_saved_data_is_refused() {
    let mut sim = Sim::new(&ALL);
    let shared = MemoryStore::new();
    sim.attach_store("Bob", Box::new(shared.clone()));
    world(&mut sim);
    // Alice's phone is pointed at Bob's database.
    sim.phone("Alice").store = Some(Box::new(shared) as Box<dyn Store>);
    assert!(matches!(sim.restart("Alice"), Err(LoadError::Damaged(_))));
}

#[test]
fn a_save_replaces_the_previous_one() {
    // Something removed in memory must not come back from an older save.
    let mut sim = Sim::new(&ALL);
    let store = MemoryStore::new();
    sim.attach_store("Alice", Box::new(store.clone()));
    world(&mut sim);
    let before = sim.phone("Alice").contacts.len();
    sim.phone("Alice").contacts.pop();
    sim.attach_store("Alice", Box::new(store)); // saves now
    sim.restart("Alice").unwrap();
    assert_eq!(sim.phone("Alice").contacts.len(), before - 1);
}
