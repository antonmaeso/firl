# :feature-recovery

> The recovery words: setting them up (shown once, checked), and recovering from them on a new phone.

**Consensus-critical:** no (an app module: every rule is in the Rust core)

## Purpose
Roadmap 3.2, screens 1 (the words in the welcome), 8 (from You) and 9
(Recover). Losing a phone mustn't lose a person's friends and chats (ADR
0008); the words are the way back, so they must be written down, checked,
and never kept or shown again by the app (ADR 0062).

## Responsibilities
- `WordsScreen` + `WordsViewModel`: the core makes the 24 words (`Messenger.setUpRecovery`); they're shown in a numbered grid; then 3 at random positions are asked back, one by one (a wrong one says so; the words can be seen again); once checked they're dropped from memory. If they can't be made (someone already has them), it says so.
- `RecoverScreen` + `RecoverViewModel`: the 24 words typed one by one, each checked when finished with a space or Next (`Messenger.checkRecoveryWords`: a word that isn't a recovery word stays in the field), all 24 checked together (checksum) before **Start recovering** (`Messenger.recover`); a word can be tapped to change it, **Undo** takes the last back; with all 24 typed the field goes and the keyboard closes (`asksForWord`; it stayed up over Undo and Start, and its Back left the screen); typing or pasting all at once works too, also when the field lags behind (`aFieldThatHasntCaughtUpCountsNoWordTwice`). On a phone someone knows it says to recover on a new phone; after a restart mid-recovery it asks for the words again.
- `WordGrid`: numbered words, three to a row.

**Not responsible for:**
- Keeping the screens out of screenshots (`FLAG_SECURE`): `:app` does that for these routes (`Routes.secure`), as features don't use Android.
- The directory and finding friends: the core (`firl-node`, `firl-ffi`), in the background.
- QR codes (K144).
- `FriendsScreen` + `FriendsViewModel` (ADR 0063): choose at least 3 recovery friends; with words set up, they are typed so they stay valid (never kept, never in the state's text; the route is `FLAG_SECURE`). `LostPhoneScreen` + `LostPhoneViewModel`: on a new phone, once a friend vouched at a meeting: tick who will vouch (as many as needed), see who vouched, ask again; read again every 3 seconds while shown.
- `FriendsState.fewest`: 3, or the dev setting (ADR 0066; `aDevBuildSetToOneSavesOneFriend`).

## Public API
`WordsScreen(model, onBack, onDone)`, `WordsViewModel(messenger, io, pick)`, `WordsState`, `WordsStep`; `RecoverScreen(model, onBack, onDone)`, `RecoverViewModel(messenger, io)`, `RecoverState`.

## Commands / events
Commands: `Messenger.setUpRecovery`, `Messenger.recover`. Queries: `Messenger.recovery`, `Messenger.checkRecoveryWords`. No events.

## Ports
- **Uses:** `Messenger` (`:domain`).
- **Implements:** none.

## Depends on / used by
- **Depends on:** `:domain`, `:designsystem`, `:platform-api` (external: Compose, lifecycle).
- **Used by:** `:app`.

## Invariants & security guarantees
- 🔒 The words are never saved or logged: `toString()` of `WordsState` and `RecoverState` leaves them out (`theStateNeverPrintsTheWords`), and they're dropped once checked or once the recovery started.
- 🔒 The word fields ask for a password keyboard: no suggestions, nothing learned (K146 for what that can't stop).
- Three different words at random positions are asked back (`threeDifferentWordsAreAskedAtRandom`); the check passes only with all three right.
- A recovery starts only with 24 words that add up, on a phone nobody knows or one whose recovery needs its words again (`aPhoneSomeoneKnowsIsToldToUseANewOne`, `aRecoveryThatForgotItsWordsResumes`).
- No Android imports, no other feature (`:architecture-tests`).

## Errors
Errors are shown with `forPeople()` (e.g. "Those words don't add up…", "This phone already has its own friends or chats…"); the typed words stay so they can be fixed.

## Testing
- `src/test`: `WordsViewModelTest`, `RecoverViewModelTest` against `FakeMessenger` (`:testing`).
- Run: `cd app && ./gradlew :feature-recovery:test`.
- On phones: cases O2–O12 in `docs/manual-testing.md`; `python3 scripts/phone-tests.py --only recovery` (O3, O6).
- `FriendsViewModelTest`, `LostPhoneViewModelTest`.

## Related flows & ADRs
- Flows: `docs/architecture/flows/onboarding.md`, `recovery-qr.md`.
- ADRs: 0063, 0066, 0008, 0023, 0047, 0062.
