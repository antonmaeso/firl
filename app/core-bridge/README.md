# :core-bridge

> The generated Kotlin bindings of `firl-ffi`, and the core's events as a Flow.

**Consensus-critical:** no (an app module: every rule is in the Rust core)

## Purpose
The core is Rust; UniFFI writes the Kotlin that calls it (ADR 0035). This module compiles against those bindings (generated, not committed) and turns the core's listener into a `SharedFlow`, so the rest of the app never sees callbacks or threads of the core.

## Responsibilities
- Builds the release core's bindings (`core/target/kotlin-release`, written by `scripts/build-android.sh`) into a jar that it and `:domain` compile against (`compileOnly`, not passed on) and `:domain`'s tests run with (`releaseBindingsElements`). Not in its own jar: each flavour of `:app` packages the set of its core (ADR 0070).
- `CoreEvents`: starts the core's background work and buffers its events.

**Not responsible for:**
- Mapping to app models (`:domain`).
- Building the native library (`scripts/build-android.sh`).

## Public API
- `uniffi.firl_ffi.*` of the release core, for compiling: `FirlNode`, `FirlNodeInterface`, `Event`, `FirlException`, records (see `core/crates/firl-ffi/README.md`). No dev-only item.
- `CoreEvents(node).start()`, `events: SharedFlow<Event>`.

## Commands / events
Passes on all of the core's events unchanged: `ContactAdded`, `MetAgain`, `ContactRenamed`, `ContactRemoved`, `ChatAdded`, `ChatChanged`, `MessageReceived` (see `core/crates/firl-ffi/README.md`). Never log them: their `toString()` shows message text. Nothing in the app may log (`appCodeLogsNothing`, `:architecture-tests`).

## Ports
- **Uses:** none (calls the core through JNA).
- **Implements:** none.

## Depends on / used by
- **Depends on:** none (external: kotlinx-coroutines; JNA at compile time only, the app packages JNA's Android build).
- **Used by:** `:domain`, `:app` (each flavour's wiring).

## Invariants & security guarantees
- No Android imports (`:architecture-tests`), so it can serve an iPhone build later.
- 🔒 Built against the release core's bindings: code here or in `:domain` that calls a dev-only item doesn't compile (ADR 0070).
- The listener returns at once: events are buffered (256); if a collector falls far behind, the oldest are dropped, and every event names the chat to read again.

## Errors
None of its own; the bindings throw `FirlException`.

## Testing
- `src/test`: `CoreEventsTest` opens two real phones on this computer (the dev desktop library, with the dev bindings `core/target/kotlin` compiled into the tests), meets them and sees `ContactAdded` arrive through the Flow. Needs `scripts/build-android.sh` first.
- Run: `cd app && ./gradlew :core-bridge:test`.

## Related flows & ADRs
- Flows: `docs/architecture/flows/meeting.md`, `send-message.md`.
- ADRs: 0033, 0035, 0036, 0070.
