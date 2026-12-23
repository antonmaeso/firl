# :feature-onboarding

> Set-up (which relay, then open the phone) and the welcome on a new phone.

**Consensus-critical:** no (an app module: every rule is in the Rust core)

## Purpose
One feature of the prototype app (fast track B.3): its screens and view models.

## Responsibilities
- `SetupScreen` + `SetupViewModel`: opens the phone through `PhoneSession` straight away, with the chosen relay or the build's own (ADR 0040), showing only "firl" and a progress circle. If opening fails it says why, with **Try again** and **Use another relay**; the relay field (http/https) shows only then, or when the build has no relay. Then says where to go (`afterSetup`, `AfterSetup`): the welcome on a new phone nobody knows until it was done or skipped, the Recover screen when a recovery needs its words again, else the chats.
- `WelcomeScreen` + `WelcomeViewModel` (roadmap 3.2, screen 1, ADR 0062): a name and photo (kept in `Settings.ownName` and `Settings.ownPhoto`, picked with `PhotoPicker`; sent only to each person met, ADR 0065; `PhoneSession.profileChanged` is called when they change) or **Skip**; then how recovery works, **Set up recovery** or **Later**; and "Lost your phone? Your recovery friends bring you back" (ADR 0063) or "Recover with your 24 words". The words and Recover screens are `:feature-recovery`'s; `:app` moves between them.

**Not responsible for:**
- Other features (navigation between them is `:app`'s).
- Any rule: the core decides.
- The welcome offers "Lost your phone? Your recovery friends bring you back" (ADR 0063) and "Recover with your words and friends" (ADR 0069).

## Public API
`SetupScreen(model, onReady: (AfterSetup) -> Unit)`, `SetupViewModel(session, settings)`, `afterSetup(recovery, welcomed)`; `WelcomeScreen(model, onWords, onRecover, onDone)`, `WelcomeViewModel(settings)`.

## Commands / events
Command: open the phone. Query: `Messenger.recovery()` (where to go next).

## Ports
- **Uses:** `Messenger` (`:domain`), `Settings` (`:platform-api`).
- **Implements:** none.

## Depends on / used by
- **Depends on:** `:domain`, `:designsystem`, `:platform-api` (external: Compose, lifecycle).
- **Used by:** `:app`.

## Invariants & security guarantees
- A relay without `http://`/`https://` is refused before anything opens (`aRelayWithoutSchemeIsRefused`).
- The opening screen doesn't show the relay when there is one to use (`startingNeverShowsTheRelay`, `aFailedStartAsksForTheRelayOnlyOnRequest`).
- The welcome shows once, only on a phone nobody knows (`aNewPhoneGoesToTheWelcome`, `wherePhonesGoOnceOpen`); the name never leaves the phone (`theNameIsKeptOnThisPhone`).
- No Android imports, no other feature (`:architecture-tests`).

## Errors
Errors are shown with `forPeople()`; nothing is thrown to the screen.

## Testing
- `src/test`: `SetupViewModelTest`, `WelcomeViewModelTest` against `FakeMessenger` (`:testing`).
- Run: `cd app && ./gradlew :feature-onboarding:test`.

## Related flows & ADRs
- Flows: `docs/architecture/flows/meeting.md`, `send-message.md`, `onboarding.md`.
- ADRs: 0063, 0033, 0035, 0036, 0062.
