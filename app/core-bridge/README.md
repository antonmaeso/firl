# :core-bridge

> The generated Kotlin bindings of `firl-ffi`, and the core's events as a Flow.

**Consensus-critical:** no (an app module: every rule is in the Rust core)

## Purpose
The core is Rust; UniFFI writes the Kotlin that calls it (ADR 0035). This module holds those bindings (generated, not committed) and turns the core's listener into a `SharedFlow`, so the rest of the app never sees callbacks or threads of the core.

## Responsibilities
- Compiles the bindings that `scripts/build-android.sh` writes into `core/target/kotlin`.
- `CoreEvents`: starts the core's background work and buffers its events.

**Not responsible for:**
- Mapping to app models (`:domain`).
- Building the native library (`scripts/build-android.sh`).

## Public API
- `uniffi.firl_ffi.*`: `FirlNode`, `FirlNodeInterface`, `Event`, `FirlException`, records (see `core/crates/firl-ffi/README.md`).
- `CoreEvents(node).start()`, `events: SharedFlow<Event>`.

## Commands / events
Passes on all of the core's events unchanged: `ContactAdded`, `MetAgain`, `ContactRenamed`, `ContactRemoved`, `ChatAdded`, `ChatChanged`, `MessageReceived` (see `core/crates/firl-ffi/README.md`). Never log them: their `toString()` shows message text (K60).

## Ports
- **Uses:** none (calls the core through JNA).
- **Implements:** none.

## Depends on / used by
- **Depends on:** none (external: kotlinx-coroutines; JNA at compile time only, the app packages JNA's Android build).
- **Used by:** `:domain`, `:app` (dev wiring).

## Invariants & security guarantees
- No Android imports (`:architecture-tests`), so it can serve an iPhone build later.
- The listener returns at once: events are buffered (256); if a collector falls far behind, the oldest are dropped, and every event names the chat to read again.

## Errors
None of its own; the bindings throw `FirlException`.

## Testing
- `src/test`: `CoreEventsTest` opens two real phones on this computer (desktop library), meets them and sees `ContactAdded` arrive through the Flow. Needs `scripts/build-android.sh` (or `scripts/test-ffi.sh`) first.
- Run: `cd app && ./gradlew :core-bridge:test`.

## Related flows & ADRs
- Flows: `docs/architecture/flows/meeting.md`, `send-message.md`.
- ADRs: 0033, 0035, 0036.
