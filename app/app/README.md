# :app

> The entry point: Koin wiring, navigation, and the dev variant's core.

**Consensus-critical:** no (an app module: every rule is in the Rust core)

## Purpose
Joins the modules into an app: which implementation serves which interface, which screen follows which. Only a `dev` variant exists until the release one (roadmap 3.3, K132); it already keeps its keys in the Android Keystore (ADR 0060).

## Responsibilities
- `FirlApp`: starts Koin (`appModule` + the variant's `variantModule`).
- `FirlApp` also shows the `Announcer`'s news with the `Notifier`, and schedules `CatchUp` once a phone is open.
- `CatchUp`: opens the phone every 15 minutes and asks everyone for news (WorkManager, ADR 0041).
- `Notices.kt`: asks to show notifications; which chat a tapped one opens.
- `MainActivity`: one activity, routes `setup` → `chats` → `meet`, `new-chat`, `chat/{id}` → `chat/{id}/details`; `people` → `person/{id}`. `chats`, `people` and `you` have the tab bar under them; Back from the other two leads to `chats`.
- `HardwarePhone.kt`: `openHardwarePhone(context, folder, policy, unlock, relay)` opens the identity key (`KeystoreSigner`) and the storage key (`KeystoreDbKey`) and calls `FirlNode.open` (ADR 0060); `SignerKey` hands the `DeviceSigner` to the core as its `HardwareKey`.
- `MainActivity` shows the phone's unlock prompt (`UnlockPrompt`) whenever `UnlockState.needed`.
- `src/dev`: `DevPhoneOpener` opens a new install with Keystore keys under `KeyPolicy.dev` (software allowed for emulators; an unlock asked only with a screen lock), and an install from before ADR 0060 (it has a `secrets` file) with its software keys (`FirlNode.openDev`, K135); and the core for phones in `src/dev/jniLibs` (built by `scripts/build-android.sh`, not committed).
- Manifest: internet only (the camera is asked for by the scanner), backups off.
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
- **Implements:** `PhoneOpener` (dev).

## Depends on / used by
- **Depends on:** everything (external: Koin, navigation, androidx.work).
- **Used by:** —

## Invariants & security guarantees
- Only a `dev` variant: software keys allowed, pasted/scanned codes, meetings without attestation (ADR 0033, 0036, 0060). It must never be published.
- If Android closed the app but kept its screens, it starts from set-up: the other screens need the open phone (case B32).
- 🔒 Started from outside, it opens nothing but something shaped like a chat's id (`onlyAChatsIdIsOpened`).
- No backups or device transfer of the app's data (`res/xml/no_backup.xml`); the storage key is in the no-backup files, wrapped by a key that can't leave the phone (ADR 0060).
- 🔒 Each refusal of the hardware key reaches the core as its own `KeyException` (`eachRefusalBecomesTheCoresOwn`).

## Errors
Opening fails with `CANNOT_START` and is shown on the set-up screen.

## Testing
- `src/test`: `RoutesTest`, `NoticesTest`, `SignerKeyTest`.
- Whole app: `cd app && ./gradlew assembleDevDebug`; on two real phones: `scripts/phone-tests.py` (`docs/testing.md`) and cases B1–B11 in `docs/manual-testing.md`.

## Related flows & ADRs
- Flows: `docs/architecture/flows/meeting.md`, `send-message.md`.
- ADRs: 0033, 0035, 0036, 0041, 0060.
