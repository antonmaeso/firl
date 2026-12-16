# Architecture overview

firl is a Rust core shared by thin apps (Android first, iPhone later). This
page is the map; the reasoning is in `docs/PLAN.md` section 17 and the ADRs.

## Principles
1. **Ports and adapters**: the core defines interfaces (ports); swappable adapters implement them.
2. **Sans-IO engine**: rules, sync, handshake and recovery are pure state machines.
3. **Dependencies point inward only**: enforced by `scripts/check-deps` using `allowed-deps.json`.
4. **Policies are plug-ins**: each rule set implements one `Policy` interface (ADR 0014).
5. **Event sourcing**: the ordered log of signed records is the source of truth (ADR 0015).
6. **Commands in, events out**: apps never reach into core internals.

## Layers

```
App (Android / iPhone)
  feature modules → :domain → :core-bridge        platform adapters (keys, BLE, camera, push)
        │ commands ↓  events ↑  queries (UniFFI)
Rust core
  firl-ffi → firl-node (orchestrator) → firl-meet (meeting handshake, ADR 0045)
                                      → firl-attest (key attestation check, ADR 0060)
  adapters:   firl-store-sqlcipher, firl-net-iroh
  engine:     firl-engine (sync, handshake, sessions, recovery)   ← sans-IO
  rules:      firl-rules (policy engine + policies, group state)
  foundation: firl-protocol, firl-crypto, firl-types
  ports:      firl-ports (DeviceSigner, Store, Transport, BytePipe, Directory, Clock, Rng, WakeSender)

Servers (no phone runs them)
  firl-wake-server (stateless wake-up server) → firl-wake (sealed tokens; also used by firl-node)
```

## Module map

| Module | Status | Consensus-critical | Purpose |
|---|---|---|---|
| `firl-prototype` | existing | no | Phase-0 reference prototype of the rules + simulator |
| `firl-types` | existing (keys, signatures) | yes | ids, public keys, time, errors |
| `firl-crypto` | existing (P-256 verify, parsing) | yes | P-256 verify, hashing, Noise wrapper |
| `firl-protocol` | existing (versions, frames, signing bytes, records) | yes | wire encoding, protocol versions, signed records |
| `firl-ports` | existing (`DeviceSigner`, `Store`, `Transport`/`Inbound`, `BytePipe` with framing, ADR 0044; `Directory`, ADR 0047; `WakeSender`, ADR 0046) | no | port traits + in-memory adapters |
| `firl-rules` | existing (group log, deterministic order and replay, meet and guardian policies) | yes | policy engine, policies, group state |
| `firl-engine` | existing (encryption sessions: Olm, Megolm, rotation; sync planner) | yes | sync, handshake, sessions (vodozemac), recovery |
| `firl-store-sqlcipher` | existing (SQLCipher database, key from the app) | no | `Store` adapter |
| `firl-net-iroh` | existing (`Transport` over iroh QUIC, own relay only; fast track A.3; `Directory` over the Mainline DHT, roadmap 2.5) | no | `Transport` + `Directory` adapters |
| `firl-meet` | existing (meeting handshake: NFC touch with key commitment, Noise XX, emoji; roadmap 2.3, ADR 0045) | no | sans-IO meeting state machines, `Card`, emoji |
| `firl-attest` | existing (Android Key Attestation chains, Google roots by default; roadmap 3.1, ADR 0060) | no | sans-IO check that a key lives in secure hardware, made by the same app |
| `firl-node` | existing (one phone's state, sync over a `Transport`, meeting by touch and dev meeting by code; fast track A.2; recovery with the words and recovery discovery, roadmap 2.5) | no | orchestrator, commands/events/queries |
| `firl-rules` | existing (group log, deterministic order and replay, meet and guardian policies) | yes | policy engine, policies, group state |
| `firl-engine` | existing (encryption sessions: Olm, Megolm, rotation; sync planner) | yes | sync, handshake, sessions (vodozemac), recovery |
| `firl-store-sqlcipher` | existing (SQLCipher database, key from the app) | no | `Store` adapter |
| `firl-ffi` | existing (prototype API, ADR 0035; fast track B.2) | no | UniFFI facade |
| `firl-sim` | planned | no | simulator for tests |
| `firl-cli` | existing (dev-only `firl` binary: meet by pasted code, groups, chat; fast track A.4; recovery set-up, restore, `find`, roadmap 2.5) | no | terminal client |
| `firl-fuzz` (`core/fuzz`) | existing (roadmap 1.11; own workspace, never shipped) | no | fuzz targets for every decoder |
| `firl-wake` | existing (roadmap 2.4, ADR 0046) | no | sealed wake-up tokens: a push address sealed to the server's key (HPKE) |
| `firl-wake-server` | existing (roadmap 2.4, ADR 0046; binary) | no | stateless wake-up server: opens tokens in memory, UnifiedPush and FCM senders, in-memory rate limit, no logs, no storage |

Android modules (`app/`, `docs/PLAN.md` 17.5; a dev and a release flavour, ADR 0036, 0070):

| Module | Status | Job |
|---|---|---|
| `:core-bridge` | existing | compiles against the release core's UniFFI bindings (ADR 0070); the core's events as a Flow |
| `:domain` | existing | plain models, `Messenger`, `PhoneSession` |
| `:platform-api` | existing (`QrScanner`, `Settings`, `AppFolder`, `PhoneTouch`, `Notifier`; `DeviceSigner`, `DbKeyProvider`, `KeyUnlock`, ADR 0060) | interfaces to the phone |
| `:platform-android` | existing (Keystore identity key and storage key, unlock prompt, ADR 0060) | their Android implementations |
| `:designsystem` | existing | theme, QR code, error line |
| `:feature-onboarding`, `:feature-meet`, `:feature-chat`, `:feature-groups`, `:feature-contacts`, `:feature-settings` | existing (B.3) | screens + view models |
| `:feature-guardian`, `:feature-recovery` | planned | |
| `:app` | existing (flavours `dev` and `hardware`, the release one: ADR 0070) | Koin wiring, navigation, the core for phones |
| `:testing`, `:architecture-tests` | existing | test helpers; Konsist module rules |

## Consensus-critical vs local
Consensus-critical modules must behave identically on every phone. Changes need
a protocol version, an ADR, property tests and user approval. Local modules can
be swapped freely if their port contract tests pass.

## Where things are documented
- Each module: its `README.md`
- Generated dependency graph: `dependencies.md`
- Ports and their contracts: `ports.md`
- How modules work together: `flows/`
- Wire format and records: `../protocol/`
- Decisions: `../adr/`
