# Testing

Policy: `docs/PLAN.md` section 19. Every change adds tests at each level it affects.

## Unit
```bash
cd core && cargo nextest run --workspace
```

## Integration
Today: the prototype's scenario tests (part of the command above).
From Phase 1: simulator, property tests, port contract tests, FFI tests.

### Random simulator runs and property tests (roadmaps 1.9 and 1.10, ADR 0032)
Each run plays a random world (meetings, chats, adds, leaves, votes,
unfriends, offline phones, partitions, lost packets, reboots) from one seed,
heals the network, and checks the properties:
- **No group ever breaks the all-pairs rule:** after every step, every
  phone's own copy of the group has only members who met each other in
  person (checked against the meetings that really happened, by person,
  whatever keys they hold).
- **All phones end in the same state:** after healing, the phones that think
  they're members agree on the log, its outcomes and the members, and they
  are exactly those members; no unfriended pair shares the group.

The full size, 10,000 seeds in the seeded release build (CI: the nightly
`properties` workflow):
```bash
scripts/property-runs.sh
```
The test suite runs 16 seeds, spread over every CPU. Run more, start
elsewhere (`FIRL_SIM_FIRST`), or replay a failure:
```bash
cd core && FIRL_SIM_RUNS=2000 FIRL_SIM_FIRST=5000 cargo test --release -p firl-prototype --test random_runs
cd core && FIRL_SIM_SEED=260 cargo test -p firl-prototype --test random_runs replay -- --nocapture
```
A failure prints its seed and every step. In a normal build vodozemac's own
randomness still varies (K19); for an exact replay, run the seeded build:
```bash
FIRL_SIM_SEED=260 scripts/sim-seeded.sh --test random_runs replay -- --nocapture
```

## End-to-end
From Phase 3: Maestro flows on two emulators (`maestro test e2e/`) plus the real-device checklist.

## Manual
Hands-on cases on real phones, a bug template and a results log: `docs/manual-testing.md`.
Every manual failure becomes an automated test before it is fixed.
How to run everything: `docs/running.md`.

## Docs and boundaries
```bash
python3 scripts/check-docs.py && python3 scripts/check-deps.py && python3 scripts/gen-deps.py --check && python3 scripts/check-flows.py
```
