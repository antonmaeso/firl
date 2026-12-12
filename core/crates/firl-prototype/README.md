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

**Not responsible for:** encryption, real networking, storage, real hardware
keys (it signs through `DeviceSigner` with the dev-only `SoftwareSigner`),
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
- **Uses:** `DeviceSigner` (through `Identity`; `SoftwareSigner` by default, any signer via `Identity::from_signer`).
- **Implements:** none.

## Depends on / used by
- **Depends on:** `firl-types`, `firl-crypto` (P-256 verify), `firl-ports` (feature `dev`, for `SoftwareSigner`). External: getrandom (OS randomness for nonces and salts), serde, postcard (default features off, so no heapless), blake3.
- **Used by:** nothing (reference only).

## Invariants & security guarantees
- A group is valid only if every pair of members has a valid MetCert (`group_needs_every_pair_to_have_met`, `every_phone_rejects_a_cheating_add`).
- A supervised child's pairs also need a parent approval (`tests/parents.rs`).
- Messages with bad signatures, or a second different message with the same number, are rejected (`tampered_messages_are_rejected_and_fetched_elsewhere`, `same_number_different_content_is_caught`).
- Removed members are cut off (`removed_member_is_cut_off`).
- A message whose signature was swapped for its high-S twin is rejected (`high_s_copy_of_a_real_message_is_rejected`).
- If the device refuses to sign, nothing is applied or sent (`locked_key_sends_nothing`, `locked_key_cannot_meet`).

## Errors
`group::Reject` explains why a record was refused; `metcert::ExchangeError` why a meeting failed. Both have `SigningFailed(SignError)` for when the device won't sign.

## Testing
- Integration scenarios: `tests/scenarios.rs` (16), `tests/parents.rs` (10), `tests/signing.rs` (4: P-256 identities, a locked key sends nothing / can't meet, high-S copies rejected).
- Run: `cargo nextest run -p firl-prototype` (or `cargo test -p firl-prototype`).
- Demo: `cargo run -p firl-prototype --example demo`.

## Related flows & ADRs
- Flows: `docs/architecture/flows/meeting.md`, `sync-catch-up.md`
- ADRs: 0002 (P-256 keys), 0009 (guardian mode), 0013 (module structure), 0018 (first-responder sync), 0019 (key/signature encoding)
