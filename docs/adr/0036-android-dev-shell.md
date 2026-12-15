# ADR 0036: The Android prototype is a dev-only shell over the UniFFI object

- **Status:** accepted (fast track B.3, ROADMAP §1a; accepted by the user 2026-12-13); decision 1 extended by ADR 0070 (the release `hardware` flavour)
- **Date:** 2026-12-13
- **Consensus-critical:** no

## Context
B.3 needs two Android phones to meet and chat through the Pi. PLAN.md 17.5
already fixes the Gradle modules and Koin; ADR 0035 the Kotlin API. Open:
how the native library gets into the app, how codes are scanned, what the
app may keep, and how much of Phase 3 to build now.

## Decision
1. Only a `dev` product flavor exists (dimension `keys`, id `dev.firl.dev`).
   It opens phones with `FirlNode.openDev` (software keys in app-private
   files, K26). The hardware-key flavor comes in Phase 3; a release library
   has no `openDev`, so nothing dev can leak into it by accident.
2. The modules are those of PLAN.md 17.5, with four features now
   (onboarding, meet, chat, groups), plus `:testing` (test helpers) and
   `:architecture-tests` (Konsist). Features get a `Messenger` (`:domain`),
   never the bindings.
3. `scripts/build-android.sh` writes the bindings into `core/target/kotlin`
   (read by `:core-bridge`) and builds `libfirl_ffi.so` with cargo-ndk into
   `app/app/src/dev/jniLibs`; neither is committed. JNA comes as its Android
   `aar` in `:app` only.
4. Codes are shown as QR (ZXing core, drawn by Compose) and scanned with
   `zxing-android-embedded` behind `QrScanner`; pasting stays as a fallback.
5. The relay address is typed on the first screen and kept in preferences;
   the phone opens straight away on later starts.
6. The app's data is never backed up or moved to another phone.

## Alternatives considered
- **A Gradle task that runs cargo:** one command less, but every Gradle sync
  in Android Studio would build Rust; a script is explicit and is what CI runs.
- **CameraX + ML Kit for scanning:** more control, more code and Google Play
  services; the ZXing screen is enough for a dev build.
- **One module for the whole prototype:** faster now, but the boundaries of
  17.5 would have to be cut apart later.

## Consequences
- Good: the same modules carry on into Phase 3; Konsist keeps them apart.
- Bad / costs: the native library must be rebuilt by hand after core changes
  (`scripts/build-android.sh`); the ZXing screen is portrait-only.
- Follow-up: Phase 3 adds the hardware-key flavor, `DeviceSigner`, Keystore
  wrapping (K26), instrumented and Maestro tests.

## Affected modules, flows and docs
- Modules: all of `app/` (new).
- Docs: `docs/architecture/overview.md`, `docs/running.md` §5,
  `docs/testing.md`, `docs/manual-testing.md` (B cases).
