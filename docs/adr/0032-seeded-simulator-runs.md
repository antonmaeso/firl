# ADR 0032: Simulator runs replay from one seed

- **Status:** accepted
- **Date:** 2026-12-12
- **Consensus-critical:** no (test tooling only; never shipped)

## Context
Roadmap 1.9 asks for a simulator where **any failure reproduces from one
seed number**. The simulator (`firl-prototype::sim`) drew every random value
from the operating system: identity keys, recovery secrets, MetCert nonces,
group salts, pickle keys, and (inside vodozemac) encryption keys and
ciphertexts. Two runs of the same scenario therefore differed, and because
concurrent messages are ordered by their entry ids (hashes over their bytes,
ADR 0022), even the order of concurrent messages could differ (K19).

## Decision
- A per-thread seeded stream (`firl_prototype::seed`): after `seed(n)` on a
  thread, `random_bytes` (and so `Identity::generate`, recovery secrets,
  nonces, salts and pickle keys) draws from BLAKE3(domain, seed, counter)
  instead of the OS. Unseeded threads keep using the OS, so every existing
  test and the demo behave as before.
- `Sim::seeded(seed, names)` seeds the thread and gives the world its own
  stream (`Sim::world`, a separate domain) for the simulator's own choices,
  so that drawing one more key doesn't shift the schedule and vice versa.
- Per thread rather than global, so tests running side by side don't
  disturb each other's streams.
- **Faults** (`Sim::faults`, drawn from `Sim::world`): a sync request or
  reply is lost with `loss_percent` (the asker fails over to another phone,
  as for a phone that walks away); `jitter_ms` adds random answer time, so
  "fastest first" varies; with `reboot_percent` the asking phone or the
  phone asked is killed mid-sync and restarts from its store (what the
  asker fetched and hadn't saved is gone, and its sync ends). Only phones
  with a store reboot. `Sim::partition` splits the network until
  `Sim::heal`. Pairwise (Olm) messages aren't lost: the transport retries
  them, and they wait in `Sim::mail` while the receiver is unreachable.
  A fault with chance 0 draws nothing, so turning one on doesn't shift the
  others' draws.
- **Random runs** (`firl_prototype::runs::run(seed, config)`): from a seed,
  3 to 6 phones meet, one group forms, and 40 random actions follow
  (send, sync, add, leave, vote, unfriend, meet, time passing, partitions,
  offline phones, restarts, fault changes). Then the network heals and
  everyone syncs until nothing changes, and the run checks: the phones that
  think they're members agree on the log and its outcomes and are exactly
  the members; every pair of members met; no unfriended pair shares the
  group. A panic counts as a failure. A failure prints its seed, a replay
  command and every step. The test suite runs 16 seeds; `FIRL_SIM_RUNS`
  runs more. 1.10's property tests build on this.
- The first runs found two bugs in how the simulator plays a phone, both
  of which a real phone must avoid too:
  - seed 260: a phone answering a sync moved its Olm ratchet on and
    rebooted before saving, so the pair could never sync directly again.
    The simulator now saves a phone's sessions before a sealed reply
    leaves; `firl-node` must do the same (K32).
  - seed 850: a member added again by someone who never heard of its
    earlier add got a fresh copy of the group, forgot its own messages and
    reused number 1, which everyone else refused (two messages with one
    number), so phones disagreed for good. The newcomer now merges the
    history into the copy it has; `firl-node` must never let a phone's own
    numbers go back (K33).
- **vodozemac's randomness (K19; the user chose this option, 2026-12-12):**
  vodozemac draws from `rand::rng()`, which seeds itself from `getrandom`.
  `firl-prototype` implements getrandom's `custom` backend hook
  (`__getrandom_v03_custom`): on a seeded thread it reads the seeded
  stream, elsewhere `/dev/urandom`; `seed(n)` also reseeds `rand`'s
  per-thread generator, so earlier work on the thread doesn't leak in. The
  hook exists only with `--cfg getrandom_backend="custom"`, which only
  `scripts/sim-seeded.sh` sets, in its own target directory
  (`core/target/seeded`). Normal and release builds use the OS directly
  and don't contain the hook. `scripts/check-deps.py` fails if a cargo
  config sets that cfg or another crate implements the hook. It is the one
  `unsafe` item in the workspace (an exported symbol and a raw buffer), so
  `firl-prototype` uses `deny` instead of the workspace's `forbid`;
  consensus-critical crates keep `forbid`. CI runs the seeded build as its
  own job.

## Alternatives considered
- **Pass an RNG into every constructor:** cleaner, but `Identity`, `Exchange`
  and `Replica::create` are used throughout the tests; a thread-local keeps
  their signatures, and a `getrandom` hook (the only way to reach
  vodozemac's randomness) needs a thread-local anyway.
- **A PRNG crate (`rand_chacha`):** a new dependency for something BLAKE3 in
  counter mode already does.
- **For vodozemac: seed everything else only** (no `unsafe`): the seed
  would replay the schedule, but the order of concurrent messages could
  still differ, so some failures wouldn't reproduce (seed 850 failed in
  only some reruns before this change).
- **For vodozemac: a fork that takes an RNG:** clean, but a crypto library
  fork to maintain.

## Consequences
- Good: identities, recovery words, group ids and the simulator's choices
  replay exactly from one number.
- Bad / costs: a hidden per-thread state; a test that seeds a thread and
  then makes an unseeded `Sim::new` on it gets deterministic keys (harmless
  in tests). The stream is predictable by design, so it must never reach a
  real phone: it lives only in the never-shipped prototype crate.
- Bad / costs: one `unsafe` item, and a second build for seeded runs.
- Follow-up work: 1.10 runs 10,000+ seeds (in the seeded build) and adds
  more invariants (removed members can't read new messages).

## Affected modules, flows and docs
- Modules: `firl-prototype` (`seed`, `sim`, `identity`)
- Flows: none
- Protocol docs: none
