# firl-prototype

> The first working prototype of the firl rules, kept as a reference and test bed until Phase 1 replaces it with the real crates.

**Consensus-critical:** no (prototype only; never shipped). Its rules move into `firl-rules` / `firl-protocol` in Phase 1.

## Purpose
Proves the core ideas with a phone simulator: in-person MetCerts, the
"everyone in a group has met everyone" rule, parent approvals, signed and
numbered messages, and first-responder catch-up sync.

## Responsibilities
- MetCert exchange (QR + Bluetooth, simulated), group rules, guardian approvals.
- Version-vector sync planner (sans-IO) and an in-memory phone simulator.

**Not responsible for:** encryption, real networking, storage, hardware keys,
revocation, recovery. Those come in Phase 1–2 in the real crates.

## Public API
- `metcert`: `Exchange`, `MetCert`, `missing_meeting`
- `guardian`: `GuardianCert`, `Approval`, `Supervision`
- `message`: `Envelope`, `Body`, `GroupId`
- `group`: `Replica` (one phone's copy of a group), `Reject`
- `sync`: `VersionVector`, `Planner`, `respond`
- `sim`: `Sim`, `Phone`, `SyncReport`

## Commands / events
None (library API only).

## Ports
- **Uses:** none (everything in memory).
- **Implements:** none.

## Depends on / used by
- **Depends on:** no firl crates. External: ed25519-dalek 3, getrandom (OS randomness), serde, postcard (default features off, so no heapless), blake3.
- **Used by:** nothing (reference only).

## Invariants & security guarantees
- A group is valid only if every pair of members has a valid MetCert (`group_needs_every_pair_to_have_met`, `every_phone_rejects_a_cheating_add`).
- A supervised child's pairs also need a parent approval (`tests/parents.rs`).
- Messages with bad signatures, or a second different message with the same number, are rejected (`tampered_messages_are_rejected_and_fetched_elsewhere`, `same_number_different_content_is_caught`).
- Removed members are cut off (`removed_member_is_cut_off`).

## Errors
`group::Reject` explains why a record was refused; `metcert::ExchangeError` why a meeting failed.

## Testing
- Integration scenarios: `tests/scenarios.rs` (16), `tests/parents.rs` (10).
- Run: `cargo nextest run -p firl-prototype` (or `cargo test -p firl-prototype`).
- Demo: `cargo run -p firl-prototype --example demo`.

## Related flows & ADRs
- Flows: `docs/architecture/flows/meeting.md`, `sync-catch-up.md`
- ADRs: 0009 (guardian mode), 0013 (module structure), 0018 (first-responder sync)
