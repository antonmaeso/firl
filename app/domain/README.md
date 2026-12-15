# :domain

> Plain-Kotlin models and the app's one way into the core: `Messenger`.

**Consensus-critical:** no (an app module: every rule is in the Rust core)

## Purpose
Screens shouldn't know about UniFFI records, hex ids or JNA. This module gives them plain data classes, one interface for an opened phone, and readable problems.

## Responsibilities
- `Meeting` (who, the four `Emoji`, `MeetingState`; `toString()` leaves out the emoji), `Person`, `Chat`, `Message` (with `Delivery`: who has it, who not yet; and `Unsent`: queued or refused), `Change`, `FirlProblem`; recovery: `RecoveryStatus` (`RecoveryState`: `NotSetUp`, `SetUp`, `Recovering(needsWords)`; `canRecover`, `hasDirectory`), `RecoveryWords` (`toString()` leaves the words out), `WordsCheck`.
- `Messenger`: queries and commands of one phone; `FirlMessenger` implements it over the core.
- `PhoneSession`: opens the phone once per run through a `PhoneOpener` the app provides.
- `FirlMessenger(node, directory)` starts the directory (ADR 0047) when the phone opens: the Mainline DHT through its usual bootstrap nodes (K142); if it can't, the phone still works and `recovery().hasDirectory` says so.
- `forPeople()`: a short text for an error.

**Not responsible for:**
- Opening a phone with keys (the app's variant: dev = software keys).
- Any rule: the core decides.

## Public API
- `Messenger`: `me`, `contacts`, `renameContact`, `removeContact`, `chats`, `chat`, `messages`, `notes`, `createChat`, `addMember`, `leaveChat`, `markRead`, `send` (returns at once; the core keeps and sends it, ADR 0042), `discardUnsent`, `catchUp`, `touchOffer`, `touched`, `meeting`, `confirmMeeting`, `cancelMeeting` (meeting by touch, ADR 0045), `meetCode`, `whoseCode`, `meet` (dev, by code), `recovery`, `setUpRecovery`, `checkRecoveryWords`, `recover` (ADR 0062), `changes`.
- `PhoneSession(opener)`: `open(relayUrl)`, `defaultRelay`, `messenger`, `require()`; `relayProblem(url)`.
- `FirlProblem(kind, reason)`.

- `Announcer`: `tell(show)` (messages to notify about: each chat's latest, at most once a second, never the chat on the screen: `AnnouncerTest`), `opened`, `closed`; `News`.

## Commands / events
Commands: create chat, send, meet by touch (confirm, cancel), meet by code (dev), set up recovery words, recover. Events: `Change` (from the core's events, `MeetingChanged` included).

## Ports
- **Uses:** the core through `:core-bridge`.
- **Implements:** none.

## Depends on / used by
- **Depends on:** `:core-bridge` (external: kotlinx-coroutines).
- **Used by:** the feature modules, `:app`, `:testing`.

## Invariants & security guarantees
- No Android imports (`:architecture-tests`).
- Every core error becomes a `FirlProblem`; nothing else escapes a command (`coreErrorsBecomeProblems`).
- The phone is opened once per run (`thePhoneIsOpenedOnce`).
- Meeting by touch uses calls present in every build; meeting by code uses the dev library's calls (K61). A release build can't finish a meeting until key attestation arrives (Phase 3).

## Errors
`FirlProblem.Kind`: `CANNOT_START`, `NOT_FOUND`, `NOT_ALLOWED` (group rules), `MEETING_FAILED`, `CATCHING_UP` (try again soon), `RECOVERY_FAILED` (a typo in the words, not a new phone, set up already, no directory; `forPeople()` says which), `FAILED`. `reason` is for developers; show `forPeople()`.

## Testing
- `src/test`: `FirlMessengerTest` (mapping incl. delivery by name and unsent states, meetings by touch, recovery and the directory, errors, events, against a fake core; 🔒 `RecoveryWords.toString()` hides the words), `PhoneSessionTest`.
- Run: `cd app && ./gradlew :domain:test`.

## Related flows & ADRs
- Flows: `docs/architecture/flows/meeting.md`, `send-message.md`, `onboarding.md`, `recovery-qr.md`.
- ADRs: 0033, 0035, 0036, 0041, 0045, 0047, 0062.
