# firl-protocol

> The wire format and the signed records: protocol versions, versioned frames, canonical encoding, signing bytes, and each record's self-check.

**Consensus-critical:** yes
(Yes = every phone must run identical logic. Changes need a protocol version, an ADR and user approval.)

## Purpose
Every phone must turn records into bytes, and bytes back into records, in
exactly the same way, and must cope with friends whose app is a version ahead
or behind (ADR 0020, `docs/protocol/wire-format.md`).

## Responsibilities
- `ProtocolVersion`: the current version (1) and which versions this build reads.
- Frames: `version ‖ kind ‖ record`, version checked before the record is parsed.
- Canonical decoding: refuses any bytes that aren't the one encoding of the value.
- Signing bytes with domain separation (`firl/metcert`, `firl/guardian`, `firl/approval`, `firl/msg`).
- The signed records (`records`): `MetCert`, `GuardianCert`, `Approval`, `Envelope` (+ `Body`, `GroupId`), and (1.3) `KeyRotation`, `KeyRevocation`, `ContactRevocation`, `ApprovalRevocation`, `GuardianshipEnd`, `RemovalVote`. Each checks itself: version supported, shape, signatures. Records are built from a signing function, so this crate never holds a private key.

**Not responsible for:**
- Signature maths (`firl-crypto`).
- Whether a record is allowed in context (membership, guardianship, revocations): the rules (`firl-rules`, later; the prototype for now).
- Protocol version 2 (ADR 0063): `KeyChange::RecoveryUpdate(RecoveryCert)` and the vouching packets `LostCert`, `VouchAsk`, `Vouch`, `Vouched`; version 1 is still read (`OLDEST_SUPPORTED`).
- Feature `dev` (dev builds only, ADR 0066): `records::dev_vouches` lowers how many friends must vouch (and can be chosen) to 1 or 2; `min_recovery_friends()` and `recovery_friends_needed()` follow it. Off at start; release builds don't have it.

## Public API
- `ProtocolVersion` (`CURRENT`, `OLDEST_SUPPORTED`, `check`, `is_supported`), `VersionError`.
- `trait Record { const KIND: RecordKind; fn version(&self) }`, `RecordKind`.
- `to_frame`, `from_frame`, `read_header` / `Header`, `FrameError`.
- `encode`, `decode_canonical`.
- `signing_bytes(domain, version, fields)`, `Domain`.
- `records`: `CertBody`/`MetCert` (`verify`, `connects`), `GuardianBody`/`GuardianCert` (`sign`, `verify`), `Approval` (`sign`, `verify`), `Envelope` (`sign`, `verify_sig`, `signing_bytes`; signed `deps` and `sent_at` since 1.4), `Body` (`Create`, `Text`, `Add`, `Leave`, `Vote`, `Revoke`), `GroupRevocation`, `GroupId` (`derive`).
- `records` (1.3): `KeyRotation`/`RotationBody` and `KeyRevocation`/`RevocationBody` (`sign`, `verify`, `effective_at`, `is_effective_at`), `Authority`; `ContactRevocation` (`revokes`), `ApprovalRevocation` (`revokes`), `GuardianshipEnd` (`ends`), `RemovalVote` (`expires_at`, `is_live_at`); `GuardianCert::is_active_at`; (1.5) `RecoveryBody`/`RecoveryCert` (`sign`, `verify`), `KeyChangeCancel` (`sign`, `verify`, `cancels`), (1.6) `DeviceKeys` (`sign`, `verify`), `Direct`, `DirectPlain`, `DirectBody` (1.8: `Sync { group, payload }`, a sealed sync reply, ADR 0030; `Relay(RelayNote)`, with `MailboxList` (`is_valid`), `Holder`, `MAX_HOLDERS`: friends holding mail, ADR 0043), `Body::Chat(Sealed)` (replaces plaintext `Text`), `Body::KeyChange(KeyChange)`, `recovery` certs in `Body::Create`/`Add`; (1.8) `CarriedMove` and `moves` in `Body::Create`/`Add` (ADR 0031); `RecordError`; constants `SOCIAL_RECOVERY_DELAY_SECS`, `MIN_RECOVERY_FRIENDS`, `VOTE_LIFETIME_SECS`; `recovery_friends_needed` (a majority of the chosen friends, at least 3; K70, ADR 0050); (fast track, ADR 0033) `EndpointCert` (`sign`, `verify`, `MAX_RELAY_URL`), `Packet`, `PacketFrame`, `ProofSet`.

## Commands / events
None.

