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
Each run also records the most rounds any phone's full replay needed to
find stable cut-offs (K7, ADR 0053); the summary line `most replay rounds:
N (seed S), bound 8` shows the most (9: stopped at the bound), and runs that
reached the bound are listed as known issue K7 (1 of the first 500 seeds:
456).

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

### Fuzzing (roadmap 1.11)
Every decoder has a fuzz target in `core/fuzz` (its README lists them):
records and packets from other phones, sync requests and replies, pasted
meeting codes, NFC touches and meeting-handshake frames (`meeting`), key attestation chains (`attestation`), the recovery QR payload and words, keys and signatures, Olm
and Megolm messages, and a damaged store. No input may make one panic, hang
(over 10 s) or use over 2 GB. cargo-fuzz needs nightly Rust, once:
```bash
rustup toolchain install nightly --profile minimal && cargo install cargo-fuzz
```
Every target for 60 s each, or longer, or only some:
```bash
scripts/fuzz.sh
scripts/fuzz.sh 3600                 # the roadmap's bar: 1 hour each, ~9 hours
scripts/fuzz.sh 600 sync node_packet
cd core && cargo +nightly fuzz run sync -- -max_total_time=3600   # one by hand
```
For the 1-hour runs, run targets side by side on a spare machine (one
`scripts/fuzz.sh 3600 <target>` per CPU), or start the `fuzz` workflow in
GitHub Actions by hand with 3600 seconds (its jobs run in parallel). The
script writes seeds from real traffic to `core/fuzz/corpus/<target>/` first
and keeps what the fuzzer finds there. A crash stops it and saves the input
in `core/fuzz/artifacts/<target>/`; replay it with
`cargo +nightly fuzz run <target> <file>`. Fix it like any bug (a failing test
first), then keep the input in `core/fuzz/regressions/<target>/` so it is
replayed from then on. A crash in a consensus-critical crate whose fix would
change which bytes are accepted is not fixed: it goes to
`docs/known-issues.md`.

Without nightly, the targets still run on their seeds and mutations of them,
and on every saved crash (CI does this on every push, then fuzzes each target
for 60 s; the nightly `fuzz` workflow gives each 10 minutes):
```bash
cd core/fuzz && cargo test --release
```
Speed (one CPU, with AddressSanitizer, 2026-12-14): `frame`, `packet`,
`meet_code` and `recovery` run 500,000 to 1,000,000 inputs a minute;
`meeting` about 900,000 in a minute (most inputs stop at the frame);
`crypto`, `direct` and `sync` about 100,000 (signature checks, Olm);
`store_load` and `node_packet`, which reopen a whole phone for every input,
about 20,000 and 5,000.

Found so far: a member's sync `Fetch` running backwards crashed the phone
asked, and a message numbered 0 panicked builds that check overflow; both
fixed in `firl-rules` without changing which messages are accepted. A
summary claiming huge message numbers still makes the planner slow (K47).

### The wake-up server (roadmap 2.4, ADR 0046)
`cargo test -p firl-wake -p firl-wake-server` (part of the workspace run):
sealing and opening, forged and garbled tokens, the rate limit, UnifiedPush
and FCM against fake services, a restarted server, and the real binary
checked to write and print nothing. The load test runs 3 s at 100
wake-ups a second there; the minute-long one is ignored by default:
```bash
cd core && cargo test --release -p firl-wake-server --test wake -- --ignored
```
`firl-node`'s `tests/node.rs` (feature `dev`) wakes phones through a fake
server that opens tokens like the real one.

## Kotlin against the real core
```bash
scripts/test-ffi.sh
FIRL_TEST_RELAY=http://<pi>:3340 scripts/test-ffi.sh    # also through a relay
```
Two phones driven from Kotlin meet, chat and reopen, on this computer.

