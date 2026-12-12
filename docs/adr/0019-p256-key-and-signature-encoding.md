# ADR 0019: P-256 key and signature encoding (compressed keys, low-S raw signatures)

- **Status:** accepted (approved by the user 2026-12-12)
- **Date:** 2026-12-12
- **Consensus-critical:** yes

## Context
ADR 0002 chose hardware-backed P-256 identity keys. Every phone must agree,
bit for bit, on which keys and signatures are valid; otherwise phones disagree
about who is in a group. Plain ECDSA leaves several choices open:
- a public key has several SEC1 encodings (compressed, uncompressed, and
  non-standard "compact"/"hybrid" forms some libraries accept);
- a signature can be DER or raw `r ‖ s`, and every valid `(r, s)` has a twin
  `(r, n − s)` that also verifies (malleability);
- the hash used over the message.

Android Keystore returns X.509/uncompressed keys and DER signatures with any
`s`; the iPhone Secure Enclave returns raw `r ‖ s` signatures. The Rust
library (`p256` 0.14) neither normalises `s` when signing nor rejects high `s`
when verifying, and accepts the non-standard `0x05` key prefix.

## Decision
- **Public keys** are stored and compared as **SEC1 compressed** points
  (33 bytes: `02`/`03` + x). `firl_crypto::parse_public_key` accepts only
  standard SEC1 (`02`/`03` with 33 bytes, `04` with 65), checks the point is on
  the curve, and returns the compressed form. Verification refuses any key
  whose first byte isn't `02`/`03`.
- **Signatures** are **ECDSA P-256 over SHA-256 of the message** (Android
  `SHA256withECDSA`, iOS `ecdsaSignatureMessageX962SHA256`), encoded as raw
  **`r ‖ s`, 64 bytes, with low S** (`s ≤ n/2`). Verifiers **reject high-S**
  signatures. Signer adapters normalise (`firl_crypto::signature_from_der`,
  `signature_from_raw`), which anyone can do without the private key.
- The private key is only reached through the `DeviceSigner` port
  (`firl-ports`). The software implementation (`SoftwareSigner`, RFC 6979
  deterministic) exists only behind the `dev` Rust feature.

## Alternatives considered
- **DER signatures on the wire:** variable length and several encodings of
  one value; raw is fixed-size and simpler to keep canonical.
- **Accept both high and low S:** a relaying phone could change a message's
  signature bytes without the key, breaking "one message, one encoding"
  (equivocation detection and dedup compare bytes).
- **Uncompressed keys (65 bytes):** larger QR codes and records for no gain.
- **Ed25519 (prototype):** not available in the Secure Enclave (ADR 0002).

## Consequences
- Good: one byte encoding per key and per signature; a known-answer test
  (RFC 6979 A.2.5) pins the exact behaviour.
- Bad / costs: Kotlin/Swift adapters (or the FFI) must convert DER/high-S
  signatures before the core checks them.
- The prototype now signs through `DeviceSigner` with P-256 and depends on
  `firl-types`, `firl-crypto` and `firl-ports` (with `dev`); it stays a
  reference that is never shipped.
- Cargo unifies features across the workspace, so while the prototype is in
  the workspace, workspace builds include `SoftwareSigner`. The Phase 3
  release-build check must build `firl-ffi` on its own (`-p firl-ffi`
  without `dev`) and confirm `SoftwareSigner` is absent.
- Follow-up: roadmap 1.2 adds the protocol version field; until then the
  domain labels (`firl/msg/v1`, …) are the only version marker, which is fine
  because nothing has shipped.

## Affected modules, flows and docs
- Modules: `firl-types`, `firl-crypto`, `firl-ports`, `firl-prototype`; later
  `:platform-android` (Keystore signer), iPhone Secure Enclave signer.
- Flows: `docs/architecture/flows/meeting.md` (DeviceSigner step, unchanged).
- Protocol docs: `docs/protocol/wire-format.md`.
