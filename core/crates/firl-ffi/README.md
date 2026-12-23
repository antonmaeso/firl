# firl-ffi

> What the Kotlin app can call: a thin UniFFI layer over `firl-node`.

**Consensus-critical:** no (it only translates; every check is in the crates below)

## Purpose
The app is written in Kotlin and the core in Rust. This crate exposes one
phone to Kotlin as plain objects, `suspend` functions and events (fast track
B.2, ADR 0035).

## Responsibilities
- `FirlNode`: open, meet (by touch with emoji in all builds; by code in dev builds), contacts, chats, messages, send, events, recovery (set up the words, recover from them, status) and the directory it is found through (ADR 0047, ADR 0062).
- Runs the background work (catching up, receiving, retrying, the directory
  10 s after starting and then every minute) on its own threads, and
  commands to the end even if the waiting coroutine is cancelled. Nothing
  runs on a timer (K39, ADR 0090): receiving, retrying and events sleep
  until the core says something changed or a try comes due
  (`Driver::changes`, `step_due`, `retry_due`), at most once per 2 s each.
- Turns keys and group ids into hex text, errors into `FirlException`s.

**Not responsible for:** any rule, encryption or sync (`firl-node` and below);
what counts as new (`firl_node::watch`); the app's screens and Flows
(`:core-bridge`, B.3).
- Three Amigos recovery (ADR 0063): `recovery_friends`, `choose_recovery_friends(contact_ids, words)`, `vouch_for(new_id, lost_id)`, `lost_phone() -> LostPhone`, `choose_vouchers(friend_ids)`, `ask_vouches()`; dev only: `move_clock_on(hours)`, `clock_ahead_hours()` (ADR 0063 part 8: every phone in a test moves together; the rules never change).
- Dev only (ADR 0066): `set_vouches_needed(n)`, `vouches_needed()`.

## Public API
Kotlin sees exactly the items below (package `uniffi.firl_ffi`; Kotlin names
in camelCase). Each has a doc comment in `src/lib.rs` saying what it does,
on which thread it runs, its errors, and whether it is dev-only.

Kind: **Q** query (only reads), **C** local command (writes the database on
the caller's thread, returns at once, the network follows in the
background), **N** network command (`suspend`, runs on this library's own
threads to the end, even if the coroutine is cancelled).

### API surface

