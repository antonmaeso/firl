# :feature-onboarding

> Set-up: which relay to use, then open the phone.

**Consensus-critical:** no (an app module: every rule is in the Rust core)

## Purpose
One feature of the prototype app (fast track B.3): its screens and view models.

## Responsibilities
- `SetupScreen` + `SetupViewModel`: relay field (http/https), opens through `PhoneSession`. Opens straight away with the chosen relay or the build's own (ADR 0040); asks only when there is neither or opening failed.

**Not responsible for:**
- Other features (navigation between them is `:app`'s).
- Any rule: the core decides.

## Public API
`SetupScreen(model, onReady)`, `SetupViewModel(session, settings)`.

## Commands / events
Command: open the phone.

## Ports
- **Uses:** `Messenger` (`:domain`), `Settings` (`:platform-api`).
- **Implements:** none.

## Depends on / used by
- **Depends on:** `:domain`, `:designsystem`, `:platform-api` (external: Compose, lifecycle).
- **Used by:** `:app`.

## Invariants & security guarantees
- A relay without `http://`/`https://` is refused before anything opens (`aRelayWithoutSchemeIsRefused`).
- No Android imports, no other feature (`:architecture-tests`).

## Errors
Errors are shown with `forPeople()`; nothing is thrown to the screen.

## Testing
- `src/test`: ``SetupViewModelTest`` against `FakeMessenger` (`:testing`).
- Run: `cd app && ./gradlew :feature-onboarding:test`.

## Related flows & ADRs
- Flows: `docs/architecture/flows/meeting.md`, `send-message.md`.
- ADRs: 0033, 0035, 0036.
