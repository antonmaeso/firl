# :app

> The entry point: Koin wiring, navigation, and the dev variant's core.

**Consensus-critical:** no (an app module: every rule is in the Rust core)

## Purpose
Joins the modules into an app: which implementation serves which interface, which screen follows which. Only a `dev` variant exists until the hardware-key one (Phase 3).

## Responsibilities
- `FirlApp`: starts Koin (`appModule` + the variant's `variantModule`).
- `FirlApp` also shows the `Announcer`'s news with the `Notifier`, and schedules `CatchUp` once a phone is open.
- `CatchUp`: opens the phone every 15 minutes and asks everyone for news (WorkManager, ADR 0041); the core's background work also looks in the directory then (10 s after opening, ADR 0047, ADR 0062).
- `Notices.kt`: asks to show notifications; which chat a tapped one opens.
- `MainActivity`: one activity, routes `setup` → `welcome` (a new phone nobody knows, until done or skipped) / `recovery/recover` (a recovery that needs its words again) / `chats` (`Routes.after`); `welcome` → `recovery/words`, `recovery/recover`; `chats` → `meet`, `new-chat`, `chat/{id}` → `chat/{id}/details`; `people` → `person/{id}`; `you` → `recovery/words`, `recovery/recover`. `chats`, `people` and `you` have the tab bar under them; Back from the other two leads to `chats`. When the words or a recovery are done it goes back to `you` if they came from there, else to `chats` alone, and sets `Settings.welcomed`.
- `SecureWindow` (`Secure.kt`): `FLAG_SECURE` while a screen with recovery words is shown (`Routes.secure`: the words and Recover screens), put back as it was afterwards.
- `src/dev`: `DevPhoneOpener` opens a phone with software keys (`FirlNode.openDev`), and the core for phones in `src/dev/jniLibs` (built by `scripts/build-android.sh`, not committed).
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
- Only a `dev` variant: software keys, pasted/scanned codes (ADR 0033, 0036). It must never be published.
- If Android closed the app but kept its screens, it starts from set-up: the other screens need the open phone (case B32).
- 🔒 Started from outside, it opens nothing but something shaped like a chat's id (`onlyAChatsIdIsOpened`).
- 🔒 The screens that show recovery words (the words and Recover screens) can't be screenshotted or recorded, and show blank in the recent apps (`screensWithRecoveryWordsAreSecure`; case O2).
- No backups or device transfer of the app's data (`res/xml/no_backup.xml`, K26).

## Errors
Opening fails with `CANNOT_START` and is shown on the set-up screen.

## Testing
- `src/test`: `RoutesTest` (also where a phone just opened goes, and which screens are secure), `NoticesTest`.
- Whole app: `cd app && ./gradlew assembleDevDebug`; on two real phones: `scripts/phone-tests.py` (`docs/testing.md`) and cases B1–B11 and O1–O14 in `docs/manual-testing.md`.

## Related flows & ADRs
- Flows: `docs/architecture/flows/meeting.md`, `send-message.md`, `onboarding.md`, `recovery-qr.md`.
- ADRs: 0033, 0035, 0036, 0041, 0062.
