# Ports

Interfaces the core uses for everything outside it. Each port has a **contract
test suite** that every adapter must pass (`docs/PLAN.md` 19.2).

| Port | Purpose | Adapters (planned) | Contract tests |
|---|---|---|---|
| `DeviceSigner` | Sign with the phone's hardware identity key (P-256, low-S raw `r ‖ s`, ADR 0019); may show a biometric prompt | **`SoftwareSigner` (implemented; feature `dev` only)**, Android Keystore/StrongBox (Kotlin), Secure Enclave (Swift) | `firl-ports/tests/device_signer_contract.rs`: signatures verify; wrong message/key fails; key compressed and stable; locked key returns `NeedsAuth` |
| `Store` | Persist the record log, sessions and settings | `firl-store-sqlcipher`, in-memory | write/read/restart; atomic batches; ordering preserved |
| `Transport` / `Inbound` (in `firl-ports` since the fast track, ADR 0033) | One request frame, one answer frame per exchange, the caller's endpoint cert first; `Inbound` answers with the caller's authenticated endpoint id | `firl-net-iroh`, Bluetooth (Kotlin/Swift, 2.2), in-memory (`firl-node` tests) | delivery, peer identity, disconnect handling |
| `Discovery` | Publish/look up "how to reach me" records (incl. recovery "I moved") | `firl-net-iroh` (iroh address lookup), in-memory | publish → lookup round-trip; signature checked |
| `WakeSender` | Ask the wake-up server to wake a peer via its sealed token | HTTP client, in-memory | sealed token sent unchanged; rate-limit errors surfaced |
| `Clock` | Current time | system clock, fake clock (tests) | monotonic within a run |
| `Rng` | Randomness | OS randomness, seeded (tests) | seeded runs reproduce exactly |

Status: `DeviceSigner` implemented (roadmap 1.1); `Store` implemented (roadmap 1.7, ADR 0025: `MemoryStore`, `firl-store-sqlcipher`, contract in `firl_ports::store_contract`). The other ports: design, implemented in Phase 1 (`firl-ports`) and Phase 2 (adapters).
