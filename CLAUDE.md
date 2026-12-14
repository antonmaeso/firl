# CLAUDE.md: rules for AI agents working on firl

firl ("friends in real life") is a peer-to-peer chat app: you can only talk to
people you've met in person, groups require everyone to have met everyone, and
parents can supervise children's contacts. Security is the top priority.

Rust core (`core/`) + Kotlin/Compose Android app (`app/`); iPhone later.
The full design is in `docs/PLAN.md` (decisions: section 15; architecture: 17;
documentation rules: 18; testing policy: 19). Decisions are recorded as ADRs in
`docs/adr/`. Some paths below (Android modules, e2e tests) arrive in later
phases of `docs/ROADMAP.md`; if a listed file doesn't exist yet, say so and
follow the rule as closely as possible.

---

## On EVERY change: follow these steps in order

### 1. Read before you change anything
- This file.
- `docs/architecture/overview.md` and `docs/architecture/dependencies.md`.
- The `README.md` of **every module you will touch**, and of the modules that
  depend on them (see "Used by" in each README).
- Every flow in `docs/architecture/flows/` that mentions those modules.
- `docs/protocol/` if you touch records, encoding, sync or sessions.
- ADRs in `docs/adr/` related to the area, and `docs/PLAN.md` section 15.
  **Don't contradict a decided item without the user's explicit agreement**;
  if a change needs that, stop and ask.

### 2. Make the change within the architecture
- Dependencies only point inward (`docs/PLAN.md` 17.2 and 17.3). Don't add a
  dependency that isn't allowed by the table; propose an ADR instead.
- The engine and rules are **sans-IO**: no network, disk, clock or randomness
  inside them. Use the ports.
- Apps talk to the core only through commands, events and queries.
- No `android.*` imports outside `:platform-android` and `:app`. Feature modules
  don't depend on each other.

### 3. Add tests at every level the change affects (mandatory)
- **Unit:** the changed module.
- **Integration:** in-process `firl-node` tests, simulator scenarios, property
  tests, port contract tests, FFI tests, as relevant.
- **End-to-end:** Maestro flows if the change is visible in the app.
- **Manual:** if it's visible or runnable, add/update cases in
  `docs/manual-testing.md` (security cases marked 🔒).
- **Bug fix:** first write a test that fails because of the bug.
- **Security-relevant:** add a test proving the attack or forgery is rejected.
- Coverage must not drop (consensus-critical crates ≥ 90%, others ≥ 80%).
- Never delete or weaken a test to make it pass; fix the code or ask.

### 4. Update the docs in the same change
- The README of each module whose purpose, API, commands/events, ports,
  dependencies, invariants or tests changed.
- Every affected flow in `docs/architecture/flows/` (sequence diagram + steps)
  if modules now interact differently.
- `docs/protocol/` for any record, encoding or version change.
- `docs/running.md` when how to build, run or install something changes.
- A new ADR for any significant decision (copy `docs/templates/adr.md`).
- `docs/known-issues.md`: add any issue you find but deliberately leave for
  later (where found, why it can wait, when to fix); remove entries you fix.
- Regenerate `docs/architecture/dependencies.md`: `python3 scripts/gen-deps.py`.
- New crate or changed crate dependencies → update `docs/architecture/allowed-deps.json` (and an ADR if it's a new boundary).
- New module → new README from `docs/templates/module-readme.md`, and add it to
  `docs/architecture/overview.md`.

### 5. Verify before saying you're done
Run, and report the real results (including failures):
```bash
cd core && cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo nextest run --workspace
```
```bash
python3 scripts/check-docs.py && python3 scripts/check-deps.py && python3 scripts/gen-deps.py --check && python3 scripts/check-flows.py
```
If the FFI changed:
```bash
scripts/test-ffi.sh
```
If `app/` or the FFI changed (the app exists since fast track B.3; Android
parts need the Android SDK, so may only build in CI):
```bash
scripts/build-android.sh && cd app && ./gradlew test konsistTest assembleDevDebug
```
From Phase 3 (instrumented tests don't exist yet):
```bash
cd app && ./gradlew connectedCheck
```
End-to-end tests on phones run **only at key moments**, not on every change:
before merging a change to meeting, chat, sync or the FFI, and with `--all`
before a release (`docs/testing.md`). They take over the phones, so ask first:
```bash
python3 scripts/phone-tests.py
```
(Maestro, `maestro test e2e/`, comes with Phase 3, at the same moments.)
If you couldn't run a level (e.g. no emulator), say which and why.

---

## Security rules (never break these)
- **Consensus-critical code** (`firl-types`, `firl-crypto`, `firl-protocol`,
  `firl-rules`, and the sync/session protocol in `firl-engine`) must behave
  identically on every phone. Any behaviour change needs: a protocol version
  bump, an ADR, updated property tests, and the user's approval. Never put it
  behind a feature flag.
- Never weaken a validation check (signatures, MetCerts, approvals, revocations,
  attestation, all-pairs rule) to make something work.
- Never log or print message content, keys, push tokens or recovery secrets.
- Dev-only features (software keys, paste-QR, devnet addresses, attestation off)
  stay behind the `dev` build variant / Rust feature. Release builds must not
  contain them.
- No `unsafe` in consensus-critical crates. New dependencies must pass
  `cargo deny` and be listed in the module README.
- The wake-up server stores nothing: no database, no request logging.

## Style
- Small, focused changes. One concern per change.
- Rust: `cargo fmt`, `cargo clippy -- -D warnings`. Kotlin: ktlint.
- Public items have doc comments.
