# :feature-settings

> About this phone's owner, and the settings there are so far.

**Consensus-critical:** no (an app module: every rule is in the Rust core)

## Purpose
The You tab. Recovery words, notifications and deleting the identity come with Phase 3.

## Responsibilities
- `YouScreen` + `YouViewModel`: the name others see, how many people were met, **Security → Your key** (where the identity key lives and whether its attestation passes the release check, or why not; ADR 0060), and the relay, which can be changed (empty: the build's own, ADR 0040); reads again on every change. **Look**: System (default), Light or Dark, saved at once and kept across restarts.

**Not responsible for:**
- Opening the phone with the relay (`:feature-onboarding`), restarting the app (`:app`).
- Meeting, the list of people, moving between screens (`:app`).

## Public API
`YouScreen(model, onMeet, onPeople, onRestart)`, `YouViewModel(messenger, session, settings)` (`chooseAppearance(choice)`), `YouState`.

## Commands / events
No commands. Listens to every `Change`.

## Ports
- **Uses:** `Messenger`, `PhoneSession` (`:domain`), `Settings` (`:platform-api`).
- **Implements:** none.

## Depends on / used by
- **Depends on:** `:domain`, `:designsystem`, `:platform-api` (external: Compose, lifecycle).
- **Used by:** `:app`.

## Invariants & security guarantees
- Says where the key lives and whether it would pass the release check, so testers see it on real phones (`showsWhereTheKeyLivesAndWhyItIsNotChecked`).
- Never shows a key, only the short name made from its first bytes.
- No Android imports, no other feature (`:architecture-tests`).

## Errors
Errors are shown with `forPeople()`; what was read before stays.

## Testing
- `src/test`: `YouViewModelTest` against `FakeMessenger` (`:testing`).
- Run: `cd app && ./gradlew :feature-settings:test`.

## Related flows & ADRs
- Flows: `docs/architecture/flows/meeting.md`.
- ADRs: 0033, 0036, 0040, 0060.
