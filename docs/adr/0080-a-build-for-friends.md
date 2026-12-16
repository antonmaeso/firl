# ADR 0080: A build for friends: release key in a CI environment, R8 without renaming, the Pi as the build's relay

- **Status:** proposed (number may change: other work adds ADRs in parallel)
- **Date:** 2026-12-16
- **Consensus-critical:** no (build and CI; no rule or protocol change)

## Context
The next step after the Phase 3 test run is to give the release build
(`hardwareRelease`, ADR 0070) to a few friends. Two known issues stood in
the way: it was signed with the debug key (K151 🔒: anyone with a debug key
could sign an "update"), and it wasn't shrunk (K152). And a release build has
no relay, so each friend would have to type the Pi's address.

## Decision
1. **The release key never enters the repository.** Gradle signs a release
   APK with it only when `FIRL_RELEASE_KEYSTORE` and its passwords are in the
   environment; otherwise with the debug key, as before, so ordinary CI's
   release APK still installs on test phones. `FIRL_REQUIRE_RELEASE_KEY=1`
   makes a missing key an error.
2. **A separate, hand-run workflow** (`.github/workflows/friends-build.yml`)
   builds the friends' APK in a GitHub **environment** `friends`, whose
   secrets hold the keystore (base64) and passwords. Ordinary CI, pull
   requests and other branches never get them. The key file exists only in
   the job's temporary folder. `scripts/check-release-apk.sh --release-cert`
   then checks that the APK is signed by that certificate only (its SHA-256
   is a repository variable), never a debug key, and still holds nothing
   dev-only. Each run's number is the `versionCode`, so a new APK installs
   over the last.
3. **R8 shrinks release builds, without renaming** (`-dontobfuscate`):
   unused code goes, names stay. firl is open source, so renaming hides
   nothing, while readable names keep stack traces useful and the release
   check's class names findable. JNA and UniFFI are kept whole (they are
   reached by name from native code).
4. **A build may carry a default relay** (`FIRL_DEFAULT_RELAY`, https only,
   checked at build time and by a test): new phones start on it and the
   person can still change it under **You** > **Relay**. An ordinary release
   build still has none (the public test relay stays dev only, ADR 0040).
   The friends workflow takes it from the repository variable
   `FIRL_FRIENDS_RELAY` (the Pi, `deploy/pi`).

## Alternatives considered
- **Play App Signing now:** needs a Play Console account and the store;
  friends install an APK directly. Still the plan for the store (K151).
- **Signing in every CI run:** the key would be reachable from any workflow
  change in a pull request.
- **Obfuscation too:** no secrecy gained (open source), harder bug reports,
  and the release check would need a mapping file.
- **Shipping the Pi's address in the source:** it's personal (a home
  address); a variable keeps it out of the repository.

## Consequences
- Good: friends get an APK only the owner of the key can update; smaller APK;
  phones start on the Pi with nothing to type.
- Bad / costs: losing the key (or its password) means friends must uninstall
  (losing their chats) to get a new build: it needs a backup. A test phone
  with a debug-signed `dev.firl` must uninstall it before the friends build.
  R8 needs the phone tests run on the shrunk APK (manual F cases).
- Follow-up: Play App Signing with the stores (K151).

## Affected modules, flows and docs
- Modules: `:app` (`build.gradle.kts`, `proguard-rules.pro`,
  `HardwarePhoneOpener`), `scripts/check-release-apk.sh`, CI
  (`friends-build.yml`).
- Flows: none.
- Docs: `docs/running.md` §5, `docs/manual-testing.md` (F cases),
  `docs/known-issues.md` (K151, K152), ADR 0070.
