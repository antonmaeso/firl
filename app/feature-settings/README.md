# :feature-settings

> About this phone's owner, and the settings there are so far.

**Consensus-critical:** no (an app module: every rule is in the Rust core)

## Purpose
The You tab. Recovery words, notifications and deleting the identity come with Phase 3.

## Responsibilities
- `YouScreen` + `YouViewModel`: the name others see, how many people were met, and the dev build's relay; reads again on every change.

**Not responsible for:**
- Changing the relay: it is typed at set-up (`:feature-onboarding`).
- Meeting, the list of people, moving between screens (`:app`).

## Public API
`YouScreen(model, onMeet, onPeople)`, `YouViewModel(messenger, settings)`, `YouState`.

## Commands / events
No commands. Listens to every `Change`.

## Ports
- **Uses:** `Messenger` (`:domain`), `Settings` (`:platform-api`).
- **Implements:** none.

## Depends on / used by
- **Depends on:** `:domain`, `:designsystem`, `:platform-api` (external: Compose, lifecycle).
- **Used by:** `:app`.

## Invariants & security guarantees
- Says that the dev build's keys are test keys.
- Never shows a key, only the short name made from its first bytes.
- No Android imports, no other feature (`:architecture-tests`).

## Errors
Errors are shown with `forPeople()`; what was read before stays.

## Testing
- `src/test`: `YouViewModelTest` against `FakeMessenger` (`:testing`).
- Run: `cd app && ./gradlew :feature-settings:test`.

## Related flows & ADRs
- Flows: `docs/architecture/flows/meeting.md`.
- ADRs: 0033, 0036.
