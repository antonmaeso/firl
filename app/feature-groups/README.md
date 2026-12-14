# :feature-groups

> Starting a chat, and who is in it: adding someone, leaving.

**Consensus-critical:** no (an app module: every rule is in the Rust core)

## Purpose
One feature of the prototype app (fast track B.3): its screens and view models.

## Responsibilities
- `NewGroupScreen` + `NewGroupViewModel`: choose contacts and a name (none: each phone shows its own names for the others); the core refuses a group whose members haven't all met, and the reason is shown.
- `ChatDetailsScreen` + `ChatDetailsViewModel`: the members, adding a contact, leaving after a question.

**Not responsible for:**
- Other features (navigation between them is `:app`'s).
- Any rule: the core decides.

## Public API
`NewGroupScreen(model, onBack, onCreated)`, `NewGroupViewModel(messenger)`, `ChatDetailsScreen(model, onBack)`, `ChatDetailsViewModel(messenger, chatId)`, `ChatDetailsState`.

## Commands / events
Commands: create chat, add member, leave chat. Listens to every `Change`.

## Ports
- **Uses:** `Messenger` (`:domain`).
- **Implements:** none.

## Depends on / used by
- **Depends on:** `:domain`, `:designsystem`, `:platform-api` (external: Compose, lifecycle).
- **Used by:** `:app`.

## Invariants & security guarantees
- The all-pairs rule is the core's; a refusal is shown, no chat appears (`aRefusalIsShown`, `aRefusalSaysWhy`).
- Nobody leaves without confirming (`leavingIsConfirmedFirst`).
- No Android imports, no other feature (`:architecture-tests`).
- 🔒 This phone's names for people are never sent as a chat's name (`aChatWithoutANameIsNamedAfterThePeople`).

## Errors
Errors are shown with `forPeople()`; nothing is thrown to the screen.

## Testing
- `src/test`: `NewGroupViewModelTest`, `ChatDetailsViewModelTest` against `FakeMessenger` (`:testing`).
- Run: `cd app && ./gradlew :feature-groups:test`.

## Related flows & ADRs
- Flows: `docs/architecture/flows/meeting.md`, `send-message.md`, `group-membership-change.md`.
- ADRs: 0033, 0035, 0036.
