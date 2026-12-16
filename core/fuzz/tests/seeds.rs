//! Runs every fuzz target on stable: over its seeds and simple mutations
//! of them (truncations, flipped bytes). Not a substitute for fuzzing
//! (`docs/testing.md`, "Fuzzing"), but it keeps the targets building and
//! their seeds decoding, and replays anything saved under `regressions/`.

use firl_fuzz::seeds::{seeds, TARGETS};
use firl_protocol::from_frame;
use firl_protocol::records::PacketFrame;

/// A small deterministic generator (xorshift), so failures repeat.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

fn mutations(seed: &[u8], rng: &mut Rng, n: usize) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    for _ in 0..n {
        let mut m = seed.to_vec();
        match rng.next() % 4 {
            0 if !m.is_empty() => m.truncate(rng.next() as usize % m.len()),
            1 if !m.is_empty() => {
                let i = rng.next() as usize % m.len();
                m[i] ^= 1 << (rng.next() % 8);
            }
            2 if !m.is_empty() => {
                let i = rng.next() as usize % m.len();
                m[i] = rng.next() as u8;
            }
            _ => m.extend((0..rng.next() % 8).map(|_| rng.next() as u8)),
        }
        out.push(m);
    }
    out
}

#[test]
fn every_target_has_seeds_and_survives_mutations_of_them() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for (name, run) in TARGETS {
        let seeds = seeds(name);
        assert!(!seeds.is_empty(), "{name} has no seeds");
        for seed in &seeds {
            run(seed);
            for m in mutations(seed, &mut rng, 16) {
                run(&m);
            }
        }
        run(&[]);
    }
}

#[test]
fn packet_seeds_are_real_packets() {
    for seed in seeds("packet") {
        assert!(from_frame::<PacketFrame>(&seed).is_ok());
    }
}

/// Inputs that once crashed a target, saved as `regressions/<target>/*`.
#[test]
fn saved_crashes_stay_fixed() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("regressions");
    for (name, run) in TARGETS {
        let Ok(dir) = std::fs::read_dir(root.join(name)) else {
            continue;
        };
        for file in dir {
            run(&std::fs::read(file.unwrap().path()).unwrap());
        }
    }
}

/// The two crashes fuzzing found (roadmap 1.11), as the `sync` target
/// meets them: a member's `Fetch` running backwards, and a message
/// numbered 0 in a reply.
#[test]
fn found_by_fuzzing_backwards_fetch_and_message_zero() {
    use firl_engine::sync::{Request, Response};
    use firl_fuzz::fixture::World;
    use firl_protocol::encode;
    let w = World::get();
    let backwards = Request::Fetch {
        author: w.bob,
        from: 2,
        to: 1,
    };
    firl_fuzz::targets::sync(&[&[0][..], &encode(&backwards)].concat());
    let mut zero = w.alice_group.envelopes().next().unwrap().clone();
    zero.seq = 0;
    let reply = Response::Messages(vec![zero]);
    firl_fuzz::targets::sync(&[&[1][..], &encode(&reply)].concat());
}

#[test]
fn a_huge_summary_is_planned_quickly() {
    // K47 (ADR 0052): the `sync` target used to skip summaries claiming
    // more than 100,000 missing messages; now it plans them, quickly.
    use firl_engine::sync::{Summary, VersionVector};
    use firl_fuzz::fixture::World;
    use firl_protocol::encode;
    let w = World::get();
    let huge = VersionVector([(w.bob, 1u64 << 60), (w.alice.id(), u64::MAX)].into());
    let s = Summary {
        have: huge.clone(),
        membership: huge,
    };
    let started = std::time::Instant::now();
    firl_fuzz::targets::sync(&[&[2][..], &encode(&s)].concat());
    assert!(started.elapsed() < std::time::Duration::from_secs(10));
}
