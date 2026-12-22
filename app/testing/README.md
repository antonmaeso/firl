# :testing

> Helpers for the feature modules' tests.

**Consensus-critical:** no (an app module: every rule is in the Rust core)

## Purpose
View-model tests need a phone that answers at once and a main dispatcher.

## Responsibilities
- `FakeMessenger`: a phone in memory; set `refuse` to make commands fail, `key` for what `keyProtection` says. It meets by code like a dev build (`byCode` is itself); `meetsByCode = false` makes it a release build's phone (ADR 0070). For meeting by touch: `touchShows` (what a touch returns), `shown` (the meeting the core holds), `confirmCompletes`, and the calls made (`touches`, `meetingCalls`). For recovery: `recovery` (the status), `recoveryWords` (what `setUpRecovery` makes, and the only words `checkRecoveryWords` knows), `made`, `recovered` (the words `recover` got), `recoverWaits`; like the core, words are replaced only while nobody knows the phone. Waiting chats (ADR 0064): a `Chat` with `waiting` set, `makeWaiting(id)` makes one, `madeChats`; `leaveChat` cancels one.
- `MainDispatcher`: a JUnit 5 extension that sets `Dispatchers.Main`.

**Not responsible for:**
- Production code: only ever a test dependency (`:architecture-tests`).
- `FakeMessenger` also keeps recovery friends, vouches, a recovery under way (`lost`) and an opt-in dev clock (`hasDevClock`).
- `FakeMessenger.mail`, `keptMail` (the mail settings) and `mailReport` (the dev monitor; null as in a release build), ADR 0043; like the core, a yes counts only for someone who asked.
- `FakeMessenger.vouchesNeeded`: the dev setting of ADR 0066.

## Public API
`FakeMessenger`, `MainDispatcher`.

## Commands / events
None.

## Ports
- **Uses:** none.
- **Implements:** `Messenger` and `CodeMeeting` (fakes).

## Depends on / used by
- **Depends on:** `:domain` (external: kotlinx-coroutines-test, JUnit 5).
- **Used by:** tests of the feature modules.

## Invariants & security guarantees
- Only `testImplementation` may use it (`testHelpersAreOnlyForTests`).

## Errors
None.

## Testing
- Used by the feature tests; no tests of its own.

## Related flows & ADRs
- ADRs: 0043, 0063, 0066, 0036.
