# :feature-meet

> Meeting in person: holding the phones together (Bluetooth) starts the handshake and both compare emoji (ADR 0068, 0045); dev builds can also meet by a code shown as QR, scanned or pasted (ADR 0033).

**Consensus-critical:** no (an app module: every rule is in the Rust core)

## Purpose
One feature of the prototype app (fast track B.3): its screens and view models.

## Responsibilities
- `MeetScreen` + `MeetViewModel`: shows this phone's code (a fresh one every 90 s, codes last 2 min), scans or takes a pasted code, reports "Met …" or waits for the other side, which completes the meeting. While it waits, the code stays and the time left is shown. Leaving the screen while the emoji are shown and not confirmed here (or the confirm didn't get through) tells the other phone (K91); a confirm lost on the network offers **Confirm** again.

- `MeetScreen` opens on the touch screen; QR and paste are behind **Use a code instead**, and come first only on a phone without Bluetooth. Only in dev builds: they come when the `Messenger` has `byCode` (ADR 0070).
- Two flavours, as `:app`'s (ADR 0070): `src/dev` holds the code screen (`Codes`); `src/hardware`, the release one, an empty `Codes`, so a release APK holds none of it. A release phone without Bluetooth says it can't meet.
- Shows the three steps of meeting by touch (`MeetStep`), as in the mockups (`docs/design/`): touch, confirm, and finish, with who still has to confirm.
- **Start touch** starts listening again by hand (`touchAttempt`), with a fresh touch unless a meeting is under way. It also listens without it, while the screen is shown.
- By touch: gives a fresh touch (`Messenger.touchOffer`) for every touch, hands theirs to `Messenger.touched`, shows the four emoji with the name and photo their phone sent (ADR 0065) and "Is this …?", and only **Confirm** on both phones makes them contacts (`confirmMeeting`); **Not them** cancels on both (`cancelMeeting`). Follows the core's meeting on `MeetingChanged` and every tick.

**Not responsible for:**
- NFC and Bluetooth themselves (`PhoneTouch`, `:platform-api`). The screen shows which one listens; in dev builds, on a phone with both, its status chip is a switch to Bluetooth (`ToggleChip`, ADR 0068 point 8). Over Bluetooth it says to compare all four emoji, and "Bluetooth is off" when it is (`touchWords`, `TouchWordsTest`).
- Other features (navigation between them is `:app`'s).
- Any rule: the core decides.

## Public API
`MeetScreen(model, scanner, phoneTouch, onDone)`, `MeetViewModel(messenger, io, outlive)` (`outlive`: the scope that tells the other phone after the screen is gone).

## Commands / events
Commands: touchOffer, touched, confirmMeeting, cancelMeeting; `byCode.meetCode`/`meet` (dev only). Listens to `ContactAdded`, `MetAgain` and `MeetingChanged`.

## Ports
- **Uses:** `Messenger` (`:domain`), `QrScanner`, `PhoneTouch` (`:platform-api`).
- **Implements:** none.

## Depends on / used by
- **Depends on:** `:domain`, `:designsystem`, `:platform-api` (external: Compose, lifecycle).
- **Used by:** `:app`.

## Invariants & security guarantees
- A new code is shown before the old one expires (`aFreshCodeIsShownBeforeTheOldOneExpires`).
- Once this phone took their code, its own isn't replaced until it expires: the core holds one meeting at a time, and a new code cancels it (`theCodeStaysWhileTheyStillHaveToTakeIt`). Then both are told to start again (`whenTimeRunsOutBothAreToldToStartAgain`).
- A finished meeting uses the code up, so a new one is shown for the next person (`aMeetingUsesTheCodeUpSoTheNextPersonGetsANewOne`).
- Both taking at the same moment still meets (`whenBothTakeAtOnceTheMeetingStillCounts`).
- 🔒 A touch shows the emoji and keeps nothing until both confirm (`aTouchShowsTheEmojiAndAsks`, `theOtherPhonesHandshakeShowsTheEmojiToo`, `confirmingSecondMeetsAtOnce`); **Not them** on either phone ends it (`notThemCancelsIt`, `theirNotThemEndsItHere`), and both wait for **Start touch** (`afterNotThemItWaitsForStartTouch`, `afterTheirNotThemItWaitsToo`); time running out ends it (`aMeetingNotConfirmedInTimeEnds`); a failed confirm can be tried again (`aFailedConfirmCanBeTriedAgain`).
- **Start touch** listens again (`startTouchListensAgain`), but 🔒 keeps the meeting while one is under way (`startTouchKeepsTheCodeWhileAMeetingIsUnderWay`); the next person can touch after a meeting (`theNextPersonCanTouch`).
- 🔒 While one person is asked about or waited for, a touch by someone else is ignored (`anotherTouchCantSwapThePerson`).
- A failed code stays in the field and the reason is shown (`aBadCodeIsShown`).
- 🔒 A release build (no `byCode`) shows and takes no codes, and still meets by touch (`aReleaseBuildHasNoCodes`); a dev build does (`aDevBuildMeetsByCode`). `scripts/check-release-apk.sh` checks that the code screen's texts aren't in a release APK.
- No Android imports, no other feature (`:architecture-tests`).

## Errors
Errors are shown with `forPeople()`; nothing is thrown to the screen.

## Testing
- `src/test`: ``MeetViewModelTest`` against `FakeMessenger` (`:testing`).
- Run: `cd app && ./gradlew :feature-meet:test` (both flavours).

## Related flows & ADRs
- Flows: `docs/architecture/flows/meeting.md`, `send-message.md`.
- ADRs: 0033, 0035, 0036, 0037, 0045, 0070.
