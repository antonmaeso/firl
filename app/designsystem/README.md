# :designsystem

> firl's theme and shared components.

**Consensus-critical:** no (an app module: every rule is in the Rust core)

## Purpose
One look for every screen, and components more than one feature needs.

## Responsibilities
- `FirlTheme`: Material 3 in navy, maroon and gold on warm paper; Fraunces
  headings over Inter text; light or dark (`FirlTheme(dark)`, the system's
  by default; `:app` passes the person's choice). `FirlTheme.colors`
  adds what Material has no slot for (bars, gold trim, bubbles).
- `FirlFrame`: the app's frame (bar colour behind the system bars, paper inside).
- `FirlTopBar`, `BarAction`: a navy title bar with a gold line under it, and a
  pill action for it.
- `FirlTabs`: the navy bar at the bottom: Chats, People, You.
- `MessageBubble`: one message, maroon when mine, paper when theirs; `BubbleTone` colours mine by how far it got (gold: no other phone has it yet; gold edge: only some; red edge: not sent), and it can be tapped.
- `Avatar`: a person's photo (given, or by `personId` through `LocalPersonPhoto`, decoded by `LocalPhotoDecoder`, both provided by `:app`; ADR 0065), else a first letter in a circle, the same tint for the same name.
- `QrCode`: a code drawn as a QR, black on white.
- `TouchPicture`: two phones held together.
- `Steps`: how far someone is, e.g. touch, confirm, finish.
- `NoteCard`, `DevNote`, `StatusChip`: an explanation, something only the dev build does, a state. `ToggleChip`: a state chip that is also a switch (the whole chip toggles; read as one switch).
- `WideButton`, `WideOutlinedButton`: a screen's choices, full width.
- `FirlIcons`: the mockups' line icons.
- `shortWhen`, `dayOf`, `timeOf`: a time as short as it can be said (`TimesTest`).
- `ProblemText`: an error line.

**Not responsible for:**
- Screens (feature modules).

## Public API
`FirlTheme { }`, `FirlTheme.colors`, `FirlFrame { }`, `FirlTopBar(title, …)`,
`FirlTabs(selected, onSelect)`, `FirlTab`,
`BarAction(text, onClick)`, `MessageBubble(text, mine, author, footer, tone, onClick)`, `BubbleTone`, `Avatar(name, modifier, size, personId, photo)`, `LocalPersonPhoto`, `LocalPhotoDecoder`,
`QrCode(text)`, `qrModules(text)`, `TouchPicture()`, `Steps(names, at)`,
`NoteCard(text, icon)`, `DevNote(text)`, `StatusChip(text, icon)`, `ToggleChip(text, icon, label, checked, onChange)`, `WideButton(…)`,
`WideOutlinedButton(…)`, `FirlIcons`, `ProblemText(problem)`, `shortWhen(atSecs)`, `dayOf(atSecs)`, `timeOf(atSecs)`; the
palette (`FirlPalette`, `FirlLightScheme`, `FirlDarkScheme`) and `FirlTypography`.

Look: the "Navy, maroon and gold" page of the UI mockups (design canvas).

## Commands / events
None.

## Ports
- **Uses:** none.
- **Implements:** none.

## Depends on / used by
- **Depends on:** none (external: Compose, ZXing core).
- **Bundled fonts:** Fraunces and Inter (variable, `src/main/res/font`), both
  SIL Open Font License 1.1, unmodified; licence texts ship in the APK under
  `assets/licenses/`.
- **Used by:** the feature modules, `:app`.

## Invariants & security guarantees
- No Android imports.
- A meeting code fits a QR code and reads back unchanged (`aMeetingCodeReadsBack`).
- Text colours reach 4.5:1 against what they sit on, light and dark, the gold waiting bubble and red not-sent line included (`ContrastTest`).
- Fonts load from the APK: nothing is downloaded at run time.

## Errors
None.

## Testing
- `src/test`: `QrModulesTest` encodes a long code and decodes it with ZXing;
  `ContrastTest` checks every text/background pair of both schemes.
- Run: `cd app && ./gradlew :designsystem:test`.

## Related flows & ADRs
- Flows: `docs/architecture/flows/meeting.md`, `send-message.md`.
- ADRs: 0033, 0035, 0036.
