# :platform-api

> Interfaces to what only the phone itself can do.

**Consensus-critical:** no (an app module: every rule is in the Rust core)

## Purpose
Features must not import Android (PLAN.md 17.5), but they need the camera, settings and a folder. They use these interfaces; `:platform-android` implements them.

## Responsibilities
- `QrScanner`: open the camera and get a code back.
- `PhoneTouch`: swap a few hundred bytes with a phone held against this one.
- `Settings`: the relay address, light/dark/system (`Appearance`), the owner's own name (this phone only) and whether the welcome was done.
- `Notifier`: tells the person about messages while they look elsewhere.
- `AppFolder`: where the phone's data lives.

**Not responsible for:**
- Implementations (`:platform-android`).
- Later ports from PLAN.md 17.5 (`DeviceSigner`, `BleTransport`, `PushService`, `DbKeyProvider`) arrive with their phases.

## Public API
- `QrScanner.rememberScan(onCode)` (composable).
- `PhoneTouch.rememberTouch(attempt, mine, onTheirs, onProblem)` (composable) gives a `TouchState`; a new `attempt` starts listening again from scratch; `TouchProblem`.
- `Settings.relayUrl`, `Settings.appearance`, `Settings.ownName`, `Settings.welcomed`; `Appearance` (`SYSTEM`, `LIGHT`, `DARK`; `isDark(systemDark)`, `fromName(name)`).
- `Notifier.show(chatId, title, text)`, `clear(chatId)`.
- `AppFolder.path()`.

## Commands / events
None.

## Ports
- **Uses:** none.
- **Implements:** none (defines them).

## Depends on / used by
- **Depends on:** none (external: Compose runtime).
- **Used by:** `:platform-android`, the feature modules, `:app`.

## Invariants & security guarantees
- No Android imports (`:architecture-tests`).

## Errors
None.

## Testing
- Interfaces only; their implementations are tested through the app (`docs/manual-testing.md`, B cases).

## Related flows & ADRs
- Flows: `docs/architecture/flows/meeting.md`, `send-message.md`.
- ADRs: 0033, 0035, 0036, 0037, 0041.
