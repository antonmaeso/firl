# :platform-android

> Android implementations of `:platform-api`.

**Consensus-critical:** no (an app module: every rule is in the Rust core)

## Purpose
The one place (with `:app`) where Android classes are used, so the rest can move to Kotlin Multiplatform for iPhone.

## Responsibilities
- `NfcTouch` (dev only, `src/dev`, with its permission and card service; ADR 0068 point 13): `PhoneTouch` over NFC. Whichever phone sees the other first reads, the other answers as a card (`TouchCardService`). `TouchSwap.kt` is the exchange, without Android.
- `CarrierTouch(context, settings, log)`: the `PhoneTouch` of dev builds (`src/dev`): `BleTouch`, or NFC if the person switched to it (`Settings.meetByBluetooth`, ADR 0068 points 8 and 13). Release builds use `BleTouch` itself. Never both at once.
- `BleTouch`: `NearbyTouch` over Bluetooth LE, how phones meet (ADR 0068). Each phone advertises a random tag (16-bit service data `0xF1A7`, at the lowest power) and scans; the phone with the smaller tag dials the one that is close (`BleSwap.kt`: the advert, the frames, the chunks, and which phones are close: a path loss of at most 50 dB over 3 seconds, about 10 cm). The dialled phone's GATT service has two characteristics, `SEND` and `GET`, for chunks of 180 bytes. Asks for Bluetooth permissions when the screen opens and at each new attempt (`NEEDS_PERMISSION`). A dial ends within 10 s and goes on without the MTU answer after 1.5 s (`DialSteps`); too far or crowded is told to the screen once each time it changes (`Nearby.notice`); Bluetooth switched off or on while the screen is shown is followed (`SWITCHED_OFF`, then a new session); the advert is stopped with the callback that started it. Every step goes to a `TouchLog` (the app's debug log), with the loudest phone's path loss every 2 s. The dialled phone hands over the dialler's touch only after the dialler has read its own whole, and accepts `ANSWER_MARGIN_DB` more loss; the dialler waits `RETRY_AFTER_MS` after a failed dial.
- `AndroidPhotoPicker`: `PhotoPicker` over Android's photo picker (no permission); `Photos.square` makes the picked image a 256 × 256 JPEG of ≤ 32 KiB without its metadata, `Photos.decode` reads a sent JPEG for the screen, scaled down (ADR 0065).
- `PrefsSettings`: private shared preferences (the own photo as Base64) (never recovery words: they aren't kept anywhere); the appearance is also Compose state, so the theme changes at once; `welcomed` is written at once.
- `AndroidNotifier`: one notification per chat; tapping it starts the app with the chat's id.
- `AndroidTextSharer`: Android's share sheet (`ACTION_SEND`, plain text); nothing leaves unless the person picks an app.
- `FilesFolder`: the app's private `files/phone` folder.
- `KeystoreSigner` (`DeviceSigner`, ADR 0060): the identity key `firl.identity.1`, P-256 in StrongBox if the phone has it, else the TEE, made with the attestation challenge `firl/identity/1`; usable for `KeyPolicy.unlockWindowSeconds` (300) after the person unlocks (strong biometrics or the screen lock); a software-backed key is deleted and refused unless the policy allows it (dev). `UserNotAuthenticatedException` → `NEEDS_AUTH` (and asks `UnlockState`), `KeyPermanentlyInvalidatedException` → `KEY_INVALIDATED`.
- `KeystoreDbKey` (`DbKeyProvider`, K26): 32 random bytes in `noBackupFilesDir/storage.key`, wrapped by the AES-256-GCM key `firl.storage.1` (StrongBox, else TEE; no unlock needed, so catching up works in the background); format in `WrappedKey`.
- `UnlockState` (`KeyUnlock`) and `UnlockPrompt`: the phone's BiometricPrompt (strong biometrics or the device credential; on Android 9 biometrics only), not shown again for a minute after it was dismissed. It counts `asks` and `unlocks`, and `answer(unlocksBefore, timeoutMillis)` waits for the prompt to be answered and says whether the person unlocked; `personAsked()` forgets a dismissal when the person themselves starts something.
- `KeyPolicy`: `RELEASE` (hardware only, screen lock required) or `dev(phoneHasScreenLock)` (software allowed; unlock only with a screen lock). `KeyRules.kt` holds what needs no Android (policy, SEC1 encoding, the wrapped-key format, the unlock state).

**Not responsible for:**
- Checking attestations (the core's `firl-attest`); deciding which `KeyPolicy` a build uses (`:app`'s variant).

## Public API
`BleTouch(log)`, `AndroidPhotoPicker()`, `Photos`, `PrefsSettings(context)`, `AndroidNotifier(context)`, `AndroidTextSharer(context)`, `FilesFolder(context)`, `KeystoreSigner.open(context, policy, unlock)`, `KeystoreDbKey(context, policy)`, `UnlockState()`, `UnlockPrompt.show(activity, unlock)`, `KeyPolicy`, `hasScreenLock(context)`, `ATTESTATION_CHALLENGE`, `sec1Uncompressed`, `WrappedKey`; dev only: `NfcTouch()`, `CarrierTouch(context, settings, log)`.

## Commands / events
None.

## Ports
- **Uses:** none.
- **Implements:** `PhoneTouch`, `PhotoPicker`, `TextSharer`, `Settings`, `Notifier`, `AppFolder`, `DeviceSigner`, `DbKeyProvider`, `KeyUnlock`.

## Depends on / used by
- **Depends on:** `:platform-api` (external: activity-compose).
- **Used by:** `:app` only (`:architecture-tests` checks no feature imports it).

## Invariants & security guarantees
- 🔒 A release build holds no NFC (`scripts/check-release-apk.sh`). In dev builds nothing is offered or accepted by NFC unless the calling screen is in front, and only Android's NFC service can reach `TouchCardService`.
- 🔒 Bluetooth: nothing is advertised or scanned unless **Meet someone** is in front; a phone is met only when it was seen close (path loss ≤ 50 dB (about 10 cm) over 3 s, from at least 2 readings) and it is the only close firl phone; a chunk out of order or a frame that doesn't check is refused (`BleSwapTest`). Closeness is a guard, not a proof: the emoji are the check (K200).
- 🔒 A touch gives both phones exactly what the other sent, or nothing; a stranger's commands are refused and at most 4 KB is kept (`TouchSwapTest`). It says nothing about who sent it: that is the core's to check.
- Reader mode is never switched on and off: that hung a phone's NFC service (spike S6).
- 🔒 Where private content is hidden on the lock screen, a notification only says "New message" (case B29).
- Data stays in app-private storage; the app turns backups off (`:app` manifest).
- 🔒 Release policy refuses software keys and phones without a screen lock; dev allows both (`releaseRefusesSoftwareKeysAndDevAllowsThem`). The challenge is the core's (`theChallengeIsTheCoresOwn`). The private keys never leave the keystore; nothing here logs a key or the storage key.
- The wrapped storage key is read back only in its own format (`aWrappedKeyIsReadBackAndNothingElseIs`); public keys are always 65 bytes (`pointsBecomeSixtyFiveBytes`); a dismissed prompt isn't shown again at once (`aDismissedPromptIsNotShownAgainAtOnce`).

## Errors
A scan the person cancels gives `null`. A touch that didn't work gives a `TouchProblem`. Keys: `UnsupportedPhoneException` (no secure hardware or no screen lock, as the policy asks; the set-up screen shows it), `SignerException`.

## Testing
- `src/test`, and `src/testDev` for NFC: `TouchSwapTest` (the exchange, damaged, cut short, hostile), `BleSwapTest` (adverts, frames, chunks in order, closeness, what the screen is told, a dial that never gets its MTU answer), `CarrierChoiceTest` (NFC or Bluetooth), `KeyRulesTest` (key policy, encodings, unlock state). `BleTouch`'s GATT calls are checked on phones (T20–T28, `scripts/phone-tests.py --bluetooth`, K201).
- The rest are thin wrappers over Android, checked by hand (`docs/manual-testing.md`, B1–B2, the T cases and the H cases for the Keystore). Instrumented tests come with Phase 3.

## Related flows & ADRs
- Flows: `docs/architecture/flows/meeting.md`, `send-message.md`, `app-restart.md`.
- ADRs: 0033, 0035, 0036, 0037, 0041, 0060, 0068.
