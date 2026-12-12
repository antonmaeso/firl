//! Roadmap 1.9: random runs with faults, each from one seed. A failure
//! prints its seed and every step; replay it with
//! `FIRL_SIM_SEED=<seed> cargo test -p firl-prototype --test random_runs replay`.
//! `FIRL_SIM_RUNS=<n>` runs more seeds (default 16).

use firl_prototype::runs::{run, RunConfig};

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
