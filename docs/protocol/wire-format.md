# Wire format

**Status:** draft. Finalised in Phase 1 (`firl-protocol`).

- **Encoding:** a compact, deterministic binary encoding (postcard in the prototype; to be confirmed in Phase 1 with an ADR). The bytes that are signed must be canonical.
- **Domain separation:** every signature covers a fixed label first, e.g. `firl/metcert/v1`, `firl/msg/v1`, so a signature for one record type can never be reused as another.
- **Versioning:** every record and handshake carries a protocol version. Apps support the current and previous version. Consensus-critical behaviour changes need a new version and only activate when all members of a group support it.
- **Signatures:** ECDSA P-256 over SHA-256 of the signed bytes, from the hardware key (ADR 0002). Encoding (ADR 0019, `firl-crypto`):
  - public keys: SEC1 **compressed**, 33 bytes (`02`/`03` + x); only standard SEC1 is accepted when parsing;
  - signatures: raw **`r ‖ s`**, 64 bytes, **low S only** (high-S twins are rejected);
  - in postcard both are a length-prefixed byte string (1-byte length + 33 / 64 bytes).
  The prototype uses this too (via `DeviceSigner`).
