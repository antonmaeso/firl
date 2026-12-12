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
- The signed records (`records`): `MetCert`, `GuardianCert`, `Approval`, `Envelope` (+ `Body`, `GroupId`). Each checks itself: version supported, shape, signatures. Records are built from a signing function, so this crate never holds a private key.

**Not responsible for:**
- Signature maths (`firl-crypto`).
- Whether a record is allowed in context (membership, guardianship, revocations): the rules (`firl-rules`, later; the prototype for now).

## Public API
- `ProtocolVersion` (`CURRENT`, `OLDEST_SUPPORTED`, `check`, `is_supported`), `VersionError`.
- `trait Record { const KIND: RecordKind; fn version(&self) }`, `RecordKind`.
- `to_frame`, `from_frame`, `read_header` / `Header`, `FrameError`.
- `encode`, `decode_canonical`.
- `signing_bytes(domain, version, fields)`, `Domain`.
- `records`: `CertBody`/`MetCert` (`verify`, `connects`), `GuardianBody`/`GuardianCert` (`sign`, `verify`), `Approval` (`sign`, `verify`), `Envelope` (`sign`, `verify_sig`, `signing_bytes`), `Body`, `GroupId` (`derive`).

## Commands / events
None.

## Ports
- **Uses:** none (pure functions).
- **Implements:** none.

## Depends on / used by
- **Depends on:** `firl-types`, `firl-crypto`. External: `serde`, `postcard` 1 (default features off, so no heapless). Dev: `proptest`, `p256` (a test-only signer).
- **Used by:** `firl-prototype`.

## Invariants & security guarantees
- A newer or too-old version is refused before the record body is parsed (`newer_version_is_refused_before_reading_the_record`, `older_than_supported_is_refused`).
- Only canonical bytes are accepted: over-long numbers, trailing bytes and unsorted maps are refused (`over_long_numbers_are_refused`, `trailing_bytes_are_refused`, `unsorted_map_is_refused`; property `accepted_bytes_are_canonical`).
- Frame header and record must agree on the version (`header_and_record_must_agree_on_version`).
- Signing bytes differ for every domain and version (`signing_bytes_separate_domains_and_versions`); the exact layout is pinned (`frame_layout_is_pinned`, `signing_bytes_are_pinned`).
- Random or mutated input never panics (properties `accepted_bytes_are_canonical`, `mutated_frames_never_panic_and_stay_canonical`).
- Records with a forged or altered signature, or out-of-order MetCert keys, fail `verify` (`tests/records.rs`); the group id derivation is pinned (`group_id_is_pinned`).
- No `unsafe` (`#![forbid(unsafe_code)]`).

## Errors
- `FrameError` (`Malformed`, `NonCanonical`, `Version(VersionError)`, `UnknownKind`, `WrongKind`, `VersionMismatch`): drop the bytes; in sync, fetch from another phone.
- `VersionError::TooNew` means the sender's app is newer: the app can suggest updating. `TooOld`: the sender's app is too old.

## Testing
- Unit tests in `src/version.rs`; wire tests and property tests (1000 cases each) in `tests/wire.rs`; record self-checks in `tests/records.rs` (signer helper in `tests/common`).
- Prototype-level: `core/crates/firl-prototype/tests/wire.rs`.
- Run: `cd core && cargo nextest run -p firl-protocol`.

## Related flows & ADRs
- Flows: `docs/architecture/flows/sync-catch-up.md`.
- ADRs: 0015 (event-sourced core), 0019 (key/signature encoding), 0020 (wire format).
