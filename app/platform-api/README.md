# :platform-api

> Interfaces to what only the phone itself can do.

**Consensus-critical:** no (an app module: every rule is in the Rust core)

## Purpose
Features must not import Android (PLAN.md 17.5), but they need the camera, settings, a folder and the phone's secure hardware. They use these interfaces; `:platform-android` implements them.

## Responsibilities
- `QrScanner`: open the camera and get a code back.
- `PhoneTouch`: swap a few hundred bytes with a phone held against this one.
- `NearbyTouch`: the same swap over Bluetooth LE with phones held close together: how phones meet (ADR 0068).
- `PhotoPicker`: the owner picks their photo; it comes back as a small square JPEG (ADR 0065).
- `Settings`: the relay address, light/dark/system (`Appearance`), the owner's own name and photo (sent only to each person met, ADR 0065), whether the welcome was done, and in dev builds, whether a phone with NFC meets over Bluetooth (`meetByBluetooth`, ADR 0068).
- `Notifier`: tells the person about messages while they look elsewhere.
- `AppFolder`: where the phone's data lives.
- `DeviceSigner` (ADR 0060): the identity key in secure hardware: its public key, attestation chain, where it lives (`KeyProtectionLevel`), and DER signatures; `SignerException` (`NEEDS_AUTH`, `CANCELLED`, `KEY_INVALIDATED`, `UNAVAILABLE`), `UnsupportedPhoneException`.
- `DbKeyProvider` (ADR 0060, K26): the 32-byte storage key, kept wrapped by a hardware key.
- `KeyUnlock` (ADR 0060): whether a signature waits for the person to unlock (`needed`), and `unlocked()`.
- `TextSharer` (ADR 0081): hands text to an app the person picks (the debug log).

**Not responsible for:**
- Implementations (`:platform-android`).
- Later ports from PLAN.md 17.5 (`BleTransport`, `PushService`) arrive with their phases.

## Public API
- `QrScanner.rememberScan(onCode)` (composable).
- `PhoneTouch.rememberTouch(attempt, mine, onTheirs, onProblem)` (composable) gives a `TouchState` (`READY`, `SWITCHED_OFF`, `MISSING`, `NEEDS_PERMISSION`); a new `attempt` starts listening again from scratch (and asks again for a permission refused); `TouchProblem` (`BROKEN`, `NOT_READY`, and over Bluetooth `TOO_FAR`, `CROWDED`).
- `TouchLog` (`note(step, number)`) and `TouchStep`: the steps of a Bluetooth touch for the debug log, fixed names and numbers only (ADR 0081); `TouchLog.NONE`.
- `NearbyTouch`: a `PhoneTouch` (ADR 0068). `PhoneTouch.byBluetooth`, `canChoose` (a dev build on a phone with NFC and Bluetooth LE) and `choose(bluetooth)`.
- `PhotoPicker.rememberPick(onPhoto, onProblem)` (composable).
- `Settings.relayUrl`, `Settings.appearance`, `Settings.ownName`, `Settings.ownPhoto`, `Settings.welcomed`, `Settings.meetByBluetooth`; `Appearance` (`SYSTEM`, `LIGHT`, `DARK`; `isDark(systemDark)`, `fromName(name)`).
- `Notifier.show(chatId, title, text)`, `clear(chatId)`.
- `AppFolder.path()`.
- `DeviceSigner.publicKey`, `attestationChain`, `protection`, `sign(message)`; `KeyProtectionLevel` (`STRONGBOX`, `TRUSTED_ENVIRONMENT`, `SOFTWARE`).
- `DbKeyProvider.storageKey()`.
- `KeyUnlock.needed` (`StateFlow<Boolean>`), `unlocked()`.
- `TextSharer.share(title, text)`.

## Commands / events
None.

## Ports
- **Uses:** none.
- **Implements:** none (defines them).

## Depends on / used by
- **Depends on:** none (external: Compose runtime, kotlinx-coroutines for `StateFlow`).
- **Used by:** `:platform-android`, the feature modules, `:app`.

## Invariants & security guarantees
- No Android imports (`:architecture-tests`).
- 🔒 `DeviceSigner.sign` never waits for the person: a key that needs an unlock throws `NEEDS_AUTH` at once (the core signs with its lock held).

## Errors
None.

## Testing
- Interfaces only; their implementations are tested in `:platform-android` (`KeyRulesTest`) and through the app (`docs/manual-testing.md`, B and H cases).

## Related flows & ADRs
- Flows: `docs/architecture/flows/meeting.md`, `send-message.md`, `app-restart.md`.
- ADRs: 0033, 0035, 0036, 0037, 0041, 0060, 0068, 0081.
