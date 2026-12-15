# :app

> The entry point: Koin wiring, navigation, and each flavour's core.

**Consensus-critical:** no (an app module: every rule is in the Rust core)

## Purpose
Joins the modules into an app: which implementation serves which interface, which screen follows which. Two flavours (ADR 0070): `dev` (software keys, meeting by code, the test relay) and `hardware`, the release one, built against the core without `dev`.

## Responsibilities
- `FirlApp`: turns on `SecureScreens` and starts Koin (`appModule` + the variant's `variantModule`).
- `SecureScreens`: `FLAG_SECURE` on every activity's window (the scanner's too; Compose dialogs inherit it), when the flavour's `SECURE_SCREENS` says so: always in `hardware`, never in `dev`, whose screenshots the phone tests read.
- `FirlApp` also shows the `Announcer`'s news with the `Notifier`, and schedules `CatchUp` once a phone is open.
- `CatchUp`: opens the phone every 15 minutes and asks everyone for news (WorkManager, ADR 0041).
- `Notices.kt`: asks to show notifications; which chat a tapped one opens.
- `MainActivity`: one activity, routes `setup` → `chats` → `meet`, `new-chat`, `chat/{id}` → `chat/{id}/details`; `people` → `person/{id}`. `chats`, `people` and `you` have the tab bar under them; Back from the other two leads to `chats`.
- `src/dev`: `DevPhoneOpener` opens a phone with software keys (`FirlNode.openDev`) and passes the dev library's meeting by code to `FirlMessenger` (`DevCodeCalls`); its bindings are `core/target/kotlin`, its core for phones `src/dev/jniLibs`.
- `src/hardware` (release): `HardwarePhoneOpener`, which can't open a phone until hardware keys exist (K150) and has no default relay; its bindings are `core/target/kotlin-release`, its core `src/hardware/jniLibs` (without `dev`). Bindings and cores are written by `scripts/build-android.sh`, not committed.
- Release build type: signed with the debug key for now (K151), not shrunk (K152).
- Manifest: internet only (the camera is asked for by the scanner), backups and device transfer off, the label from the flavour ("firl dev", "firl").
- Launcher icon: an adaptive icon (`res/mipmap-anydpi-v26/ic_launcher*.xml`) with a navy ground, the "Lean in" mark as vector foreground (`res/drawable/ic_launcher_foreground.xml`: two phones leaning in to touch, the shared corner gold) and a one-colour layer for themed icons. Colours are `FirlPalette`'s.

**Not responsible for:**
- Screens (feature modules).
- Any rule.

## Public API
`Routes`, `appModule`, `variantModule`.

## Commands / events
None of its own.

## Ports
- **Uses:** all of `:platform-api` through `:platform-android`; `PhoneOpener` (`:domain`).
- **Implements:** `PhoneOpener` (dev: `DevPhoneOpener`; release: `HardwarePhoneOpener`), `DevCodeCalls` (dev).

## Depends on / used by
- **Depends on:** everything (external: Koin, navigation, androidx.work).
- **Used by:** —

## Invariants & security guarantees
- The `dev` flavour (software keys, pasted/scanned codes, the test relay; ADR 0033, 0036) must never be published. 🔒 The release APK (`hardwareRelease`) holds none of it: no dev calls or test relay in its core, no dev opener, dev bindings or code screen in its code (`scripts/check-release-apk.sh`, CI; ADR 0070).
- 🔒 Release builds block screenshots, screen recording and the Recents preview (`screensAreSecure`; manual R2).
- If Android closed the app but kept its screens, it starts from set-up: the other screens need the open phone (case B32).
- 🔒 Started from outside, it opens nothing but something shaped like a chat's id (`onlyAChatsIdIsOpened`).
- 🔒 No backups or device transfer of the app's data (`res/xml/no_backup.xml`, K26): `BackupIsOffTest`, and the release APK's merged manifest in `scripts/check-release-apk.sh`.

## Errors
Opening fails with `CANNOT_START` and is shown on the set-up screen.

## Testing
- `src/test`: `RoutesTest`, `NoticesTest`, `BackupIsOffTest`. `src/testHardware`: `HardwareVariantTest` (secure screens, no default relay, can't open a phone yet).
- Whole app: `cd app && ./gradlew assembleDevDebug assembleHardwareRelease`, then `scripts/check-release-apk.sh`; on two real phones: `scripts/phone-tests.py` (`docs/testing.md`) and the B cases in `docs/manual-testing.md`; the release build: the R cases.

## Related flows & ADRs
- Flows: `docs/architecture/flows/meeting.md`, `send-message.md`.
- ADRs: 0033, 0035, 0036, 0041, 0070.
