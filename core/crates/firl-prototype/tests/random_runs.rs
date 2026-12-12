//! Roadmap 1.9: random runs with faults, each from one seed. A failure
//! prints its seed and every step; replay it with
//! `FIRL_SIM_SEED=<seed> cargo test -p firl-prototype --test random_runs replay`.
//! `FIRL_SIM_RUNS=<n>` runs more seeds (default 16).

use firl_prototype::runs::{run, world, RunConfig};
use firl_prototype::seed;

fn env(name: &str) -> Option<u64> {
    std::env::var(name).ok().and_then(|v| v.parse().ok())
}

#[test]
fn random_runs_keep_the_group_rules() {
    let runs = env("FIRL_SIM_RUNS").unwrap_or(16);
    let config = RunConfig::default();
    let mut failures = Vec::new();
    for seed in 0..runs {
        if let Err(f) = run(seed, &config) {
            failures.push(f.to_string());
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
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
