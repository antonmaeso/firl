# firl-fuzz

> Fuzz targets for every decoder in the core (roadmap 1.11): bytes from other phones, pasted or scanned codes, and the phone's own storage.

**Consensus-critical:** no
(Yes = every phone must run identical logic. Changes need a protocol version, an ADR and user approval.)

## Purpose
Every decoder must turn any bytes into a value or an error: never a panic, a
hang or running out of memory. Fuzzing tries millions of inputs, guided by
what code they reach, to find the ones that don't (`docs/PLAN.md` 19.4).
Test tooling only: its own Cargo workspace (cargo-fuzz needs nightly Rust),
not part of the core's workspace, and nothing here ships.

## Responsibilities
Ten targets (`src/targets.rs`; binaries in `fuzz_targets/`):

| Target | What it decodes | Through |
|---|---|---|
| `frame` | every signed record's frame (MetCert, guardian links, approvals, messages, key and contact changes, recovery certs, device keys, `Direct`, `EndpointCert`, `PacketFrame`), `DirectPlain`, `ProofSet`, frame headers | `from_frame`, `decode_canonical`, each record's `verify`; an `Envelope` into `Group::insert` |
| `packet` | a packet from the network (ADR 0033) | `from_frame::<PacketFrame>` as the driver reads it; certs, proofs and the sync request inside |
| `sync` | sync requests, replies and summaries | `respond` for a member and a stranger; `admit` + `insert`, `learn_exit`, the `Planner` |
| `meet_code` | a pasted meeting code (the dev stand-in for the QR code) | `MeetCode::from_text`, `Node::whose_code` |
| `recovery` | the recovery QR payload and the 24 words | `RecoverySecret::from_qr_payload`, `from_words` |
| `crypto` | public keys and signatures from outside | `parse_public_key`, `signature_from_der`, `signature_from_raw`, `verify` |
| `direct` | Olm and Megolm ciphertexts, saved sessions | `Sessions::receive`, `open`, `restore`, `open_reply` |
| `node_packet` | any packet reaching a phone in a group, from a contact or a stranger | `Node::accept_cert`, `handle`, `on_sync_reply` |
| `store_load` | a damaged or tampered store | `Node::open` (every saved record, sessions, keys and numbers) |
| `meeting` | a touch, a meeting frame, a frame to a phone that just gave a touch (ADR 0045) | `Touch::from_bytes`, `firl_meet::from_frame`, `Node::answer_meeting`, `Node::touched` |
| `attestation` | a meeting card's key attestation proof (ADR 0060); seeds: Google's real roots as chains | `firl_attest::verify` (certificates, DER reader, the attestation extension); nothing made up may pass |

Where a decoder promises more, the target checks it: accepted bytes are
canonical (re-encoding gives the same bytes), and decoded keys, signatures,
codes and recovery secrets encode back to what was read.

The stateful targets start from `fixture::World`: two phones (Alice and
Bob) that met by pasted codes, share a group, wrote in it and synced. Every
run reopens a copy of Alice's saved store. `seeds` turns their real traffic
and storage into starting inputs.

**Not responsible for:**
- The meeting handshake and the real QR payload (Phase 2, roadmap 2.3):
  they get targets when they exist.
- The FFI's own parsing (`firl-ffi`): ids are compared as hex text, and the
  meeting code goes through `Node::whose_code`, fuzzed here.

## Public API
- `targets::*`: one function per target, `fn(&[u8])`.
- `seeds::TARGETS`, `seeds::seeds(name)`: every target and its seeds.
- `fixture::World::get()`: the shared two-phone world.
- `snap::SnapStore`: an in-memory `Store` that can be copied deeply.
- `examples/write_seeds.rs`: writes the seeds as cargo-fuzz corpora.

## Commands / events
None.

## Ports
- **Uses:** `Store` (its own `SnapStore`), `DeviceSigner` (`SoftwareSigner`).
- **Implements:** `Store` (`SnapStore`, for the fixture only).

## Depends on / used by
- **Depends on:** `firl-types`, `firl-crypto`, `firl-protocol`, `firl-rules`, `firl-engine`, `firl-ports` (`dev`), `firl-node` (`dev`). External: `libfuzzer-sys`, `postcard` (lenient decoding, to reach `handle` more often), `serde`.
- **Used by:** nobody (CI: `fuzz` job in `ci.yml`, `fuzz` workflow).

## Invariants & security guarantees
- No decoder panics on any input (every target, `tests/seeds.rs`).
- Crashes found are kept as inputs in `regressions/<target>/` and replayed
  (`saved_crashes_stay_fixed`, `found_by_fuzzing_backwards_fetch_and_message_zero`).
- Summaries claiming huge message numbers are planned like any other: the
  planner is bounded per summary since K47 (ADR 0052), so the `sync` target
  no longer skips them (`a_huge_summary_is_planned_quickly`).

## Errors
None: targets return nothing; a panic is a finding.

## Testing
- `tests/seeds.rs` (stable): every target over its seeds and 16 mutations of
  each, and the saved crashes. `cd core/fuzz && cargo test --release`.
- Fuzzing (nightly): `scripts/fuzz.sh [seconds] [targets…]`, or one target:
  `cd core && cargo +nightly fuzz run sync`. See `docs/testing.md`, "Fuzzing".

## Related flows & ADRs
- Flows: `docs/architecture/flows/sync-catch-up.md`
- ADRs: 0020 (wire format), 0030 (sealed sync replies), 0033 (endpoint certs, packets), 0034 (meeting codes), 0060 (key attestation)
