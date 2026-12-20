# ADR 0035: The Kotlin app calls the core through one small UniFFI object

- **Status:** accepted (fast track B.2, ROADMAP §1a; reviewed at 1.12 on 2026-12-14: `core/crates/firl-ffi/README.md`, "Review (1.12)")
- **Date:** 2026-12-13
- **Consensus-critical:** no

## Context
The Android prototype needs to open a phone, meet, chat and hear about new
messages. PLAN.md already chose UniFFI and "commands in, events out"
(§17.1). Open: the shape of the API, which threads do the work, and how to
keep dev-only parts out of a release library.

## Decision
1. One object, `FirlNode`, with queries, `suspend` commands and one
   `EventListener`. Ids are hex text; records are plain data.
2. What counts as news is decided in `firl_node::watch` (pure, tested without
   UniFFI). It starts from what the phone already holds, so opening the app
   doesn't announce old messages.
3. The library has its own threads. Commands run there to the end: closing a
   screen can't stop a send halfway.
4. Opening a phone with software keys and pasted codes is behind `dev`.
   Without it, the library has no way to open a phone until the hardware-key
   constructor exists (Phase 3).
5. `firl-ffi` doesn't use the workspace lints, which forbid `unsafe`:
   UniFFI's generated code needs it. No hand-written `unsafe`.
6. Bindings are generated at build time, not committed.

## Alternatives considered
- **Kotlin polls for changes:** simpler here, but every screen would have to
  work out what's new.
- **UniFFI's own tokio support:** it runs everything on one thread, and
  cancelling a coroutine drops the command midway.

## Consequences
- Good: the app needs no knowledge of keys, records or sync; the same Kotlin
  is tested on a computer, also through a real relay.
- Bad / costs: changes are noticed by looking twice a second, and network
  work runs every 2 s: fine for the prototype, not for battery life (K39;
  replaced by waking on change, ADR 0090).
- Follow-up: review the whole API at 1.12 (done: K60–K63 came of it).

## Affected modules, flows and docs
- Modules: `firl-ffi` (new), `firl-node` (`watch`).
- Docs: `docs/architecture/overview.md`, `docs/running.md`, `docs/testing.md`.
