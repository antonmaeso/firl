# :feature-meet

> Meeting in person (dev: codes swapped by touch, ADR 0037, or shown as QR, scanned or pasted, ADR 0033).

**Consensus-critical:** no (an app module: every rule is in the Rust core)

## Purpose
One feature of the prototype app (fast track B.3): its screens and view models.

## Responsibilities
- `MeetScreen` + `MeetViewModel`: shows this phone's code (a fresh one every 90 s, codes last 2 min), scans or takes a pasted code, reports "Met …" or waits for the other side, which completes the meeting. While it waits, the code stays and the time left is shown.

- `MeetScreen` opens on the touch screen; QR and paste are behind **Use a code instead**, and come first only on a phone without NFC.
- Shows the three steps of meeting by touch (`MeetStep`), as in the mockups (`docs/design/`): touch, confirm, and finish, with who still has to confirm.
- **Start touch** starts NFC listening again by hand (`touchAttempt`), with a fresh code unless a meeting is under way. NFC also listens without it, while the screen is shown.
- By touch: gives a fresh code for every touch, asks "Is this …?" and takes their code only after **Confirm**.

**Not responsible for:**
- NFC itself (`PhoneTouch`, `:platform-api`).
- Other features (navigation between them is `:app`'s).
- Any rule: the core decides.

## Public API
`MeetScreen(model, scanner, phoneTouch, onDone)`, `MeetViewModel(messenger)`.

## Commands / events
Command: meet. Listens to `ContactAdded` and `MetAgain`.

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
- 🔒 A touch takes nothing until the person confirms (`aTouchAsksFirst`, `notThemDropsIt`, `askingEndsWithTheCode`).
- **Start touch** clears the problem and gives a fresh code (`startTouchListensAgainWithAFreshCode`), but 🔒 keeps the code while a meeting is under way (`startTouchKeepsTheCodeWhileAMeetingIsUnderWay`).
- 🔒 While one person is asked about or waited for, a touch by someone else is ignored (`anotherTouchCantSwapThePerson`).
- A failed code stays in the field and the reason is shown (`aBadCodeIsShown`).
- No Android imports, no other feature (`:architecture-tests`).

## Errors
Errors are shown with `forPeople()`; nothing is thrown to the screen.

## Testing
- `src/test`: ``MeetViewModelTest`` against `FakeMessenger` (`:testing`).
- Run: `cd app && ./gradlew :feature-meet:test`.

## Related flows & ADRs
- Flows: `docs/architecture/flows/meeting.md`, `send-message.md`.
- ADRs: 0033, 0035, 0036, 0037.
