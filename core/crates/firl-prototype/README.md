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
- `identity`: `Identity` (`generate`, `from_signer`, `sign`, `envelope`, `approve(child, contact, now)`), `PublicId` (= `firl_types::PublicKey`)
- `metcert`: `Exchange`, `QrPayload`, `missing_meeting`; re-exports `MetCert`, `CertBody` from `firl-protocol`
- `guardian`: `link`, `Supervision`; re-exports `GuardianCert`, `GuardianBody`, `Approval`
- `message`: re-exports `Envelope`, `Body`, `GroupId`

The record types live in `firl-protocol::records` (moved there in roadmap 1.3); this crate keeps the meeting exchange, the group rules, sync and the simulator.
- `group`: `Replica` (one phone's copy of a group), `Reject`
- `sync`: `VersionVector`, `Planner`, `respond`
- `sim`: `Sim`, `Phone`, `SyncReport`

## Commands / events
None (library API only).

## Ports
- **Uses:** `DeviceSigner` (through `Identity`; `SoftwareSigner` by default, any signer via `Identity::from_signer`).
- **Implements:** none.

## Depends on / used by
- **Depends on:** `firl-types`, `firl-crypto` (P-256 verify), `firl-protocol` (versions, frames, signing bytes), `firl-ports` (feature `dev`, for `SoftwareSigner`). External: getrandom (OS randomness for nonces and salts), serde.
- **Used by:** nothing (reference only).

## Invariants & security guarantees
- A group is valid only if every pair of members has a valid MetCert (`group_needs_every_pair_to_have_met`, `every_phone_rejects_a_cheating_add`).
- A supervised child's pairs also need a parent approval (`tests/parents.rs`).
- Messages with bad signatures, or a second different message with the same number, are rejected (`tampered_messages_are_rejected_and_fetched_elsewhere`, `same_number_different_content_is_caught`).
- Removed members are cut off (`removed_member_is_cut_off`).
- A message whose signature was swapped for its high-S twin is rejected (`high_s_copy_of_a_real_message_is_rejected`).
- If the device refuses to sign, nothing is applied or sent (`locked_key_sends_nothing`, `locked_key_cannot_meet`).
- Every record carries a signed protocol version; records of an unsupported version are refused, never applied (`message_from_a_newer_app_is_refused_not_misread`, `message_from_a_too_old_app_is_refused`, `a_met_cert_from_a_newer_app_does_not_count`).
- In the simulator, messages cross between phones as `firl-protocol` frames (`newer_peer_is_skipped_and_data_fetched_elsewhere`).

## Errors
`group::Reject` explains why a record was refused; `metcert::ExchangeError` why a meeting failed. Both have `SigningFailed(SignError)` for when the device won't sign. `Reject::UnsupportedVersion` and `Reject::Malformed` cover records from other protocol versions and bad bytes.

## Testing
- Integration scenarios: `tests/scenarios.rs` (16), `tests/parents.rs` (10), `tests/signing.rs` (4: P-256 identities, a locked key sends nothing / can't meet, high-S copies rejected), `tests/wire.rs` (7: every record round-trips as a frame; newer/older-version records refused; a newer peer is skipped in sync).
- Run: `cargo nextest run -p firl-prototype` (or `cargo test -p firl-prototype`).
- Demo: `cargo run -p firl-prototype --example demo`.

## Related flows & ADRs
- Flows: `docs/architecture/flows/meeting.md`, `sync-catch-up.md`
- ADRs: 0002 (P-256 keys), 0009 (guardian mode), 0013 (module structure), 0018 (first-responder sync), 0019 (key/signature encoding), 0020 (wire format)
