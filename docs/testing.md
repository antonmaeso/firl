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
unfriends, offline phones, partitions, lost packets, reboots, lost phones
kept by a thief, recovery and revocation with the 24 words) from one seed,
heals the network, and checks the properties:
- **No group ever breaks the all-pairs rule:** after every step, every
  phone's own copy of the group has only members who met each other in
  person (checked against the meetings that really happened, by person,
  whatever keys they hold).
- **Removed or revoked keys never get new keys:** no sender seals a message
  for a key its own copy knew had left, was removed, moved or revoked; and
  no phone, a lost phone in a thief's hands included, can decrypt a message
  that wasn't sealed for it (checked by trying, so a reused sending session
  or a key re-shared to the wrong phone fails it).
- **All phones end in the same state:** after healing, the phones that think
  they're members agree on the log, its outcomes and the members, and they
  are exactly those members (a lost phone's key may stay a member until its
  move reaches the group); no unfriended pair shares the group.

A run that meets a known issue doesn't fail: it is counted under its
K-number in `docs/known-issues.md` (`RunSummary::excused`; the test prints
the counts with `--nocapture`). Each excuse is narrow: K16 only for an
unfriend from a lost phone that the rules voided, K30 only when the members
split into parts with no pairwise session between them, K34 only for an
unfriend never posted before its phone was lost. In 10,000 seeds: K16 7,
K30 6, K34 134, no failures.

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

## Kotlin against the real core
```bash
scripts/test-ffi.sh
FIRL_TEST_RELAY=http://<pi>:3340 scripts/test-ffi.sh    # also through a relay
```
Two phones driven from Kotlin meet, chat and reopen, on this computer.

## Android app (fast track B.3)
```bash
scripts/build-android.sh          # once, and after core changes
cd app && ./gradlew test konsistTest assembleDevDebug
```
View models against a fake phone (`:testing`), the model mapping against a
fake core, the Flow of events against the real core on this computer
(`:core-bridge`), and the module rules (Konsist). Instrumented and Maestro
tests come with Phase 3; until then the B cases in `docs/manual-testing.md`.

## End-to-end
Between two computers: `python3 scripts/two-computers.py` (messages answered by a phone on a Linux machine, through a relay; `docs/running.md` §4).

On two phones: `python3 scripts/phone-tests.py`. **By hand, at key moments
only, never in CI and not for every change:**

| When | Run | Takes about |
|---|---|---|
| Before merging a change to meeting, chat, sync or the FFI | `phone-tests.py` (start, meet, chat) | 3 minutes |
| Before a release, and after a consensus or storage change | `phone-tests.py --all` | 10 minutes |
| Looking into one thing | `phone-tests.py --only <names>` | |

Everything else relies on the tests above, which run in seconds. One of the
phones may be an emulator (`docs/running.md` §5).

It needs two phones on adb (one on a USB cable for the offline test),
the dev build on both, and the relay. It taps, types and reads the screen
through adb, and reads the QR codes from screenshots, so it needs a Mac with
Xcode's command line tools. The third person is the `firl`
terminal client (`cd core && cargo build --release -p firl-cli`). firl's data
on the phones is set aside and put back at the end; after an interrupted run,
`--restore` does that. After a failure it says where it kept a picture and the
structure of both screens. Leave the phones alone while it runs. It meets by code, as nothing can touch
the phones together: meeting by touch is tested by hand (T cases in
`docs/manual-testing.md`). `--help` lists the scenarios.

From Phase 3: Maestro flows on two emulators (`maestro test e2e/`), at the same key moments, plus the real-device checklist.

## Manual
Hands-on cases on real phones, a bug template and a results log: `docs/manual-testing.md`.
Every manual failure becomes an automated test before it is fixed.
How to run everything: `docs/running.md`.

## Docs and boundaries
```bash
python3 scripts/check-docs.py && python3 scripts/check-deps.py && python3 scripts/gen-deps.py --check && python3 scripts/check-flows.py
```
