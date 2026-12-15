# Ports

Interfaces the core uses for everything outside it. Each port has a **contract
test suite** that every adapter must pass (`docs/PLAN.md` 19.2).

| Port | Purpose | Adapters (planned) | Contract tests |
|---|---|---|---|
| `DeviceSigner` | Sign with the phone's hardware identity key (P-256, low-S raw `r ‖ s`, ADR 0019); may show a biometric prompt | **`SoftwareSigner` (implemented; feature `dev` only)**, Android Keystore/StrongBox (Kotlin), Secure Enclave (Swift) | `firl-ports/tests/device_signer_contract.rs`: signatures verify; wrong message/key fails; key compressed and stable; locked key returns `NeedsAuth` |
| `Store` | Persist the record log, sessions and settings | `firl-store-sqlcipher`, in-memory | write/read/restart; atomic batches; ordering preserved |
| `Transport` / `Inbound` (in `firl-ports` since the fast track, ADR 0033) | One request frame, one answer frame per exchange, the caller's endpoint cert first; `Inbound` answers with the caller's authenticated endpoint id | `firl-net-iroh`, `PipeTransport` over a `BytePipe` (ADR 0044), in-memory (`firl-node` tests) | delivery, peer identity, disconnect handling |
| `BytePipe` / `PipeDialer` (in `firl-ports`, roadmap 2.2, ADR 0044) | An ordered, reliable channel of chunks of at most the MTU, one per exchange; the link authenticates the peer's endpoint and times out by itself | `MemoryPipe` / `MemoryPipeNet` (implemented, tests), Bluetooth LE GATT/L2CAP (Kotlin/Swift, after spike S4) | `firl_ports::pipe_contract`: chunks whole and in order; oversize chunks refused; close seen after what was sent; sends after close fail |
| `Discovery` | Publish/look up "how to reach me" records (incl. recovery "I moved") | `firl-net-iroh` (iroh address lookup), in-memory | publish → lookup round-trip; signature checked |
| `WakeSender` (in `firl-ports`, roadmap 2.4, ADR 0046) | Ask the wake-up server to wake a peer via its sealed token; `WakeError`: `Gone` (drop the token), `Refused`, `Limited`, `Unavailable` | **`MemoryWakeSender` (implemented, tests)**, HTTP client on phones (K101) | sealed token sent unchanged; rate-limit errors surfaced (`the_memory_sender_keeps_tokens_unchanged_and_answers_as_told`) |
| `Clock` | Current time | system clock, fake clock (tests) | monotonic within a run |
| `Rng` | Randomness | OS randomness, seeded (tests) | seeded runs reproduce exactly |

Status: `DeviceSigner` implemented (roadmap 1.1); `Transport` / `Inbound` (ADR 0033) and `BytePipe` (roadmap 2.2, ADR 0044, in-memory only) and `WakeSender` (roadmap 2.4, ADR 0046, in-memory only) implemented; `Directory` implemented (roadmap 2.5, ADR 0047: in-memory and Mainline DHT); `Store` implemented (roadmap 1.7, ADR 0025: `MemoryStore`, `firl-store-sqlcipher`, contract in `firl_ports::store_contract`). The other ports: design, implemented in Phase 1 (`firl-ports`) and Phase 2 (adapters).
| `Directory` (in `firl-ports`, roadmap 2.5, ADR 0047) | A public, company-free directory of small opaque values (≤ 990 bytes) in 32-byte slots; anyone who can compute a slot can write it, so callers seal, sign and check | `MemoryDirectory` (tests), `MainlineDirectory` (`firl-net-iroh`, the Mainline DHT) | `firl_ports::directory_contract`: publish → lookup round-trip byte for byte; newer value found; empty slot gives nothing; over 990 bytes refused |
| `WakeSender` | Ask the wake-up server to wake a peer via its sealed token | HTTP client, in-memory | sealed token sent unchanged; rate-limit errors surfaced |
| `Clock` | Current time | system clock, fake clock (tests) | monotonic within a run |
| `Rng` | Randomness | OS randomness, seeded (tests) | seeded runs reproduce exactly |

