---
name: run-firl
description: Build, run, start, test and drive firl, the peer-to-peer chat app - several phones on this computer that meet, create groups, send and receive messages, go offline and come back, directly or through a relay. Use when asked to run firl, try a change in the real app, reproduce a chat/sync/meeting bug, or check that phones still talk to each other.
---

firl is a Rust core with a dev-only terminal phone, `firl` (there is no
Android app yet, so nothing to screenshot). Drive it with
`.claude/skills/run-firl/driver.py`: it runs several `firl` phones from a
script on stdin and prints the whole conversation.

Paths are relative to the repo root. Checked on macOS and on a clean
Ubuntu 24.04 container.

## Prerequisites

Ubuntu, as root (macOS needs only the Xcode command-line tools and Rust):

```bash
apt-get update && apt-get install -y gcc make perl curl ca-certificates python3
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
source ~/.cargo/env
```

## Build

3-5 minutes the first time (OpenSSL and SQLCipher from source), then seconds:

```bash
(cd core && cargo build -p firl-cli)
```

## Run (agent path)

The main journey, about 40 s. Three phones meet, chat, one goes offline and
catches up, and a newcomer who hasn't met everyone is refused:

```bash
python3 .claude/skills/run-firl/driver.py smoke
```

It ends with `OK` (exit 0), or `FAILED: <why>` (exit 1) at the first problem.

Your own script:

```bash
python3 .claude/skills/run-firl/driver.py <<'END'
meet alice bob
alice: create pals 1
alice: say 1 hello
wait bob ^hello$
stop bob
alice: say 1 while you were out
start bob
wait bob while you were out
bob: read 1
END
```

| Line | Does |
|---|---|
| `alice: <command>` | Types a `firl` command and waits until it's done. Fails if firl answers `! …` |
| `refused alice: <command>` | The same, but fails unless firl answers `! …` |
| `meet alice bob` | Swaps single-use meeting codes |
| `wait bob <regex>` | Waits up to 60 s for a message from someone else whose text matches |
| `stop bob` / `start bob` | Quits, and opens the same phone again |
| `sleep 3`, `# …` | Waits; a comment |

A phone (any lower-case name) starts when first named. `firl` commands:
`create <name> <contact#>...`, `add <group#> <contact#>`, `say <group#> <text>`,
`read <group#>`, `groups`, `contacts`, `id`, `sync`, `help`.

| Option | Does |
|---|---|
| (none) | Direct connections on 127.0.0.1, no relay |
| `--relay local` | Starts its own relay on a free port; everything goes through it. Needs `cargo install iroh-relay --version 1.7.0 --features server` |
| `--relay http://<host>:3340` | The same, through a relay that is already running |
| `--state DIR` | Keeps the phones, so the next call can go on where this one stopped |

## Below the terminal

Most changes are in `firl-engine`, `firl-rules` or `firl-node`. The fastest
way in is a test in `core/crates/firl-node/tests/node.rs`: its `Sim` runs
whole phones in one process, with a fake network and clock.

```bash
cd core && cargo nextest run -p firl-node --features dev -E 'test(the_watcher)'
```

From Kotlin, as the Android app will (needs Gradle and Java 17+):

```bash
scripts/test-ffi.sh
```

## Test

```bash
cd core && cargo nextest run --workspace
```

CLAUDE.md step 5 lists every check a change needs. A second, real computer:
`scripts/two-computers.py` (`docs/running.md`, section 4).

## Gotchas

- **`say`, `create` and `add` take up to 30 s while a member is away.** They
  wait for that phone to answer. It isn't a hang, and the message is saved.
- **A phone that was just started may print nothing for about 25 s**: it
  first catches up with everyone.
- **Both phones say `Waiting` after `meet`**: through a relay, a phone that was
  just started isn't connected yet. Paste the same code again (the driver does).
- **A restart prints old messages again**, so `wait` after `start` can match
  one from before. Use a different text for each message.
- **Group numbers move.** `groups` is sorted by name, so creating `apes`
  after `pals` turns `pals` into group 2. Contacts are numbered by meeting time.
- **`<can't read yet>` is right for a newcomer**: they have no keys for
  messages sent before they joined.
- **The prompt never says "done".** The driver types an unknown command after
  each one and waits for that error. Do the same if you drive `firl` yourself.
- **Don't point `--state` at a real phone's folder** (such as `~/.firl-a`):
  it may be open in someone's terminal.

## Troubleshooting

- **`Can't locate FindBin.pm` / `openssl-src: failed to build OpenSSL`**:
  Ubuntu's built-in perl is cut down. `apt-get install -y perl`.
- **`Command 'make' not found` from `openssl-sys`**: `apt-get install -y make`.
- **`No space left on device`**: `core/target/debug` grows to about 15 GB.
  Delete that folder; it's rebuilt.
- **Clippy 1.92 reports `nonminimal_bool` in `firl-rules/src/group.rs`**: an
  old toolchain; newer ones (and CI) don't. Add `-A clippy::nonminimal_bool`.
