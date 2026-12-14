# :feature-contacts

> Everyone this phone's owner has met.

**Consensus-critical:** no (an app module: every rule is in the Rust core)

## Purpose
The People tab. Details of a friend and unfriending come with Phase 3.

## Responsibilities
- `PeopleScreen` + `PeopleViewModel`: contacts by name, with how many chats they share now; reads again on every change.

**Not responsible for:**
- Meeting (`:feature-meet`), moving between screens (`:app`).
- Any rule: the core decides who is a contact.

## Public API
`PeopleScreen(model, onMeet)`, `PeopleViewModel(messenger)`, `PeopleState`, `Friend`.

## Commands / events
No commands. Listens to every `Change`.

## Ports
- **Uses:** `Messenger` (`:domain`).
- **Implements:** none.

## Depends on / used by
- **Depends on:** `:domain`, `:designsystem`, `:platform-api` (external: Compose, lifecycle).
- **Used by:** `:app`.

## Invariants & security guarantees
- Only people the core calls contacts are listed (`everyoneMetByNameWithSharedChats`).
- No Android imports, no other feature (`:architecture-tests`).

## Errors
Errors are shown with `forPeople()`; what was read before stays.

## Testing
- `src/test`: `PeopleViewModelTest` against `FakeMessenger` (`:testing`).
- Run: `cd app && ./gradlew :feature-contacts:test`.

## Related flows & ADRs
- Flows: `docs/architecture/flows/meeting.md`.
- ADRs: 0035, 0036.
