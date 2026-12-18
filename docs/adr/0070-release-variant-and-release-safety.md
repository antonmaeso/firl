# ADR 0070: A release flavour built against the core without `dev`, and checked for it

- **Status:** proposed (roadmap 3.3; number may need renumbering, as other
  Phase 3 work adds ADRs in parallel)
- **Date:** 2026-12-15
- **Consensus-critical:** no (build structure, the app's wiring and CI; no rule changes)

## Context
Until now the app had one flavour, `dev` (ADR 0036): software keys, meeting
by pasted or scanned code, iroh's public test relay. Roadmap 3.3 asks for
dev-only features to live only in a `dev` variant and a Rust feature, a CI
check that a release build holds none of them, `FLAG_SECURE` on every
screen, and no cloud backup.

Three things stood in the way:
- The Kotlin bindings differ between the core with and without `dev`.
  UniFFI's Kotlin registers every function of the library at load time and
  checks each one's checksum, so bindings made from the dev library can't run
  on the release one, and the other way round.
- `:domain`'s `FirlMessenger` called the dev-only `meetCode`, `whoseCode` and
  `meet` from its main code (K61), so it couldn't be built against the release
  bindings.
- The screen for meeting by code lived in `:feature-meet`'s main code, so it
  would be in a release APK (no shrinking yet).

## Decision
1. **Two flavours** in dimension `keys`: `dev` (id `dev.firl.dev`, label
   "firl dev") and `hardware` (id `dev.firl`, label "firl"), the release one.
   A release APK is `hardwareRelease`. Its `HardwarePhoneOpener` opens the
   phone with Keystore keys under `KeyPolicy.RELEASE` (ADR 0060; until that
   work was merged it refused to open one). It has no default relay.
2. **Two sets of bindings**, both written by `scripts/build-android.sh`:
   `core/target/kotlin-release` from `firl-ffi` without `dev`, and
   `core/target/kotlin` from the dev one (also the FFI tests'). `:core-bridge`
   and `:domain` are compiled against the release set only (a
   `compileOnly` jar, not passed on), so a dev-only call there doesn't compile. Each
   flavour of `:app` compiles and packages its own set (a source folder per
   flavour), next to its own `libfirl_ffi.so` (`src/<flavour>/jniLibs`).
3. **Meeting by code moves behind the dev flavour** (K61): `:domain` has
   `CodeMeeting`, reached as `Messenger.byCode`, null unless the dev flavour's
   opener passes in the dev library's calls (`DevCodeCalls`, implemented in
   `app/src/dev`). `:feature-meet` gets the same two flavours: its code screen
   is in `src/dev`; `src/hardware` has an empty one.
4. **`scripts/check-release-apk.sh`** runs in CI on the release APK, with the
   dev APK to prove each marker is still found there: no dev-only call or
   test-relay address in `libfirl_ffi.so`, no software signer, but the
   hardware-key constructor `open`; in the code no dev opener, dev bindings
   or code screen, but the release opener; in the merged manifest backups
   off, data-extraction rules set, not debuggable.
5. **`FLAG_SECURE`** on every activity's window (also libraries' ones; Compose
   dialogs and menus inherit it), set by `SecureScreens` from `FirlApp`.
   Always in `hardware`; **off in `dev`**, because `scripts/phone-tests.py`
   reads the QR codes in screenshots, and Maestro and bug reports need them too.
6. **No backup, no device transfer**, as before (ADR 0036 decision 6), now
   tested: `BackupIsOffTest` reads the manifest and the rules; the CI check
   reads the built APK's merged manifest.
7. **Nothing logs** (K60): a Konsist rule (`appCodeLogsNothing`) forbids
   printing and Android's log in the app's code, and `:domain`'s `Message` and
   `News` leave the text out of `toString()`. UniFFI's records still print it,
   which the rule makes harmless. Since ADR 0081 a debug log that can't take
   text stays on the phone until the person shares it.
8. Until there is a release key, `hardwareRelease` is signed with the debug
   key so it installs on test phones (K151). It isn't shrunk yet (K152).
   Since ADR 0080: the release key signs the friends build, and R8 shrinks
   every release build.

## Alternatives considered
- **Dev bindings everywhere, release library underneath:** fails at load
  (missing functions, checksums). And nothing would stop a dev call.
- **A separate UniFFI crate for the dev calls** (`firl-ffi-dev`): one set of
  bindings, but the dev crate needs `FirlNode`'s insides, and it changes the
  Rust API that the hardware-key work is changing at the same time.
- **Android-library flavours for `:core-bridge` and `:domain`:** both would
  stop being plain Kotlin (PLAN 17.5: ready for Kotlin Multiplatform).
- **Two binding modules (`:core-bindings-dev`, `-release`):** the same effect
  with two more modules, READMEs and Konsist rows; the jar inside
  `:core-bridge` is smaller.
- **Shrinking (R8) to drop the code screen:** needs keep rules for JNA and
  UniFFI that can only be tested on phones, and a check would still be needed.
- **`FLAG_SECURE` in dev too, with a switch for tests:** a switch is one more
  dev-only thing that could leak; dev builds are never given to real users.

## Consequences
- Good: a dev call in shared code fails to compile; a dev part in the release
  APK fails CI; screenshots of a release build are black; backups are tested.
- Bad / costs: `scripts/build-android.sh` builds the core twice for phones
  (`FIRL_ANDROID_FLAVOURS=dev` builds one); `:feature-meet` runs its tests per
  flavour; manual and phone tests of `FLAG_SECURE` need a release build.
- Follow-up: done since: hardware keys open a phone in `hardware`, and
  attestation lets it finish a meeting (ADR 0060, K90). Still: a release key
  (K151); R8 (K152).

## Affected modules, flows and docs
- Modules: `:app`, `:core-bridge`, `:domain`, `:feature-meet`, `:testing`,
  `:architecture-tests`; `scripts/build-android.sh`,
  `scripts/check-release-apk.sh`, `scripts/check-test-codes.sh`, CI.
- Flows: none change (`meeting.md` already marks meeting by code as dev).
- Docs: `docs/running.md` §5, `docs/testing.md`, `docs/manual-testing.md`
  (R cases), `docs/threat-model.md`, `docs/known-issues.md`, ADR 0036.