## Android app (fast track B.3)
```bash
scripts/build-android.sh          # once, and after core changes
cd app && ./gradlew test konsistTest assembleDevDebug assembleHardwareRelease
cd .. && scripts/check-release-apk.sh app/app/build/outputs/apk/hardware/release/*.apk \
  app/app/build/outputs/apk/dev/debug/*.apk     # needs aapt2 (ANDROID_HOME)
```
View models against a fake phone (`:testing`), the model mapping against a
fake core, the Flow of events against the real core on this computer
(`:core-bridge`), and the module rules (Konsist, including "the app logs
nothing"). `test` runs every flavour's unit tests, `testHardware` included
(secure screens, no default relay unless the build's, which is https), and `BackupIsOffTest`. The release check
(roadmap 3.3, ADR 0070) fails if the release APK holds a dev-only call, the
test relay, the dev opener or bindings, or the code screen, or if its merged
manifest allows backups; it also fails if the dev APK lacks any of these,
which would mean the check went blind. In the friends build (ADR 0080) it
also fails unless the release APK is signed by the release certificate only
(`--release-cert`), never a debug key. Instrumented and Maestro
tests come with Phase 3; until then the B cases in `docs/manual-testing.md`.

## End-to-end
Between two computers: `python3 scripts/two-computers.py` (messages answered by a phone on a Linux machine, through a relay; `docs/running.md` §4).

On two phones: `python3 scripts/phone-tests.py`. **By hand, at key moments
only, never in CI and not for every change:**

| When | Run | Takes about |
|---|---|---|
| Before merging a change to meeting, chat, sync or the FFI | `phone-tests.py` (start, meet, chat) | 3 minutes |
| Before a release, and after a consensus or storage change | `phone-tests.py --all` (with recovery through the public DHT) | 15 minutes |
| Looking into one thing | `phone-tests.py --only <names>` | |
| Before merging a change to meeting over Bluetooth (ADR 0068) | `phone-tests.py --bluetooth` | 5 minutes |

`--only contact_info` (also in `--all`, last): each phone gives a name in You ("Ana E2E", "Ben E2E") and a photo (a solid green JPEG the test pushes to the phone's Pictures and picks in Android's picker); they meet again, and each must say "Met <the other's name>", list it under People and show the green photo there (counted in a screenshot: avatars aren't in the accessibility tree). The People screenshots are kept and their folder printed, to look at.

**Lay the phones back to back for every run:** they meet over Bluetooth (T20: the same 4 emoji, Confirm on both), also when they meet again. Meeting by code (dev only) is tested in the core (`a_bad_code_is_nobodys`, `a_stale_meeting_code_is_refused`), not on phones; only the third person of `strangers` (B10), a terminal client without Bluetooth, uses one. `--bluetooth` also says "Not them" (T23), checks a phone that left Meet isn't found (T26) and that the screen follows Bluetooth off and on (T24). A phone with NFC is switched with its chip. Between meetings the tests switch Bluetooth off (and put it back at the end), so phones lying together don't meet by accident. On Android 9 and 10 adb can't switch Bluetooth itself, so the tests press Allow in Android's dialog; Android 9 to 11 also need Location on.

Everything else relies on the tests above, which run in seconds. One of the
phones may be an emulator (`docs/running.md` §5).

It needs two phones on adb (one on a USB cable for the offline test),
the dev build on both, and the relay. It taps, types and reads the screen
through adb, and reads the QR codes from screenshots, so it needs a Mac with
Xcode's command line tools. The third person is the `firl`
terminal client (`cd core && cargo build --release -p firl-cli`). firl's data
on the phones is set aside and put back at the end; the tests' own firl uses
software keys (it writes `e2e-software-keys` in the phone's folder first,
`DevVariant.kt`), so a run needs no fingerprint and never replaces the
Keystore keys of the owner's firl. Hardware keys are tested by hand (H
cases in `docs/manual-testing.md`); after an interrupted run,
`--restore` does that. After a failure it says where it kept a picture and the
structure of both screens. Leave the phones alone while it runs. It meets by code, as nothing can touch
the phones together: meeting by touch is tested by hand (T cases in
`docs/manual-testing.md`). `--help` lists the scenarios.

### Split by phones needed
`scripts/e2e.sh --phones 1|2` (no option: both, one after the other):

| Phones | What | Runs on |
|---|---|---|
| 1 | Maestro flows, `e2e/one-phone/` (`scripts/maestro-tests.sh`); other people are `firl` terminal phones on this computer | the **main test phone**: `--device`, else `$FIRL_MAIN_PHONE`, else the only phone, else the Samsung (`scripts/main-phone.sh`); in CI an Android 14 emulator |
| 2 | `scripts/phone-tests.py` (above) | two phones; with three connected, the two that aren't the main one |

### Maestro flows (roadmap 3.4)
`scripts/maestro-tests.sh [--device SERIAL] [flow…]` clears firl dev's data
and sets software keys before each flow (as the phone tests do), so **it
deletes firl dev's data on that phone**. Flows tagged `two-people` meet
`firl` terminal phones (Carol, Dave) through `scripts/maestro-peer.py`, a
small HTTP server on 127.0.0.1 that Maestro's scripts call (they run on the
computer); it also types meeting codes with adb, as Maestro types 800 letters
about as slowly as a code lasts. Without `core/target/release/firl` those
flows are skipped. Each flow gets new terminal phones. Nothing can touch an
emulator, so in flows tagged `by-touch` the dev app and the helper swap a
touch's bytes in files (`FileTouch.kt`, dev only); the handshake, the emoji and
both Confirms are the real ones.

CI runs every flow on an Android 14 emulator after the Android job
(`maestro` in `ci.yml`), with Maestro pinned and its analytics off; on a
failure it keeps Maestro's screenshots and screen trees (`maestro-debug`).
The dev build shows Compose test tags as view ids (`TEST_TAGS_AS_IDS`,
never in release) and labels its own QR code with the code (the code screen
is dev only), so flows read recovery words (`word-5`) and the code. The
words belong to throwaway test identities; `recover` types BIP 39's public
test phrase.

| Flow | Checks |
|---|---|
| `welcome` | a name, words later, the chats ("You are <name>"); the name stays after a restart, the welcome isn't shown again |
| `recovery-words` | six words shown; an unknown word and wrong words are refused, the right ones open the meeting (ADR 0069) |
| `recovery-friends` 🔒 | (tag `by-touch`) a whole recovery (ADR 0069): six words, Carol and Dave added in person with the same emoji on both phones, the phone lost, a new one with only the words and both friends, closed in between; nobody follows it after four days, both do after four more. Not covered: Bluetooth, a friend's own screens, chip keys (FD8 to FD10) |
| `recover` | on a new phone an unknown word is refused, six words of the list lead to the first friend, starting over asks for them again (ADR 0069) |
| `meet-and-chat` | meet Carol by code, a chat, each reads the other's message |
| `group` | Carol and Dave met each other; a chat with both, both read it, Dave's answer arrives |
| `strangers` 🔒 | no chat with Carol and Dave, who never met ("Not allowed") |
| `remove` 🔒 | Keep changes nothing; Remove takes Carol off the list |
| `bluetooth-permission` | (tag `bluetooth`, skipped without Bluetooth LE) a refused Bluetooth permission shows "Allow Bluetooth", Start touch asks again, allowed it listens ("Hold the phones together", "compare all four emoji"); codes still work. `maestro-tests.sh` switches Bluetooth on for it and puts the setting back; other flows get the Bluetooth permissions granted |

## Manual
Hands-on cases on real phones, a bug template and a results log: `docs/manual-testing.md`.
Every manual failure becomes an automated test before it is fixed.
How to run everything: `docs/running.md`.

## Docs and boundaries
```bash
python3 scripts/check-docs.py && python3 scripts/check-deps.py && python3 scripts/gen-deps.py --check && python3 scripts/check-flows.py
```
