# :feature-contacts

> Everyone this phone's owner has met, and removing them.

**Consensus-critical:** no (an app module: every rule is in the Rust core)

## Purpose
The People tab, and one contact's screen, where they can be removed.

## Responsibilities
- `PeopleScreen` + `PeopleViewModel`: contacts by name, with how many chats they share now; reads again on every change.
- `PersonScreen` + `PersonViewModel`: one contact, your name for them (this phone only), the chats shared with them, and removing them after a question that says which chats are left. Closes when either side ended it.
- **Mail while a phone is off** on a contact's screen (ADR 0043): ask them to hold this phone's mail, see where that stands, stop; read and answer their question, in a dialog that says what holding means; stop holding. The People list says who asks.

**Not responsible for:**
- Meeting (`:feature-meet`), moving between screens (`:app`).
- Any rule: the core decides who is a contact.
- On a contact's screen: "Vouch: this is the new phone of…" (Three Amigos, ADR 0063): choose whose new phone it is; the core refuses unless that contact chose this phone's owner as a recovery friend.

## Public API
`PeopleScreen(model, onMeet, onOpen)`, `PeopleViewModel(messenger)`, `PeopleState`, `Friend`, `PersonScreen(model, onBack, onOpenChat)`, `PersonViewModel(messenger, personId)`, `PersonState`.

## Commands / events
`renameContact`, `removeContact`, `askToHold`, `stopAsking`, `answerHold`, `stopHolding`. Listens to every `Change`.

## Ports
- **Uses:** `Messenger` (`:domain`).
- **Implements:** none.

## Depends on / used by
- **Depends on:** `:domain`, `:designsystem`, `:platform-api` (external: Compose, lifecycle).
- **Used by:** `:app`.

## Invariants & security guarantees
- Only people the core calls contacts are listed (`everyoneMetByNameWithSharedChats`).
- 🔒 Nobody is removed without confirming (`nothingIsRemovedWithoutConfirming`).
- 🔒 A contact's mail is held only after the owner opened the question and said yes (`holdingTheirMailNeedsAReadQuestionAndAYes`).
- No Android imports, no other feature (`:architecture-tests`).

## Errors
Errors are shown with `forPeople()`; what was read before stays.

## Testing
- `src/test`: `PeopleViewModelTest`, `PersonViewModelTest` against `FakeMessenger` (`:testing`).
- Run: `cd app && ./gradlew :feature-contacts:test`.
- `PersonViewModelTest`: vouching names whose phone it is; a refusal is shown.

## Related flows & ADRs
- Flows: `docs/architecture/flows/friend-mailbox.md`, `meeting.md`, `group-membership-change.md`.
- ADRs: 0043, 0063, 0005, 0035, 0036, 0039.
