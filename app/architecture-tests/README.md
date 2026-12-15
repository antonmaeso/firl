# :architecture-tests

> Checks the Android module rules of PLAN.md 17.5 and 17.6.

**Consensus-critical:** no (an app module: every rule is in the Rust core)

## Purpose
The rules between modules must hold without anyone remembering them.

## Responsibilities
- No `android.*` outside `:platform-android` and `:app`.
- Features don't import each other or `:platform-android`.
- Only `:core-bridge`, `:domain` and `:app` see the generated bindings.
- Gradle dependencies follow the table of PLAN.md 17.5.
- `:testing` is only a test dependency.
- 🔒 The app's code logs nothing: no `println`/`print`, `System.out`/`err`, `printStackTrace`, `Log.*`, and no logging library (`appCodeLogsNothing`; the rule's own check: `theLoggingRuleSeesLogging`). Tests may print (ADR 0070).

**Not responsible for:**
- Rust crate rules: `scripts/check-deps.py`.

## Public API
None (tests only).

## Commands / events
None.

## Ports
- **Uses:** none.
- **Implements:** none.

## Depends on / used by
- **Depends on:** none (external: Konsist, JUnit 5).
- **Used by:** CI and `./gradlew konsistTest`.

## Invariants & security guarantees
- Each rule above is a test in `ModuleRulesTest`.

## Errors
None.

## Testing
- Run: `cd app && ./gradlew konsistTest`.

## Related flows & ADRs
- ADRs: 0036, 0070.
