# Wire format

**Status:** draft. Finalised in Phase 1 (`firl-protocol`).

- **Encoding:** a compact, deterministic binary encoding (postcard in the prototype; to be confirmed in Phase 1 with an ADR). The bytes that are signed must be canonical.
- **Domain separation:** every signature covers a fixed label first, e.g. `firl/metcert/v1`, `firl/msg/v1`, so a signature for one record type can never be reused as another.
- **Versioning:** every record and handshake carries a protocol version. Apps support the current and previous version. Consensus-critical behaviour changes need a new version and only activate when all members of a group support it.
- **Signatures:** P-256 ECDSA from the hardware key (ADR 0002). The prototype still uses Ed25519.
