//! Roadmaps 1.9 and 1.10: random runs with faults, each from one seed, as
//! property tests. A failure prints its seed and every step; replay it with
//! `FIRL_SIM_SEED=<seed> cargo test -p firl-prototype --test random_runs replay`.
//! `FIRL_SIM_RUNS=<n>` runs more seeds (default 16), starting at
//! `FIRL_SIM_FIRST` (default 0), spread over every CPU;
//! `scripts/property-runs.sh` runs 10,000 in the seeded build.

use firl_prototype::runs::{all_pairs_met, keys_reach_only_readers, run, world, RunConfig};
use firl_prototype::seed;
use std::collections::BTreeSet;

fn env(name: &str) -> Option<u64> {
    std::env::var(name).ok().and_then(|v| v.parse().ok())
}

/// Failures printed in full; the rest are listed by seed.
const SHOWN: usize = 3;

#[test]
fn random_runs_keep_the_group_rules() {
    let runs = env("FIRL_SIM_RUNS").unwrap_or(16);
    let first = env("FIRL_SIM_FIRST").unwrap_or(0);
    let threads = std::thread::available_parallelism()
        .map(|n| n.get() as u64)
        .unwrap_or(1)
        .min(runs.max(1));
    // Each thread takes every `threads`-th seed. Seeding is per thread
    // (ADR 0032), so runs side by side don't disturb each other.
    let workers: Vec<_> = (0..threads)
        .map(|t| {
            std::thread::spawn(move || {
                let config = RunConfig::default();
                let (mut failed, mut excused) = (Vec::new(), Vec::new());
                let mut most = (0, 0);
                for seed in (first + t..first + runs).step_by(threads as usize) {
                    match run(seed, &config) {
                        Ok(s) => {
                            most = most.max((s.replay_rounds, seed));
                            excused.extend(s.excused.into_iter().map(|e| (seed, e)));
                        }
                        Err(f) => failed.push(f),
                    }
                }
                (failed, excused, most)
            })
        })
        .collect();
    let (mut failures, mut excused) = (Vec::new(), Vec::new());
    let mut most = (0, 0);
    for w in workers {
        let (f, e, m) = w.join().expect("worker threads catch panics");
        failures.extend(f);
        excused.extend(e);
        most = most.max(m);
    }
    // Known issues the runs ran into, by K-number (see `--nocapture`).
    excused.sort();
    let mut by_issue: std::collections::BTreeMap<String, Vec<u64>> = Default::default();
    for (seed, e) in &excused {
        let k = e.split(':').next().unwrap_or("?").to_string();
        by_issue.entry(k).or_default().push(*seed);
    }
    println!("{runs} random runs from seed {first}");
    // K7 (ADR 0053): the cut-off replay's bound is part of the rules. Runs
    // that reach it (racing removals whose cut-offs undo each other) are
    // listed as known issue K7 below; this shows the most rounds any run
    // needed (bound + 1: stopped at the bound).
    println!(
        "  most replay rounds: {} (seed {}), bound {}",
        most.0,
        most.1,
        firl_rules::REPLAY_ROUNDS
    );
    for (k, seeds) in &by_issue {
        let shown: Vec<_> = seeds.iter().take(10).collect();
        println!(
            "  known issue {k}: {} runs, e.g. seeds {shown:?}",
            seeds.len()
        );
    }
    failures.sort_by_key(|f| f.seed);
    let seeds: Vec<u64> = failures.iter().map(|f| f.seed).collect();
    assert!(
        failures.is_empty(),
        "{} of {runs} random runs failed, seeds {seeds:?}\n{}",
        failures.len(),
        failures
            .iter()
            .take(SHOWN)
            .map(|f| f.to_string())
            .collect::<Vec<_>>()
            .join("\n")
    );
}

#[test]
fn replay() {
    // Only does something when asked to replay a seed.
    let Some(seed) = env("FIRL_SIM_SEED") else {
        return;
    };
    match run(seed, &RunConfig::default()) {
        Ok(summary) => {
            for (i, step) in summary.trace.iter().enumerate() {
                println!("{i:>3}. {step}");
            }
        }
        Err(f) => panic!("{f}"),
    }
}

#[test]
fn a_run_does_something() {
    let s = run(3, &RunConfig::default()).expect("seed 3 passes");
    assert_eq!(s.seed, 3);
    assert!(s.trace.len() > RunConfig::default().steps);
    assert!(s.trace.iter().any(|t| t.contains("sends")));
    assert!(s.rounds >= 1);
}

