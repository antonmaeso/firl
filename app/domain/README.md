# :domain

> Plain-Kotlin models and the app's one way into the core: `Messenger`.

**Consensus-critical:** no (an app module: every rule is in the Rust core)

## Purpose
Screens shouldn't know about UniFFI records, hex ids or JNA. This module gives them plain data classes, one interface for an opened phone, and readable problems.

## Responsibilities
- `Meeting` (who, the four `Emoji`, `MeetingState`; `toString()` leaves out the emoji), `Person`, `Chat`, `Message` (with `Delivery`: who has it, who not yet; and `Unsent`: queued or refused; `toString()` leaves out the text), `Change`, `FirlProblem`; recovery: `RecoveryStatus` (`RecoveryState`: `NotSetUp`, `SetUp`, `Recovering(needsWords)`; `canRecover`, `hasDirectory`), `RecoveryWords` (`toString()` leaves the words out), `WordsCheck`.
- `Messenger`: queries and commands of one phone; `FirlMessenger` implements it over the core.
- `CodeMeeting` (meeting by code, dev only), reached as `Messenger.byCode`: `FirlMessenger` has it only when the dev flavour passes in `DevCodeCalls`, the dev library's three calls (ADR 0070).
- `PhoneSession`: opens the phone once per run through a `PhoneOpener` the app provides.
- `FirlMessenger(node, directory)` starts the directory (ADR 0047) when the phone opens: the Mainline DHT through its usual bootstrap nodes (K142); if it can't, the phone still works and `recovery().hasDirectory` says so.
- `forPeople()`: a short text for an error.
- `DebugLog` (ADR 0081): what happened lately (`DebugEvent`s with a number, an enum and an error's types and code locations), the newest 1,500 lines in a file, for the person to share.

**Not responsible for:**
- Opening a phone with keys (the app's variant: dev = software keys).
- Any rule: the core decides.
- Three Amigos recovery (ADR 0063): `Messenger.recoveryFriends`, `chooseRecoveryFriends`, `vouchFor`, `lostPhone` (`LostPhone`), `chooseVouchers`, `askVouches`; `Messenger.devClock` (`DevClock`: dev builds only, passed in by the dev variant like `DevCodeCalls`).
- Friends' mail (ADR 0043): `Messenger.mailWith` (`MailWith`, `MailHelp`), `mailRequests`, `askToHold`, `stopAsking`, `answerHold`, `stopHolding`, `mailSettings`, `setMailSettings` (`MailSettings`), `Change.MailChanged`, `Delivery.withFriend`; `Messenger.devMail` (`DevMail`, `MailReport`: the mailbox monitor, dev builds only, passed in by the dev variant).
- `DevClock.vouchesNeeded` / `setVouchesNeeded` (dev builds only, ADR 0066).

## Public API
- `Messenger`: `me`, `keyProtection` (where the identity key lives and whether its attestation passes: `KeyProtection`, `KeyPlace`, `forPeople()`; ADR 0060), `contacts`, `renameContact`, `removeContact`, `setProfile`, `photo` (ADR 0065; `Photo`, `OwnProfile`, `Meeting.photo`), `clockBehindSecs` (K120), `chats` (waiting chats too: `Chat.waiting`, `ChatWaiting`, ADR 0064), `chat`, `madeChat`, `messages`, `notes`, `createChat`, `addMember`, `leaveChat`, `markRead`, `send` (returns at once; the core keeps and sends it, ADR 0042), `discardUnsent`, `catchUp`, `touchOffer`, `touched`, `meeting`, `confirmMeeting`, `cancelMeeting` (meeting by touch, ADR 0045), `byCode` (null in release builds), `recovery`, `setUpRecovery`, `checkRecoveryWords`, `recover` (ADR 0062), `changes`.
- `CodeMeeting`: `meetCode`, `whoseCode`, `meet` (dev only, ADR 0033). `DevCodeCalls`: what the dev flavour implements over its `FirlNode`.
- `FirlMessenger(node, devCodes = null, directory = emptyList(), devClock = null, devMail = null, checkWords)`.
- `PhoneSession(opener)` or `PhoneSession(profile, opener)`: `open(relayUrl)` (gives the phone the owner's name and photo, ADR 0065), `profileChanged()`, `defaultRelay`, `messenger`, `require()`; `relayProblem(url)`.
- `FirlProblem(kind, reason)`.
- `DebugLog(file, about, now)`: `note(event, count, detail, error)`, `export()`, `clear()`; `DebugLog.whereFrom(error)`; `DebugEvent`.

- `Announcer`: `tell(show)` (messages to notify about: each chat's latest, at most once a second, never the chat on the screen: `AnnouncerTest`), `opened`, `closed`; `News` (`toString()` leaves out who and what).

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
- 🔒 Built against the release core's bindings (ADR 0070): its code can only call what every build has; meeting by code comes in from the dev flavour (`withoutTheDevCallsThereIsNoMeetingByCode`, `codesAreTrimmedBeforeMeeting`). A release build meets only phones whose key attestation passes (ADR 0060).
- 🔒 Printing a `Message`, a `Chat`, a `Change` or `News` shows no message text (`NothingSecretInLogsTest`).
- 🔒 The debug log can't hold content: `note` takes no text (`notingTakesNoText`), and an error keeps only its types and code locations, never its message (`anErrorLosesItsMessage`).

## Errors
`FirlProblem.Kind`: `CANNOT_START`, `NOT_FOUND`, `NOT_ALLOWED` (group rules), `MEETING_FAILED`, `CATCHING_UP` (try again soon), `RECOVERY_FAILED` (a typo in the words, not a new phone, set up already, no directory; `forPeople()` says which), `FAILED`. `reason` is for developers; show `forPeople()`.

## Testing
- `src/test`: `FirlMessengerTest` (mapping incl. delivery by name and unsent states, meetings by touch and by code, the key report `theKeyReportBecomesWhereItLives`, recovery and the directory, errors, events, against a fake core with the release bindings; 🔒 `RecoveryWords.toString()` hides the words), `PhoneSessionTest`, `AnnouncerTest`, `NothingSecretInLogsTest`.
- Run: `cd app && ./gradlew :domain:test`.
- `FirlMessengerTest.recoveryFriendsAndVouchingReachTheCore`, `friendsMailReachesTheCore` (🔒 no monitor without the dev variant).

## Related flows & ADRs
- Flows: `docs/architecture/flows/meeting.md`, `send-message.md`, `onboarding.md`, `recovery-qr.md`.
- ADRs: 0033, 0035, 0036, 0041, 0043, 0045, 0047, 0062, 0063, 0066, 0070, 0081.
