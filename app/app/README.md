# :app

> The entry point: Koin wiring, navigation, and each flavour's core.

**Consensus-critical:** no (an app module: every rule is in the Rust core)

## Purpose
Joins the modules into an app: which implementation serves which interface, which screen follows which. Two flavours (ADR 0070): `dev` (software keys allowed, meeting by code, the test relay) and `hardware`, the release one, built against the core without `dev`. Both keep a new phone's keys in the Android Keystore (ADR 0060): `hardware` under `KeyPolicy.RELEASE`, `dev` under the looser `KeyPolicy.dev`.

## Responsibilities
- `ZxingQrScanner` (dev) / `NoQrScanner` (release): the `QrScanner`; release builds scan nothing and hold no camera library (ADR 0068 point 12).
- `FirlApp`: turns on `SecureScreens` and starts Koin (`appModule` + the variant's `variantModule`).
- `TEST_TAGS_AS_IDS` (per flavour): dev shows Compose test tags as view ids for the Maestro flows (`e2e/`); release doesn't (`HardwareVariantTest`).
- `SecureScreens`: `FLAG_SECURE` on every activity's window (the scanner's too; Compose dialogs inherit it), when the flavour's `SECURE_SCREENS` says so: always in `hardware`, never in `dev`, whose screenshots the phone tests read.
- `FirlApp` also shows the `Announcer`'s news with the `Notifier`, and schedules `CatchUp` once a phone is open.
- `DebugNotes.kt` (ADR 0081): the `DebugLog` in the no-backup folder (`debugLogFor`, its first line the build, Android version and phone model), `noteCrashes` (a crash's types and code locations, then Android's handler as before), `NotedOpener` (whether the phone opened, or the problem's kind). `FirlApp` notes each start, `CatchUp` each turn's outcome.
- `CatchUp`: opens the phone every 15 minutes and asks everyone for news (WorkManager, ADR 0041); the core's background work also looks in the directory then (10 s after opening, ADR 0047, ADR 0062).
- `UnlockingMessenger`: the `Messenger` the screens get. **Confirm** of a meeting waits for the unlock prompt and goes on by itself once unlocked (K134, with `withUnlock`). After an unlock, `MainActivity` catches up, which sends messages that waited for the key at once.
- `Notices.kt`: asks to show notifications; which chat a tapped one opens.
- `MainActivity`: one activity, routes `setup` → `welcome` (a new phone nobody knows, until done or skipped) / `recovery/recover` (a recovery that needs its words again) / `chats` (`Routes.after`); `welcome` → `recovery/words`, `recovery/recover`; `chats` → `meet`, `new-chat`, `chat/{id}` → `chat/{id}/details`; `people` → `person/{id}`; `you` → `recovery/words`, `recovery/recover`. `chats`, `people` and `you` have the tab bar under them; Back from the other two leads to `chats`. When the words or a recovery are done it goes back to `you` if they came from there, else to `chats` alone, and sets `Settings.welcomed`.
- `SecureWindow` (`Secure.kt`): `FLAG_SECURE` while a screen with recovery words is shown (`Routes.secure`: the words and Recover screens), put back as it was afterwards.
- Manifest: internet only (the camera is asked for by the scanner), backups and device transfer off, the label from the flavour ("firl dev", "firl").
- `HardwarePhone.kt`: `openHardwarePhone(context, folder, policy, unlock, relay)` opens the identity key (`KeystoreSigner`) and the storage key (`KeystoreDbKey`) and calls `FirlNode.open` (ADR 0060); after the unlock window, `withUnlock` waits (up to two minutes) for the person to unlock at the prompt and tries again, and says "unlock the phone, then tap Start" if they dismiss it or don't answer; `SignerKey` hands the `DeviceSigner` to the core as its `HardwareKey`; `cannotStart` turns the ways opening fails into `FirlProblem(CANNOT_START)`.
- `ProvidePhotos`: gives every `Avatar` contacts' photos (`Messenger.photo`, read again on `ContactAdded`, `MetAgain`, `ContactRemoved`) and the decoder (`Photos.decode`); `AppModule` builds `PhoneSession` with the owner's name and photo from `Settings` (ADR 0065).
- `MainActivity` shows the phone's unlock prompt (`UnlockPrompt`) whenever `UnlockState.needed`.
- `src/dev`: `DevPhoneOpener` opens a new install with Keystore keys under `KeyPolicy.dev` (software allowed for emulators; an unlock asked only with a screen lock), and an install from before ADR 0060 (it has a `secrets` file) with its software keys (`FirlNode.openDev`, K135), as it does a folder where the phone tests put `e2e-software-keys` (`usesSoftwareKeys`, `DevVariantTest`); it passes the dev library's meeting by code to `FirlMessenger` (`DevCodeCalls`). Phones meet over Bluetooth or, if switched to it, NFC (`CarrierTouch`). Its bindings are `core/target/kotlin`, its core for phones `src/dev/jniLibs`.
- `src/dev`, `FileTouch`: stands in for the radio on an emulator when `files/phone/e2e-touch/` exists (flows tagged `by-touch`); `check-release-apk.sh` proves release builds lack it.
- `src/hardware` (release): `HardwarePhoneOpener` opens the phone with Keystore keys under `KeyPolicy.RELEASE` (hardware only, a screen lock required; ADR 0060) and has no default relay (left empty, the phone connects only directly, without a relay) unless the build carries one (`BuildConfig.DEFAULT_RELAY` from `FIRL_DEFAULT_RELAY`: n0's public European relay in the friends build, ADR 0080). Phones meet over Bluetooth only (`BleTouch`, ADR 0068 point 13; `meetingIsOverBluetooth`). Its bindings are `core/target/kotlin-release`, its core `src/hardware/jniLibs` (without `dev`). Bindings and cores are written by `scripts/build-android.sh`, not committed.
- Release build type: shrunk by R8 without renaming (`proguard-rules.pro`: JNA and UniFFI kept whole); signed with the release key when `FIRL_RELEASE_KEYSTORE` and its passwords are in the environment (the friends build, ADR 0080), else with the debug key (K151). `FIRL_VERSION_CODE`/`FIRL_VERSION_NAME` set the version.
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
- **Depends on:** everything (external: Koin, navigation, androidx.work; dev builds only: zxing-android-embedded, for `ZxingQrScanner`).
- **Used by:** —

## Invariants & security guarantees
- The `dev` flavour (software keys allowed, pasted/scanned codes, meetings without attestation, the test relay; ADR 0033, 0036, 0060) must never be published. 🔒 The release APK (`hardwareRelease`) holds none of it: no dev calls or test relay in its core, no dev opener, dev bindings or code screen in its code (`scripts/check-release-apk.sh`, CI; ADR 0070).
- 🔒 A release build opens a phone only with a hardware key under `KeyPolicy.RELEASE`, and its core refuses a key whose attestation doesn't pass (ADR 0060; `HardwareVariantTest.theReleasePolicyIsUsed`).
- 🔒 Release builds block screenshots, screen recording and the Recents preview (`screensAreSecure`; manual R2).
- If Android closed the app but kept its screens, it starts from set-up: the other screens need the open phone (case B32).
- 🔒 Started from outside, it opens nothing but something shaped like a chat's id (`onlyAChatsIdIsOpened`).
- 🔒 The screens that show recovery words (the words and Recover screens) can't be screenshotted or recorded, and show blank in the recent apps (`screensWithRecoveryWordsAreSecure`; case O2).
- 🔒 No backups or device transfer of the app's data (`res/xml/no_backup.xml`, K26): `BackupIsOffTest`, and the release APK's merged manifest in `scripts/check-release-apk.sh`. The storage key is in the no-backup files, wrapped by a key that can't leave the phone (ADR 0060).
- 🔒 Each refusal of the hardware key reaches the core as its own `KeyException` (`eachRefusalBecomesTheCoresOwn`).

## Errors
Opening fails with `CANNOT_START` and is shown on the set-up screen.

## Testing
- `src/test`: `RoutesTest` (also where a phone just opened goes, and which screens are secure), `NoticesTest`, `NotedOpenerTest`, `SignerKeyTest`, `BackupIsOffTest`, `WithUnlockTest`, `UnlockingMessengerTest`. `src/testHardware`: `HardwareVariantTest` (secure screens, no default relay, the release key policy).
- Whole app: `cd app && ./gradlew assembleDevDebug assembleHardwareRelease`, then `scripts/check-release-apk.sh`; on two real phones: `scripts/phone-tests.py` (`docs/testing.md`) and the B and H cases and O1–O14 in `docs/manual-testing.md`; the release build: the R cases.

## Related flows & ADRs
- Flows: `docs/architecture/flows/meeting.md`, `send-message.md`, `app-restart.md`, `onboarding.md`, `recovery-qr.md`.
- ADRs: 0033, 0035, 0036, 0041, 0060, 0062, 0070, 0081.
