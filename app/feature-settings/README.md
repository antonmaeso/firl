# :feature-settings

> About this phone's owner, their recovery, and the settings there are so far.

**Consensus-critical:** no (an app module: every rule is in the Rust core)

## Purpose
The You tab (roadmap 3.2, screen 8). Notifications and deleting the identity come later in Phase 3.

## Responsibilities
- `YouScreen` + `YouViewModel`: the name and photo given at the welcome (can be changed; sent to each person met from then on, ADR 0065), how many people were met, **Security → Your key** (where the identity key lives and whether its attestation passes the release check, or why not; ADR 0060), and the relay, which can be changed (empty: the build's own, ADR 0040); reads again on every change. **Look**: System (default), Light or Dark, saved at once and kept across restarts. **Help → Share debug log** (only when the app gives a `DebugLog` and a `TextSharer`, ADR 0081) offers the log to an app the person picks; a changed relay is noted there (without its address).
- **Recovery** (ADR 0062): set up the words if not yet; once set up, that they can't be shown again (firl doesn't keep them), and **Make new words** while nobody has met this phone; while recovering, since when and how many friends found it, and **Type your words again** if needed; **Lost phone? Recover** on a phone nobody knows (else it says to use a new phone); a warning when there is no directory.

- **Mail for friends** (ADR 0043): on or off (asks first while someone relies on it), the space for all friends together, the largest message, who asks and for whom this phone holds mail. Dev builds: **Mailbox monitor** (`Messenger.devMail`), what is held, left and passed on, and the last steps.

**Not responsible for:**
- Opening the phone with the relay (`:feature-onboarding`), restarting the app (`:app`).
- Meeting, the list of people, moving between screens (`:app`).
- You → Recovery: "Recovery friends" (who, or none yet), "Lost phone? Your friends vouch" / "Your friends are vouching" (ADR 0063). Dev builds: "Move the clock on" (a day per tap, for trying Three Amigos recovery; `Messenger.devClock`).
- Dev builds: "Friends needed to vouch" (3 → 2 → 1, ADR 0066; `YouViewModel.nextVouchesNeeded`, tested in `theDevVouchCountGoesDownThenBackTo3`, 🔒 `aReleaseBuildCantLowerTheVouchCount`).

## Public API
`YouScreen(model, photos, onMeet, onPeople, onRestart, onRecoveryWords, onRecover)`, `YouViewModel(messenger, session, settings)` (`chooseAppearance(choice)`, `editName`, `nameChanged`, `saveName`, `keepName`, `photoPicked`, `photoFailed`, `removePhoto`), `YouState` (with `ownName`, `ownPhoto`, `recovery`). **Help → Share debug log** (only when the app gives a `DebugLog` and a `TextSharer`, ADR 0081) offers the log to an app the person picks; a changed relay is noted there (without its address).

## Commands / events
Query: `Messenger.recovery()`. Command: `setMailSettings` (the name and relay are the app's own settings). Listens to every `Change`.

## Ports
- **Uses:** `Messenger`, `PhoneSession` (`:domain`; `profileChanged`), `Settings`, `PhotoPicker` (`:platform-api`).
- **Implements:** none.

## Depends on / used by
- **Depends on:** `:domain`, `:designsystem`, `:platform-api` (external: Compose, lifecycle).
- **Used by:** `:app`.

## Invariants & security guarantees
- Says that the dev build's keys are test keys.
- Never shows recovery words: they aren't kept (`recoveryIsShownAsItIs`).
- Says where the key lives and whether it would pass the release check, so testers see it on real phones (`showsWhereTheKeyLivesAndWhyItIsNotChecked`).
- Never shows a key, only the short name made from its first bytes.
- 🔒 Only a dev build has the mailbox monitor (`onlyADevBuildHasAMailboxMonitor`); turning mail off asks first while this phone holds some (`turningMailOffAsksFirstWhileSomeoneRelies`).
- No Android imports, no other feature (`:architecture-tests`).

## Errors
Errors are shown with `forPeople()`; what was read before stays.

## Testing
- `src/test`: `YouViewModelTest` against `FakeMessenger` (`:testing`).
- Run: `cd app && ./gradlew :feature-settings:test`.
- `YouViewModelTest`: the dev clock moves a day at a time; 🔒 a release build has none; the recovery friends are shown.

## Related flows & ADRs
- Flows: `docs/architecture/flows/friend-mailbox.md`, `meeting.md`, `onboarding.md`, `recovery-qr.md`.
- ADRs: 0033, 0036, 0040, 0043, 0060, 0062, 0063, 0066, 0081.
