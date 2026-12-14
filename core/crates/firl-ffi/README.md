# firl-ffi

> What the Kotlin app can call: a thin UniFFI layer over `firl-node`.

**Consensus-critical:** no (it only translates; every check is in the crates below)

## Purpose
The app is written in Kotlin and the core in Rust. This crate exposes one
phone to Kotlin as plain objects, `suspend` functions and events (fast track
B.2, ADR 0035).

## Responsibilities
- `FirlNode`: open, meet, contacts, chats, messages, send, events.
- Runs the background work (catching up, receiving, retrying) on its own
  threads, and commands to the end even if the waiting coroutine is cancelled.
- Turns keys and group ids into hex text, errors into `FirlException`s.

**Not responsible for:** any rule, encryption or sync (`firl-node` and below);
what counts as new (`firl_node::watch`); the app's screens and Flows
(`:core-bridge`, B.3).

## Public API
- `FirlNode`: `me`, `contacts`, `rename_contact`, `remove_contact`, `chats`, `messages(chat_id)`, `create_chat`, `add_member`, `leave_chat`, `mark_read`, `send` (returns at once, also offline: the message is kept and sent in the background, ADR 0042), `discard_unsent(chat_id, message_id)`, `notes`, `catch_up`, `start(listener)`, `stop`.
- Feature `dev` only: `public_test_relay()` (ADR 0040), `FirlNode::open_dev(folder, relay, relay_only)`, `meet_code`, `whose_code(code)` (asks, takes nothing), `meet(code)`, and for tests without a relay `local_address`, `reach_directly`.
- Records `Person`, `Chat`, `Message` (`unsent`: `Queued` / `Refused` for one's own messages not sent yet; their ids start `unsent-`), `Delivery` (`reached` of `members`, and by name: `have`, `waiting`), enum `Unsent`, `Note` (with `What`); `FirlError`.
- Feature `bindgen`: the `uniffi-bindgen` tool that writes the Kotlin files.

Queries read the encrypted database: call them off the UI thread.

## Commands / events
Commands are the methods above. `EventListener::on_event` gets `ContactAdded`, `MetAgain`, `ContactRenamed`, `ContactRemoved`,
`ChatAdded`, `ChatChanged`, `MessageReceived` (once per message, never for
messages already there when the phone was opened).

## Ports
- **Uses:** everything through `firl-node` (`host`): software `DeviceSigner`, `Store` (SQLCipher), `Transport` (iroh).

## Depends on / used by
- **Depends on:** `firl-node` (feature `host`), `firl-types`; external: `uniffi` 0.33 (bindings), `tokio`.
- **Used by:** the Android app (B.3); `kotlin-tests/`.

## Invariants & security guarantees
- Without the `dev` feature there is no way to open a phone or use pasted codes (`scripts/check-test-codes.sh` checks the release library). A hardware-key constructor comes in Phase 3.
- A chat the rules don't allow is an error, and no chat appears (`mistakes_are_errors_not_crashes`). Writing in a chat one has left is an error at once, and nothing is kept (`mistakes_are_errors_not_crashes`).
- A message written while the other phone is off is sent in the background and lists them as waiting (`two_phones_meet_chat_and_restart`).
- Wrong input from the app is an error, never a crash (same test).
- Uses UniFFI's generated `unsafe` glue, so it can't use the workspace lints that forbid `unsafe`; no hand-written `unsafe`.

## Errors
`FirlError` (`FirlException` in Kotlin): `CannotStart`, `NotFound`, `NotAllowed` (the group rules), `MeetingFailed`, `CatchingUp` (try again soon), `Failed`. `reason` is for developers, not for users.

## Testing
- `src/lib.rs`: every note has its own id (`notes_about_one_message_have_their_own_ids`).
- `tests/two_phones.rs` (feature `dev`): two phones meet, chat, restart; mistakes are errors.
- `kotlin-tests/`: the same from Kotlin on this computer, a listener that throws, and, with `FIRL_TEST_RELAY` set, through a real relay.
- Run: `cd core && cargo nextest run -p firl-ffi --features dev`, and `scripts/test-ffi.sh` (needs Gradle and Java 17+).

## Related flows & ADRs
- Flows: `docs/architecture/flows/meeting.md`, `send-message.md`, `sync-catch-up.md`.
- ADRs: 0033, 0035, 0037, 0041.
