# :platform-android

> Android implementations of `:platform-api`.

**Consensus-critical:** no (an app module: every rule is in the Rust core)

## Purpose
The one place (with `:app`) where Android classes are used, so the rest can move to Kotlin Multiplatform for iPhone.

## Responsibilities
- `ZxingQrScanner`: the ZXing camera screen (asks for the camera itself).
- `PrefsSettings`: private shared preferences.
- `FilesFolder`: the app's private `files/phone` folder.

**Not responsible for:**
- Keys and the database key: in the dev variant the core keeps software keys in its folder (K26); Keystore wrapping comes in Phase 3.

## Public API
`ZxingQrScanner()`, `PrefsSettings(context)`, `FilesFolder(context)`.

## Commands / events
None.

## Ports
- **Uses:** none.
- **Implements:** `QrScanner`, `Settings`, `AppFolder`.

## Depends on / used by
- **Depends on:** `:platform-api` (external: activity-compose, zxing-android-embedded).
- **Used by:** `:app` only (`:architecture-tests` checks no feature imports it).

## Invariants & security guarantees
- Data stays in app-private storage; the app turns backups off (`:app` manifest).

## Errors
A scan the person cancels gives `null`.

## Testing
- No unit tests yet: thin wrappers over Android, checked by hand (`docs/manual-testing.md`, B1–B2). Instrumented tests come with Phase 3.

## Related flows & ADRs
- Flows: `docs/architecture/flows/meeting.md`, `send-message.md`.
- ADRs: 0033, 0035, 0036.
