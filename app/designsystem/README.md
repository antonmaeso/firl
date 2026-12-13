# :designsystem

> firl's theme and shared components.

**Consensus-critical:** no (an app module: every rule is in the Rust core)

## Purpose
One look for every screen, and components more than one feature needs.

## Responsibilities
- `FirlTheme`: Material 3, light/dark with the system.
- `QrCode`: a code drawn as a QR, black on white.
- `TouchPicture`: two phones held back to back.
- `ProblemText`: an error line.

**Not responsible for:**
- Screens (feature modules).

## Public API
`FirlTheme { }`, `QrCode(text)`, `qrModules(text)`, `TouchPicture()`, `ProblemText(problem)`.

## Commands / events
None.

## Ports
- **Uses:** none.
- **Implements:** none.

## Depends on / used by
- **Depends on:** none (external: Compose, ZXing core).
- **Used by:** the feature modules, `:app`.

## Invariants & security guarantees
- No Android imports.
- A meeting code fits a QR code and reads back unchanged (`aMeetingCodeReadsBack`).

## Errors
None.

## Testing
- `src/test`: `QrModulesTest` encodes a long code and decodes it with ZXing.
- Run: `cd app && ./gradlew :designsystem:test`.

## Related flows & ADRs
- Flows: `docs/architecture/flows/meeting.md`, `send-message.md`.
- ADRs: 0033, 0035, 0036.
