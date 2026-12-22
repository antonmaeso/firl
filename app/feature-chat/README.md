# :feature-chat

> The chats list and one chat.

**Consensus-critical:** no (an app module: every rule is in the Rust core)

## Purpose
One feature of the prototype app (fast track B.3): its screens and view models.

## Responsibilities
- `ChatsScreen` + `ChatsViewModel`: chats, the latest first, with their last message, time and unread count; "You are …" with the welcome's name (`Settings.ownName`, else the core's) and the contact count, buttons to meet and start a chat, what to do before meeting anyone; when this phone's clock seems behind, says so and how to fix it (K120); reads again on every change.
- `ChatScreen` + `ChatViewModel`: messages oldest first with their times and, for one's own, whose phones have them, under a heading per day, with notes of who started the chat, came and left (locked ones say so), sending; one's own bubbles coloured by how far they got (gold until another phone has it, gold edge while only some have, red edge if not sent, ADR 0042; "Waiting with a friend" with the gold edge once friends keep it for everyone, ADR 0043); tapping one's own lists who has it and who not yet, and takes back one not sent; marks them read while the chat is on the screen; reads again when this chat changes. A chat still waiting to be made (ADR 0064) shows why, with Cancel (or Remove, when it can't be made), and moves on to the chat once made (`onMade`); the list says "Waiting for their phones…".

**Not responsible for:**
- Other features (navigation between them is `:app`'s).
- Any rule: the core decides.

## Public API
`ChatsScreen(model, onOpen, onMeet, onNewGroup)`, `ChatScreen(model, onBack, onMade, onDetails)`, `ChatsViewModel(messenger, ownName)`, `ChatViewModel(messenger, chatId)`.

## Commands / events
Commands: send, mark read, discard unsent. Listens to every `Change`.

## Ports
- **Uses:** `Messenger` (`:domain`).
- **Implements:** none.

## Depends on / used by
- **Depends on:** `:domain`, `:designsystem`, `:platform-api` (external: Compose, lifecycle).
- **Used by:** `:app`.

## Invariants & security guarantees
- A failed send keeps the draft (`aFailedSendKeepsTheDraft`); one that can't go yet is shown and can be taken back (`aMessageThatCantGoYetIsShownAndCanBeTakenBack`).
- Only one's own messages open, and never say who read them (`onlyOwnMessagesOpen`, `tappingAMessageSaysWhoHasIt`, `aMessageWaitingWithAFriendSaysSo`).
- Only what is on the screen counts as read (`onlyWhatIsOnTheScreenCountsAsRead`).
- Only this chat's changes make it read again (`onlyThisChatsChangesAreRead`).
- No Android imports, no other feature (`:architecture-tests`).

## Errors
Errors are shown with `forPeople()`; nothing is thrown to the screen.

## Testing
- `src/test`: `ChatViewModelsTest` against `FakeMessenger` (`:testing`); waiting chats (shown, made, cancelled, refused); the field stops at `MAX_MESSAGE_LENGTH` (1,500) or after `MAX_MESSAGE_WORDS` (150) words (K63); the clock warning (K120); `ChatItemsTest`: days, titles, delivery, notes, colours and what a tap shows.
- Run: `cd app && ./gradlew :feature-chat:test`.

## Related flows & ADRs
- Flows: `docs/architecture/flows/meeting.md`, `send-message.md`, `friend-mailbox.md`.
- ADRs: 0033, 0035, 0036, 0042, 0043.