## Ports
- **Uses:** none (pure functions).
- **Implements:** none.

## Depends on / used by
- **Depends on:** `firl-types`, `firl-crypto`. External: `serde`, `postcard` 1 (default features off, so no heapless). Dev: `proptest`, `p256` (a test-only signer).
- **Used by:** `firl-prototype`.

## Invariants & security guarantees
- Device keys need the identity key's signature, so nobody can publish their encryption keys under someone else's identity (`device_keys_forged_or_swapped_are_rejected`); a chat's ciphertext is covered by the author's signature (`envelope_valid_forged_and_altered`); session keys are never printed (`session_keys_are_never_printed`).
- A recovery cert needs the identity key's and the recovery key's signatures, so nobody can name their own recovery key for someone else (`recovery_cert_needs_both_signatures`); a cancel only counts during the wait (`cancel_only_counts_during_the_wait`).
- A newer or too-old version is refused before the record body is parsed (`newer_version_is_refused_before_reading_the_record`, `older_than_supported_is_refused`).
- Only canonical bytes are accepted: over-long numbers, trailing bytes and unsorted maps are refused (`over_long_numbers_are_refused`, `trailing_bytes_are_refused`, `unsorted_map_is_refused`; property `accepted_bytes_are_canonical`).
- Frame header and record must agree on the version (`header_and_record_must_agree_on_version`).
- Signing bytes differ for every domain and version (`signing_bytes_separate_domains_and_versions`); the exact layout is pinned (`frame_layout_is_pinned`, `signing_bytes_are_pinned`).
- Random or mutated input never panics (properties `accepted_bytes_are_canonical`, `mutated_frames_never_panic_and_stay_canonical`).
- Records with a forged or altered signature, or out-of-order MetCert keys, fail `verify` (`tests/records.rs`); the group id derivation is pinned (`group_id_is_pinned`).
- New records: a valid one verifies; a forged signature, a field changed after signing, or a different version is rejected; time behaviour is exact at the boundaries (`tests/key_records.rs`, `tests/revocation_records.rs`). Highlights: `rotation_to_a_key_the_signer_does_not_hold_is_rejected`, `rotation_with_a_friend_counted_twice_is_rejected`, `friends_rotation_waits_48_hours`, `unfriend_forged_by_someone_else_is_rejected`, `approval_revocation_cancels_earlier_approvals_from_any_parent`, `removal_vote_expires_after_7_days`; the friends threshold (a majority, at least 3) in `social_recovery_needs_a_majority_of_the_chosen_friends_at_least_three` and the property `the_friends_needed_are_the_smallest_majority_of_at_least_three` (ADR 0050).
- A changed record frame never verifies (properties in `tests/record_properties.rs`).
- No `unsafe` (`#![forbid(unsafe_code)]`).

## Errors
- `RecordError` (`Version`, `Malformed(why)`, `BadSignature`) from the new records' `verify`: ignore the record.
- `FrameError` (`Malformed`, `NonCanonical`, `Version(VersionError)`, `UnknownKind`, `WrongKind`, `VersionMismatch`): drop the bytes; in sync, fetch from another phone.
- `VersionError::TooNew` means the sender's app is newer: the app can suggest updating. `TooOld`: the sender's app is too old.

## Testing
- Unit tests in `src/version.rs`; wire tests and property tests (1000 cases each) in `tests/wire.rs`; record self-checks in `tests/records.rs`, `tests/key_records.rs`, `tests/revocation_records.rs`, `tests/recovery_records.rs`, `tests/device_records.rs`, `tests/network_records.rs` (ADR 0033), properties in `tests/record_properties.rs` (signer helper in `tests/common`).
- Prototype-level: `core/crates/firl-prototype/tests/wire.rs`.
- Fuzzing (roadmap 1.11): `core/fuzz` targets `frame` (every record's frame, then its self-check; accepted bytes must be canonical) and `packet` (packet frames as the driver reads them); `docs/testing.md`, "Fuzzing".
- Run: `cd core && cargo nextest run -p firl-protocol`.
- `tests/wire.rs`: frames pinned at version 1 and at version 2 (`version_2_frame_layout_is_pinned`).

## Related flows & ADRs
- Flows: `docs/architecture/flows/sync-catch-up.md`.
- ADRs: 0063, 0066, 0005, 0008, 0009, 0010 (what the records are for), 0015 (event-sourced core), 0019 (key/signature encoding), 0020 (wire format), 0021 (revocation, key-change and vote records), 0033 (endpoint certs, packets).
