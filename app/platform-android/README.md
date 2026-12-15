# :platform-android

> Android implementations of `:platform-api`.

**Consensus-critical:** no (an app module: every rule is in the Rust core)

## Purpose
The one place (with `:app`) where Android classes are used, so the rest can move to Kotlin Multiplatform for iPhone.

## Responsibilities
- `ZxingQrScanner`: the ZXing camera screen (asks for the camera itself).
- `NfcTouch`: `PhoneTouch` over NFC. Whichever phone sees the other first reads, the other answers as a card (`TouchCardService`). `TouchSwap.kt` is the exchange, without Android.
- `PrefsSettings`: private shared preferences (never recovery words: they aren't kept anywhere); the appearance is also Compose state, so the theme changes at once; `welcomed` is written at once.
- `AndroidNotifier`: one notification per chat; tapping it starts the app with the chat's id.
- `FilesFolder`: the app's private `files/phone` folder.

**Not responsible for:**
- Keys and the database key: in the dev variant the core keeps software keys in its folder (K26); Keystore wrapping comes in Phase 3.

## Public API
`ZxingQrScanner()`, `NfcTouch()`, `PrefsSettings(context)`, `AndroidNotifier(context)`, `FilesFolder(context)`.

## Commands / events
None.

## Ports
- **Uses:** none.
- **Implements:** `QrScanner`, `PhoneTouch`, `Settings`, `Notifier`, `AppFolder`.

## Depends on / used by
- **Depends on:** `:platform-api` (external: activity-compose, zxing-android-embedded).
- **Used by:** `:app` only (`:architecture-tests` checks no feature imports it).

## Invariants & security guarantees
- 🔒 Nothing is offered or accepted by NFC unless the calling screen is in front, and only Android's NFC service can reach `TouchCardService`.
- 🔒 A touch gives both phones exactly what the other sent, or nothing; a stranger's commands are refused and at most 4 KB is kept (`TouchSwapTest`). It says nothing about who sent it: that is the core's to check.
- Reader mode is never switched on and off: that hung a phone's NFC service (spike S6).
- 🔒 Where private content is hidden on the lock screen, a notification only says "New message" (case B29).
- Data stays in app-private storage; the app turns backups off (`:app` manifest).

## Errors
A scan the person cancels gives `null`. A touch that didn't work gives a `TouchProblem`.

## Testing
- `src/test`: `TouchSwapTest` (the exchange, damaged, cut short, hostile).
- The rest are thin wrappers over Android, checked by hand (`docs/manual-testing.md`, B1–B2 and the T cases). Instrumented tests come with Phase 3.

## Related flows & ADRs
- Flows: `docs/architecture/flows/meeting.md`, `send-message.md`.
- ADRs: 0033, 0035, 0036, 0037, 0041.
