# ADR 0080: A build for friends: release key in a CI environment, R8 without renaming, n0's public relay

- **Status:** proposed (number may change: other work adds ADRs in parallel)
- **Date:** 2026-12-16
- **Consensus-critical:** no (build and CI; no rule or protocol change)

## Context
The next step after the Phase 3 test run is to give the release build
(`hardwareRelease`, ADR 0070) to a few friends. Two known issues stood in
the way: it was signed with the debug key (K151 🔒: anyone with a debug key
could sign an "update"), and it wasn't shrunk (K152). And a release build has
no relay, so each friend would have to type a relay address.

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
   **The friends build starts on n0's public European relay**, the one dev
   builds use (ADR 0040): ant chose this on 2026-12-18 over running a relay
   on the Pi from home or on a rented server. This extends ADR 0040's
   "dev only" to the friends build (not to store releases). A repository
   variable `FIRL_FRIENDS_RELAY` replaces it with an own relay later (K161).

## Alternatives considered
- **Play App Signing now:** needs a Play Console account and the store;
  friends install an APK directly. Still the plan for the store (K151).
- **Signing in every CI run:** the key would be reachable from any workflow
  change in a pull request.
- **Obfuscation too:** no secrecy gained (open source), harder bug reports,
  and the release check would need a mapping file.
- **The Pi as the relay, reachable from the internet** (`deploy/pi`, PR #89):
  ant didn't want the home network forwarding ports to the Pi.
- **A rented server running the same setup:** a few euros a month and one
  more thing to look after, for a handful of friends.
- **No relay:** friends on mobile data or behind strict routers often
  couldn't reach each other.

## Consequences
- Good: friends get an APK only the owner of the key can update; smaller APK;
  phones start on a relay with nothing to type and nothing to run at home.
- Bad / costs: losing the key (or its password) means friends must uninstall
  (losing their chats) to get a new build: it needs a backup. A test phone
  with a debug-signed `dev.firl` must uninstall it before the friends build.
  R8 needs the phone tests run on the shrunk APK (manual F cases). n0's
  relay is rate limited, promises no uptime, and sees which phones talk and
  from which addresses (never what they say): K161.
- Follow-up: Play App Signing with the stores (K151); firl's own relays before a wider release (K161, PLAN §7).

## Affected modules, flows and docs
- Modules: `:app` (`build.gradle.kts`, `proguard-rules.pro`,
  `HardwarePhoneOpener`), `scripts/check-release-apk.sh`, CI
  (`friends-build.yml`).
- Flows: none.
- Docs: `docs/running.md` §5, `docs/manual-testing.md` (F cases),
  `docs/known-issues.md` (K151, K152, K161), `docs/threat-model.md`, ADR 0040, ADR 0070.
