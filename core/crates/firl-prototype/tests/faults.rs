//! Roadmap 1.9: packet loss, delay, partitions and phones rebooting
//! mid-sync, with every fault drawn from the world's seed.

use firl_ports::MemoryStore;
use firl_prototype::message::GroupId;
use firl_prototype::sim::{Faults, Sim};

const ALL: [&str; 4] = ["Alice", "Bob", "Carol", "Dan"];

fn hikers(seed: u64) -> (Sim, GroupId) {
    let mut sim = Sim::seeded(seed, &ALL);
    sim.all_meet(&ALL);
    let g = sim
        .create_group("Alice", "Hikers", &["Bob", "Carol", "Dan"])
        .unwrap();
    (sim, g)
}

fn sync_all(sim: &mut Sim, g: GroupId, rounds: usize) {
    for _ in 0..rounds {
        for n in ALL {
            sim.sync(n, g);
        }
    }
}

fn everyone_reads(sim: &mut Sim, g: GroupId) -> Vec<String> {
    let texts = sim.texts("Alice", g);
    for n in ALL {
        assert_eq!(sim.texts(n, g), texts, "{n} disagrees");
    }
    texts
}

#[test]
fn lost_requests_and_replies_are_fetched_elsewhere_or_later() {
    let (mut sim, g) = hikers(1);
    sim.faults.loss_percent = 40;
    for (i, n) in ALL.iter().enumerate() {
        sim.send(n, g, &format!("hello {i}"));
    }
    let mut lost = 0;
    for _ in 0..6 {
        for n in ALL {
            lost += sim.sync(n, g).lost.len();
        }
    }
    assert!(lost > 0, "the network lost nothing");
    // Lost replies never make anyone accept anything wrong, and with a
    // few retries everyone catches up.
    sim.faults = Faults::default();
    sync_all(&mut sim, g, 1);
    assert_eq!(everyone_reads(&mut sim, g).len(), 4);
}

#[test]
fn a_partition_keeps_halves_apart_until_it_heals() {
    let (mut sim, g) = hikers(2);
    sim.partition(&[&["Alice", "Bob"], &["Carol", "Dan"]]);
    sim.send("Alice", g, "left side");
    sim.send("Carol", g, "right side");
    sync_all(&mut sim, g, 2);
    assert_eq!(sim.texts("Bob", g), vec!["Alice#2: left side"]);
    assert_eq!(sim.texts("Dan", g), vec!["Carol#1: right side"]);
    // Carol's key for Alice waits in the post while they're apart.
    assert!(!sim.mail.is_empty());

    sim.heal();
    sync_all(&mut sim, g, 1);
    assert_eq!(
        everyone_reads(&mut sim, g),
        vec!["Alice#2: left side", "Carol#1: right side"]
    );
}

#[test]
fn a_phone_rebooting_mid_sync_loses_only_what_it_had_not_saved() {
    let (mut sim, g) = hikers(3);
    for n in ALL {
        sim.attach_store(n, Box::new(MemoryStore::new()));
    }
    sim.phone("Dan").online = false;
    sim.send("Alice", g, "one");
    sim.send("Bob", g, "two");
    sim.send("Carol", g, "three");
    sim.phone("Dan").online = true;
    // Dan's app is killed after its first fetch of the sync.
    sim.phone("Dan").reboot_after_fetches = Some(1);
    let report = sim.sync("Dan", g);
    assert!(report.rebooted);
    assert!(
        sim.texts("Dan", g).len() < 3,
        "the sync stopped at the reboot"
    );

    // It starts again from its store and simply syncs again.
    let report = sim.sync("Dan", g);
    assert!(!report.rebooted);
    assert_eq!(sim.texts("Dan", g).len(), 3);
    assert_eq!(sim.texts("Dan", g), sim.texts("Carol", g));
}

#[test]
fn random_reboots_on_both_sides_still_converge() {
    let (mut sim, g) = hikers(4);
    for n in ALL {
        sim.attach_store(n, Box::new(MemoryStore::new()));
    }
    sim.faults = Faults {
        reboot_percent: 30,
        ..Faults::default()
    };
    for (i, n) in ALL.iter().enumerate() {
        sim.send(n, g, &format!("m{i}"));
    }
    let (mut mine, mut peers) = (0, 0);
    for _ in 0..4 {
        for n in ALL {
            let r = sim.sync(n, g);
            mine += usize::from(r.rebooted);
            peers += r.peers_rebooted.len();
        }
    }
    assert!(mine > 0 && peers > 0, "mine={mine} peers={peers}");
    sim.faults = Faults::default();
    sync_all(&mut sim, g, 1);
    assert_eq!(everyone_reads(&mut sim, g).len(), 4);
}

#[test]
fn a_phone_without_a_store_is_never_rebooted() {
    let (mut sim, g) = hikers(5);
    sim.faults.reboot_percent = 100;
    sim.send("Alice", g, "hi");
    let r = sim.sync("Bob", g);
    assert!(!r.rebooted && r.peers_rebooted.is_empty());
    assert_eq!(sim.texts("Bob", g), vec!["Alice#2: hi"]);
}

#[test]
fn jitter_changes_who_answers_first() {
    let (mut sim, g) = hikers(6);
    sim.faults.jitter_ms = 1_000;
    let mut firsts = std::collections::BTreeSet::new();
    for _ in 0..20 {
        firsts.insert(sim.sync("Dan", g).responders[0].clone());
    }
    assert!(firsts.len() > 1, "always {firsts:?}");
}

/// Which phones answered, what was fetched from whom, and every fault: the
/// schedule of a faulty run, which a seed must replay exactly.
fn schedule(seed: u64) -> Vec<String> {
    let (mut sim, g) = hikers(seed);
    for n in ALL {
        sim.attach_store(n, Box::new(MemoryStore::new()));
    }
    sim.faults = Faults {
        loss_percent: 20,
        jitter_ms: 200,
        reboot_percent: 10,
    };
    let mut out = Vec::new();
    for round in 0..3 {
        for (i, n) in ALL.iter().enumerate() {
            sim.send(n, g, &format!("r{round} m{i}"));
            let r = sim.sync(ALL[(i + 1) % 4], g);
            out.push(format!(
                "{:?} {:?} {:?} {} {:?}",
                r.responders, r.fetches, r.lost, r.rebooted, r.peers_rebooted
            ));
        }
    }
    out
}

#[test]
fn the_same_seed_replays_the_same_faults() {
    assert_eq!(schedule(11), schedule(11));
    assert_ne!(schedule(11), schedule(12));
}
