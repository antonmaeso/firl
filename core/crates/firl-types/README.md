# firl-types

> Basic types every firl crate shares: P-256 identity public keys and signatures, as bytes.

**Consensus-critical:** yes
(Yes = every phone must run identical logic. Changes need a protocol version, an ADR and user approval.)

## Purpose
Gives every crate the same definition of "a public key" and "a signature",
so records, rules and the FFI agree on sizes, ordering and encoding.

## Responsibilities
- `PublicKey`: P-256 SEC1 compressed (33 bytes), ordered bytewise.
- `Signature`: ECDSA P-256 raw `r ‖ s` (64 bytes).
- Serde encoding of both as length-checked byte strings.

**Not responsible for:**
- Checking keys are on the curve or signatures verify (`firl-crypto`).
- Creating keys or signing (`DeviceSigner` port in `firl-ports`).

## Public API
- `PublicKey(pub [u8; 33])`: `as_bytes`, `short` (4 hex bytes for display), `Debug`/`Display`.
- `Signature(pub [u8; 64])`: `as_bytes`.
- `PUBLIC_KEY_LEN`, `SIGNATURE_LEN`.

## Commands / events
None.

## Ports
- **Uses:** none.
- **Implements:** none.

## Depends on / used by
- **Depends on:** no firl crates. External: serde. Dev: postcard.
- **Used by:** `firl-crypto`, `firl-protocol`, `firl-ports`, `firl-prototype`, `firl-attest` (and every crate above them).

## Invariants & security guarantees
- Decoding refuses any byte string that isn't exactly 33 / 64 bytes (`wrong_length_is_refused`).
- Key ordering is bytewise, the same on every phone (`ordering_is_bytewise`).
- `Debug` of a signature shows only a 4-byte prefix (`signature_debug_shows_only_a_prefix`).

## Errors
Serde decode errors for wrong lengths.

## Testing
- Unit tests in `src/lib.rs`.
- Run: `cd core && cargo nextest run -p firl-types`.

## Related flows & ADRs
- Flows: none yet (used by every flow that carries keys).
- ADRs: 0002 (hardware P-256 keys), 0019 (encoding).
