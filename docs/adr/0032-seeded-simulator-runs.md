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
- vodozemac's own randomness (K19) is handled separately (roadmap 1.9,
  follow-up change), since it needs a hook into `getrandom` or a fork.

## Alternatives considered
- **Pass an RNG into every constructor:** cleaner, but `Identity`, `Exchange`
  and `Replica::create` are used throughout the tests; a thread-local keeps
  their signatures, and a `getrandom` hook (the only way to reach
  vodozemac's randomness) needs a thread-local anyway.
- **A PRNG crate (`rand_chacha`):** a new dependency for something BLAKE3 in
  counter mode already does.

## Consequences
- Good: identities, recovery words, group ids and the simulator's choices
  replay exactly from one number.
- Bad / costs: a hidden per-thread state; a test that seeds a thread and
  then makes an unseeded `Sim::new` on it gets deterministic keys (harmless
  in tests). The stream is predictable by design, so it must never reach a
  real phone: it lives only in the never-shipped prototype crate.
- Follow-up work: a random scenario runner on top (roadmap 1.9);
  vodozemac's randomness (K19).

## Affected modules, flows and docs
- Modules: `firl-prototype` (`seed`, `sim`, `identity`)
- Flows: none
- Protocol docs: none