| Item | Kind | Errors (`FirlException.*`) | Build |
|---|---|---|---|
| `FirlNode` (object) | thread-safe; one per folder | | all |
| `FirlNode.open(folder, key, storageKey, relay, relayOnly)` (constructor, ADR 0060): `key` the app's `HardwareKey`, `storageKey` 32 bytes; a release library refuses a key whose attestation fails; `relayOnly` works in dev builds only | N | `CannotStart` | all |
| `FirlNode.openDev(folder, relay, relayOnly)` (constructor) | N | `CannotStart` | **dev** |
| `keyProtection()` → `KeyProtection` (`level`: `KeyLevel` `StrongBox`/`TrustedEnvironment`/`Unproven`, `attested`, `root`, `problem`, `software`) | Q (no I/O) | none | all |
| `HardwareKey` (callback the app implements: `publicKey()` SEC1, `attestationChain()` DER list, `sign(message)` DER `SHA256withECDSA`) | `sign` is called on this library's threads with the phone's lock held: answer at once, never wait for the person | `sign` throws `KeyException` (`NeedsAuth`, `Cancelled`, `KeyInvalidated`, `Unavailable`); anything else counts as `Unavailable` | all |
| `me()` | Q | none | all |
| `contacts()` | Q | none | all |
| `renameContact(contactId, name)` → kept name | C | `NotFound`, `Failed` | all |
| `photo(contactId)` → the JPEG they sent when last met, or none (ADR 0065) | Q | `NotFound` | all |
| `setProfile(name, photo)` (the owner's name and photo for meetings; in memory, set at every start) | C | `NotAllowed` (not a JPEG of ≤ 32 KiB) | all |
| `removeContact(contactId)` (ADR 0005, 0039) | C | `NotFound`, `NotAllowed`, `Failed` | all |
| `chats()` (waiting chats too, ids `waiting-N`, ADR 0064) | Q | none (see K62) | all |
| `clockBehindSecs()` → `ULong?` (K120: this phone's clock seems behind; others' messages wait) | Q | none | all |
| `messages(chatId)` | Q | `NotFound`, `Failed` | all |
| `notes(chatId)` | Q | `NotFound`, `Failed` | all |
| `markRead(chatId)` | C | `NotFound`, `Failed` | all |
| `createChat(name, contactIds)` → `Chat` (with `waiting` set when the others' phones don't answer: it is made later by itself, ADR 0064) | N | `NotFound`, `NotAllowed`, `CatchingUp`, `Failed` | all |
| `madeChat(chatId)` → `String?` (the chat a `waiting-` one became) | Q | none | all |
| `addMember(chatId, contactId)` | N | same as `createChat` | all |
| `leaveChat(chatId)` (a `waiting-` id: cancels it) | C | `NotFound`, `NotAllowed`, `Failed` | all |
| `send(chatId, text)` (queues, ADR 0042; at most 150 words and 1,500 characters, K63) | C | `NotFound`, `NotAllowed` (also: too long), `Failed` | all |
| `discardUnsent(chatId, messageId)` | C | `NotFound`, `Failed` | all |
| `start(listener)` | returns at once; starts background work | none | all |
| `catchUp()` | N | `Failed` | all |
| `stop()` | N | none | all |
| `touchOffer()` → bytes for the NFC touch (ADR 0045) | C (in memory) | `MeetingFailed` | all |
| `touched(theirs)` → `Meeting` to show, or none | N | `MeetingFailed`, `Failed` | all |
| `meeting()` → the meeting by touch, if any (`Meeting.photo`: theirs as sent, ADR 0065) | Q | none | all |
| `confirmMeeting()` → new contact, or none while the other still has to | N | `MeetingFailed`, `Failed` | all |
| `cancelMeeting()` ("Not them", leaving the screen) | N | none | all |
| `setUpRecovery()` → the 24 words (once; new ones replace unused ones until the first meeting) | C | `RecoveryFailed`, `Failed` | all |
| `recover(words)` (a phone nobody knows; publishes its moved card) | N | `RecoveryFailed` (bad words, not a new phone, no directory), `Failed` | all |
| `recovery()` → `RecoveryStatus` | Q (in memory) | none | all |
| `useDirectory(bootstrap)` (the Mainline DHT; empty: the usual nodes) | C (returns at once; the client starts on this library's threads) | none (`recovery().hasDirectory` stays false) | all |
| `checkRecoveryWords(words)` (function) → `WordsCheck` | Q (no I/O) | none | all |
| `mailWith(contactId)` → `MailWith` (`they`: `MailHelp` `NotAsked`/`Asked`/`Yes`/`No`/`Stopped`; `asksMe`, `iHold`; ADR 0043) | Q (in memory) | `NotFound` | all |
| `mailRequests()` → who asks this phone to hold their mail | Q | none | all |
| `askToHold(contactId)` | C | `NotFound`, `OutOfReach`, `Failed` | all |
| `stopAsking(contactId)`, `stopHolding(contactId)` | C | `NotFound`, `Failed` | all |
| `answerHold(contactId, yes)` (🔒 only when the owner chose) | C | `NotFound`, `Failed` | all |
| `mailSettings()` / `setMailSettings(settings)` (`MailSettings`: `on`, `totalMib` 1 to 50, `largestKib` 1, 4 or 16; 1 MiB per friend) | Q / C | none / `NotAllowed`, `Failed` | all |
| `mailMonitor()` → `MailMonitor` (`held`, `left`, `toPass`, `steps`: `MailStep` `at`, `what`) | Q (in memory) | none | **dev** |
| `meetCode()` | C (in memory) | `MeetingFailed` | **dev** |
| `whoseCode(code)` (ADR 0037) | Q | `MeetingFailed` | **dev** |
| `meet(code)` → new contact or none | N | `MeetingFailed`, `Failed` | **dev** |
| `localAddress()` / `reachDirectly(address)` (tests without a relay) | Q / C (no I/O) | `NotFound` | **dev** |
| `publicTestRelay()` (function, ADR 0040) | Q (no I/O) | none | **dev** |
| `EventListener.onEvent(event)` (callback the app implements) | called on this library's thread, one at a time, no lock held | if it throws, that event is lost | all |
| Record `Person` (`id`, `name`, `isMe`) | data | | all |
| Record `Chat` (`id`, `name`, `members`, `active`, `last`, `unread`, `lastAt`) | data | | all |
| Record `Message` (`id`, `author`, `sentAt`, `text`, `delivery`, `unsent`) | data; ids of unsent ones start `unsent-` | | all |
| Record `Delivery` (`reached` of `members`; `have`, `waiting`, and `withFriend`: those of `waiting` for whom a friend keeps it) | data | | all |
| Enum `Unsent` (`Queued`, `Refused`) | data | | all |
| Record `Note` (`id`, `by`, `at`, `what`, `place`), enum `What` (`Started`, `Added`, `Left`) | data | | all |
| Record `Meeting` (`id`, `person`, `emoji`, `state`), record `Emoji` (`symbol`, `name`), enum `MeetingState` (`Comparing`, `WaitingForThem`, `Met`, `Cancelled`, `Expired`) | data; `Debug` leaves out the emoji | | all |
| Record `RecoveryStatus` (`state`, `canRecover`, `hasDirectory`), enum `RecoveryState` (`NotSetUp`, `SetUp { since }`, `Recovering { since, needsWords }`), record `WordsCheck` (`count`, `unknown`, `valid`) | data; hold no word or key | | all |
| Enum `Event` (see below) | data | | all |
| Error `FirlError` → `FirlException` | see Errors | | all |

Feature `bindgen`: the `uniffi-bindgen` tool that writes the Kotlin files
(not part of the library).

## Commands / events
Commands and queries are the methods above; the app reaches the core in no
other way (no keys, records or sync). `EventListener::on_event` gets `ContactAdded`, `MetAgain`, `ContactRenamed`, `ContactRemoved`,
`ChatAdded`, `ChatChanged`, `MeetingChanged` (read `meeting()` again), `MailChanged` (read `mailWith` again), `KeyNeeded` (an enrolment asks for this phone's friend key: `startFriendKeyMakes`, then `finishKeyOp` per result; once per request), `MessageReceived` (once per message, never for
messages already there when the phone was opened). Events say what to read
again; they are not a log to rebuild state from.

## Ports
- **Uses:** everything through `firl-node` (`host`): `DeviceSigner` (the app's `HardwareKey` through `firl_node::host::HardwareSigner`; a software one in dev builds' `openDev`), `Store` (SQLCipher), `Transport` (iroh), `Directory` (Mainline DHT, `use_directory`).

## Depends on / used by
- **Depends on:** `firl-node` (feature `host`; the meeting handshake through it, `firl-meet`; the Mainline DHT through it, `firl-net-iroh`; the attestation check, `firl-attest`), `firl-types`; external: `uniffi` 0.33 (bindings), `tokio`. For tests only: `tempfile`, `mainline` (a local DHT) and `p256` (a software stand-in for the app's key).
- **Used by:** the Android app (B.3); `kotlin-tests/`.

## Invariants & security guarantees
- 🔒 Recovery words cross this layer only as `beginWordsSetup`'s result and as the input of `enrolFriend`, `checkSetupWords`, `startWordsRecovery` and `checkSecretWords`; they are never in an error (Kotlin `aNewPhoneRecoversAndGoesOnAfterARestart`), and kept only sealed under the owner's chip key while a recovery runs. They are plain strings on both sides (K140). The 24-word calls (`setUpRecovery`, `recover`, `checkRecoveryWords`) are being removed; no Kotlin code uses them.
- A phone someone knows isn't new any more: `recovery().canRecover` is false (`aPhoneSomeoneKnowsIsNotNewAnyMore`).
- 🔒 Nothing here logs. `Message`'s `Debug` leaves out the text (`debug_output_leaves_out_message_text`); no exported type holds a secret key or a meeting code, and error reasons hold neither. `Meeting`'s `Debug` leaves out the emoji; the touch bytes hold only public values and are never logged. In Kotlin the records are data classes whose `toString()` shows the text: the app logs nothing (a Konsist rule) and maps them to `:domain` models whose `toString()` hides it (ADR 0070).
- Without the `dev` feature the only way to open a phone is `open` with a hardware key whose own attestation passes (ADR 0060; `a_release_build_refuses_a_key_without_attestation` in `firl-node`), and none of the dev-only items in the table is in the library (`scripts/check-test-codes.sh` checks the release library for all of them, and for the call that gives the test relay; `scripts/check-release-apk.sh` checks the release APK's library the same way, ADR 0070).
- 🔒 Every signature from the app's `HardwareKey` is turned into the core's form and checked against its public key before use; a wrong one is `Unavailable`, a locked key `NeedsAuth` (the core tries again later) (`a_phone_with_the_apps_key_meets_chats_and_reopens`, `aKotlinKeyMeetsAndALockedOneWaits`). A key that isn't P-256, or a storage key that isn't 32 bytes, is `CannotStart` (`a_bad_key_or_storage_key_cannot_start`, `aShortStorageKeyCannotStart`).
- No `unwrap`/`expect` on a path Kotlin can reach. A panic below still doesn't cross into Kotlin: UniFFI catches it (as `InternalException`; this needs the default `panic = "unwind"`), and in this library's threads it becomes `FirlError::Failed`. If the system can't start threads, opening fails with `CannotStart`.
- A chat the rules don't allow is an error, and no chat appears (`mistakes_are_errors_not_crashes`). Writing in a chat one has left is an error at once, and nothing is kept (`mistakes_are_errors_not_crashes`).
- A message written while the other phone is off is sent in the background and lists them as waiting (`two_phones_meet_chat_and_restart`).
- Wrong input from the app is an error, never a crash (same test).
- Uses UniFFI's generated `unsafe` glue, so it can't use the workspace lints that forbid `unsafe`; no hand-written `unsafe`.

## Errors
`FirlError` (`FirlException` in Kotlin): `CannotStart`, `NotFound` (also: an id this library didn't give out), `NotAllowed` (the group rules), `MeetingFailed`, `OutOfReach` (`who`: a phone whose answer is needed is off), `CatchingUp` (try again soon), `RecoveryFailed` (bad words, not a new phone, set up already, no directory), `Failed`. `reason` is for developers, not for users. Which command gives which error: the table above.

## Testing
- `src/lib.rs`: every note has its own id (`notes_about_one_message_have_their_own_ids`); 🔒 `Debug` leaves out message text (`debug_output_leaves_out_message_text`); what `keyProtection` says, and `KeyError` → `SignError` (`key_protection_says_where_the_key_lives_or_why_not`).
- Words and friends setup (ADR 0069), in `src/words_recovery.rs`: `set_words_shape(shape)`, `begin_words_setup()` (the words, once; the owner's chip seals them), `cancel_words_setup()` (changing friends: back to the earlier setup, while `words_status().replacing`), `enrol_friend(contact_id, words)` (one friend at a meeting; waits for the owner's chip and the friend's answer, up to 120 s; says "the friend's phone is making its key, or hasn't answered" if the answer doesn't come), `finish_enrolment()` (needs K friends; erases the secret), `words_status()` (includes `contacts_without_cert`: contacts still owed this phone's recovery cert), `words_chat_wait(chat_id)` (read only: `NotInChat` when this phone isn't back in the chat and so doesn't know, `None`, `AwaitingSighting` for "waiting for someone in the chat to come online", or `Until { at }` in unix seconds for a chat's 48-hour wait, read from this phone's view of the sightings), `words_key_challenge(owner_id, salt)` (the attestation challenge of a friend's key for that setup). Friend's phone: `start_friend_key_makes()` (starts the key making, `KeyOp::MakeRsa`), `answer_share_request(id)` (`KeyOp::RsaDecrypt` for RSA asks, `KeyOp::Agree` for ECDH), results through `finish_key_op`. Tested with software keys in `tests/enrolment.rs` (`the_owner_enrols_three_friends_and_finishes`, feature `dev`).
- New phone's words recovery (ADR 0069): `start_words_recovery`, `recovery_hold_in_meeting`, `ask_friend_for_recovery` (met in person), `words_recovery_status`, `finish_words_recovery`, save, resume, cancel; `start_friend_key_deletes` for retired keys (`KeyOp::DeleteRsa`). Tested in `tests/recovery_words.rs` (feature `dev`).
- `tests/recovery.rs` (feature `dev`, roadmap 3.2): words made, replaced until the first meeting, checked word by word; a recovery needs valid words, a directory and an empty phone; 🔒 errors never hold the words; a phone restored from the words is found by a friend's background work through a local Mainline DHT (`mainline::Testnet`) and chats in the old chat (`a_recovered_phone_is_found_by_a_friends_background_work`, about 80 s).
- `tests/two_phones.rs` (feature `dev`): two phones meet (by code, and by touch with emoji: `two_phones_meet_by_touch_and_chat`), chat, restart; 🔒 "Not them" keeps nothing on either phone (`not_them_keeps_nothing`); mistakes are errors (including leaving twice); a phone opened with the app's key (DER signatures, no attestation in dev) meets, chats and reopens (`a_phone_with_the_apps_key_meets_chats_and_reopens`).
- `tests/two_phones.rs`, friends' mail: three phones over the real network; Carol holds Bob's mail only after her yes, Alice's message shows as with a friend, and Bob gets it while Alice is off (`a_friend_holds_mail`); sizes that aren't offered are refused and the choices survive a restart (`mail_settings_are_checked_and_survive_a_restart`).
- `kotlin-tests/`: the same from Kotlin on this computer (meeting by touch: `meetByTouch`), a listener that throws, a key held in Kotlin (`HardwareKeyTest`: a JVM P-256 key with DER signatures, a locked key at Confirm), and, with `FIRL_TEST_RELAY` set, through a real relay; `RecoveryTest`: words, the word check, recovering only with valid words and a directory, the words needed again after a reopen, a known phone can't recover.
- Run: `cd core && cargo nextest run -p firl-ffi --features dev`, and `scripts/test-ffi.sh` (needs Gradle and Java 17+).
- `tests/` and the Kotlin `FirlMessengerTest`: the Three Amigos calls map to the core and refusals come back as `RecoveryFailed`; the core behaviour is tested in `firl-node` (`tests/amigos.rs`).

## Related flows & ADRs
- Flows: `docs/architecture/flows/friend-mailbox.md`, `meeting.md`, `send-message.md`, `sync-catch-up.md`, `recovery-qr.md`, `onboarding.md`.
- ADRs: 0043, 0063, 0066, 0033, 0035, 0037, 0041, 0045, 0047, 0060, 0062.

## Review (1.12)
Roadmap 1.12, 2026-12-14: every exported item read against `CLAUDE.md`
(commands/events/queries only; nothing secret in logs or `Debug`; dev-only
behind `dev`; typed errors, no panics across the FFI).

- **Surface:** one object, queries, commands, one callback, plain records
  (table above). Nothing exposes keys, records, the store or sync. OK.
- **Docs:** every item now says what it does, its thread, its errors and if
  it is dev-only (`src/lib.rs`); this README lists them.
- **Fixed:** `Message`'s derived `Debug` printed the text, also inside
  `Chat.last` and `Event::MessageReceived` (test first). Now hidden.
- **Fixed:** the library's threads were started with `expect`: a panic on
  first use. Now opening a phone fails with `CannotStart`.
- **Fixed:** the release-library check looked for 3 of the 7 dev-only
  items; it now looks for all (`whose_code`, `meet`, `local_address`,
  `public_test_relay` too), matched as UniFFI names its symbols.
- **OK:** panics. No `unwrap`/`expect` here on a Kotlin path; locks recover
  from poisoning; the listener's panics are caught; UniFFI catches the rest.
  The `expect`s in `firl-node` reached from here guard invariants it sets
  itself.
- **OK:** errors carry no message text, keys or codes (they may name people
  by this phone's names for them, or a folder).
- **Left (known issues):** K60 Kotlin's `toString()` of records shows
  message text; K61 `:domain` calls dev-only items from its main code; K62
  `me`/`contacts`/`chats` can't report a database failure (`chats` leaves
  the chat out); K63 no length limit on message text and names at the FFI,
  while a frame holds at most 1 MiB. (K60 and K61 were resolved in roadmap 3.3, ADR 0070.)
- **Small, noted:** a device key that refuses to sign is reported as
  `NotAllowed` (it is `NodeError::Compose`); can't happen with software
  keys. Ids are compared as given (lower-case hex). When the app's listener
  throws, Rust's default panic hook prints the Kotlin exception's message and
  stack to stderr before the panic is caught: only what the app's own code
  put in it (seen in `aThrowingListenerKeepsGettingEvents`).

## Words and friends recovery (ADR 0069, stubs)
`src/words_recovery.rs`: `FriendKey` (second hardware port, non-blocking: `start_op`, answered by `finish_key_op`), `KeyOp`, `KeyOpResult`, `WordsShape`, `WordsStatus`, `ShareRequest`, `check_secret_words`, and the commands `set_words_shape`, `begin_words_setup`, `cancel_words_setup`, `enrol_friend`, `finish_enrolment`, `recover_with_words`, `attach_friend_key`, `finish_key_op`, `answer_share_request`, `decline_share_request` (drops the request; the owner's next ask gets a refusal). 