#[test]
fn the_all_pairs_check_catches_members_who_never_met() {
    // The check isn't vacuous: on a settled world with two or more members,
    // forgetting one meeting between two of them makes it fail.
    let mut trace = Vec::new();
    let (w, pair) = (0..64)
        .find_map(|seed| {
            let w = world(seed, &RunConfig::default(), &mut trace).expect("run plays");
            let r = w.sim.phones.iter().find_map(|p| p.groups.get(&w.group))?;
            let people: BTreeSet<usize> = r.active_members().iter().map(|k| w.owner[k]).collect();
            let people: Vec<usize> = people.into_iter().collect();
            (people.len() >= 2)
                .then(|| (people[0], people[1]))
                .map(|p| (w, p))
        })
        .expect("some seed ends with two members");
    let names: Vec<&str> = w.names.iter().map(String::as_str).collect();
    all_pairs_met(&w.sim, w.group, &names, &w.owner, &w.met).expect("the real meetings pass");
    let mut forgot = w.met.clone();
    forgot.remove(&pair);
    let err = all_pairs_met(&w.sim, w.group, &names, &w.owner, &forgot).unwrap_err();
    assert!(err.contains("never met"), "{err}");
}

#[test]
fn the_key_check_catches_a_phone_reading_what_wasnt_sealed_for_it() {
    // The check isn't vacuous: pretend a message wasn't sealed for one of
    // the phones that can read it, and it fails.
    let mut trace = Vec::new();
    let (mut w, at, reader) = (0..64)
        .find_map(|seed| {
            let mut w = world(seed, &RunConfig::default(), &mut trace).expect("run plays");
            let log = w.sim.sealed_log.clone();
            for (at, m) in log.iter().enumerate() {
                for p in w.sim.phones.iter_mut() {
                    let id = p.identity.id();
                    if m.readers.contains(&id)
                        && p.crypto.open(m.group, m.author, &m.sealed).is_ok()
                    {
                        return Some((w, at, id));
                    }
                }
            }
            None
        })
        .expect("some seed has a message its reader can read");
    keys_reach_only_readers(&mut w.sim).expect("the real readers pass");
    w.sim.sealed_log[at].readers.remove(&reader);
    let err = keys_reach_only_readers(&mut w.sim).unwrap_err();
    assert!(err.contains("wasn't sealed for it"), "{err}");
}

/// Everything a run produced, down to the bytes: the steps, every sealed
/// reply that crossed the network, and each phone's log and outcomes.
fn everything(
    seed: u64,
) -> (
    Vec<String>,
    Vec<firl_protocol::records::Direct>,
    Vec<String>,
) {
    let mut trace = Vec::new();
    let w = world(seed, &RunConfig::default(), &mut trace).expect("run plays");
    let views = w
        .sim
        .phones
        .iter()
        .map(|p| match p.groups.get(&w.group) {
            Some(r) => format!(
                "{:?} {:?} {:?}",
                r.version_vector(),
                r.rules().outcomes_in_order(),
                r.chats()
            ),
            None => "-".into(),
        })
        .collect();
    (trace, w.sim.wire, views)
}

#[test]
fn a_seed_replays_byte_for_byte_in_a_seeded_build() {
    // Only a seeded build (`scripts/sim-seeded.sh`) seeds vodozemac too
    // (K19); elsewhere ciphertexts differ between runs.
    if !seed::SEEDED_BUILD {
        return;
    }
    for s in 0..6 {
        let (a, b) = (everything(s), everything(s));
        assert_eq!(a.0, b.0, "seed {s}: steps differ");
        assert_eq!(a.1, b.1, "seed {s}: wire bytes differ");
        assert_eq!(a.2, b.2, "seed {s}: final state differs");
    }
    assert_ne!(everything(0).1, everything(1).1);
}

/// K157: seed 2920 (one of 10,000) ends with P2 counting P0, P2 and P3 as
/// members while P3 and P4 count P3 and P4. Its run has no recovery, only a
/// leave and two unfriends in one group. Fails until the racing departures
/// settle the same way on every phone. Seeded builds only, where the run
/// replays byte for byte (ADR 0032).
#[cfg(getrandom_backend = "custom")]
#[test]
fn seed_2920_keeps_the_group_rules() {
    let config = RunConfig::default();
    if let Err(f) = run(2920, &config) {
        panic!("{}", f.what);
    }
}
