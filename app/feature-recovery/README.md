# :feature-recovery

> The recovery screens: six words and a few friends (ADR 0069), and the friends who vouch (ADR 0063).

**Consensus-critical:** no (an app module: every rule is in the Rust core)

## Purpose
Losing a phone mustn't lose a person's friends and chats. The words are the
part only the owner knows; each friend's phone keeps a piece. The words must
be written down, and are never kept or shown again by the app.

## Responsibilities
- `RecoveryScreens.kt`: the screens of ADR 0069, stateless: the words once, adding friends, typing the words, the new phone's meetings and its 48 hours, the friend's request, the old phone's warning, and each problem.
- `ChangeFriendsScreen`: changing friends or words is a new setup; the earlier one works until enough new friends are added, and can be kept (`changingFriendsKeepsTheEarlierSetupUntilTheNewOneWorks`).
- `WordsRecoveryViewModel`: the owner's setup. Typed words are checked before a friend is met, and dropped once the friend is added.
- `NewPhoneViewModel`: the new phone. Goes on with a saved recovery, or takes the words; meets friends one at a time; shows the 48 hours. A saved recovery that can't go on says why and is started again (`aSavedRecoveryThatCantGoOnIsStartedAgain`).
- `FriendApprovalViewModel`, `OldPhoneViewModel`, `ContactCardViewModel`: a friend's request, the old phone's cancel, contact cards.
- `FriendsScreen` + `FriendsViewModel` (ADR 0063): choose at least 3 recovery friends. `LostPhoneScreen` + `LostPhoneViewModel`: on a new phone, once a friend vouched at a meeting: tick who will vouch, see who vouched, ask again; read again every 3 seconds while shown.
- `FriendsState.fewest`: 3, or the dev setting (ADR 0066; `aDevBuildSetToOneSavesOneFriend`).

**Not responsible for:**
- Which screen comes when, the meeting, and keeping screens out of screenshots (`FLAG_SECURE`): `:app` (`NewWordsEntry`, `NewRecover`, `MeetingHandoff`, `Routes.secure`).
- Keys and unlock prompts: `:platform-android`. The exchange, the 48 hours and the directory: the core.

## Public API
The screens of `RecoveryScreens.kt`; `WordsRecoveryViewModel(recovery)`, `NewPhoneViewModel(recovery)`, `FriendApprovalViewModel`, `OldPhoneViewModel`, `ContactCardViewModel`; `FriendsScreen`, `FriendsViewModel(messenger)`, `LostPhoneScreen`, `LostPhoneViewModel(messenger)`.

## Commands / events
Commands and queries of `WordsRecovery` (`:domain`), and `Messenger`'s Three Amigos calls. Listens to `WordsRecovery.changes`.

## Ports
- **Uses:** `WordsRecovery`, `Messenger` (`:domain`).
- **Implements:** none.

## Depends on / used by
- **Depends on:** `:domain`, `:designsystem`, `:platform-api` (external: Compose, lifecycle).
- **Used by:** `:app`.

## Invariants & security guarantees
- 🔒 The words are never saved or logged: the states' `toString()` leaves them out (`wordsAreEnteredOnceAndKeptOutOfTheState`).
- 🔒 The word fields ask for a password keyboard: no suggestions, nothing learned (K146 for what that can't stop).
- No Android imports, no other feature (`:architecture-tests`).

## Errors
`RecoveryProblem` has a screen for each kind; anything else is shown with `forPeople()`.

## Testing
- `src/test`: the view models against `FakeWordsRecovery` and `FakeMessenger` (`:testing`).
- Run: `cd app && ./gradlew :feature-recovery:test`.
- On an emulator: `e2e/one-phone/recovery-words.yaml` and `recover.yaml`. On phones: cases FD1 to FD12 in `docs/manual-testing.md`.

## Related flows & ADRs
- Flows: `docs/architecture/flows/onboarding.md`, `recovery-words.md`, `recovery-social.md`.
- ADRs: 0062, 0063, 0066, 0069.
