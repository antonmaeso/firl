# firl: MVP and Roadmap

Companion to `PLAN.md` (the technology and decisions). This file says **what
gets built, in what order, and how we know each step is done.**

**Name:** the app and the company are both **firl** (friends in real life).

**Assumptions behind the time estimates:** one developer, roughly full-time,
learning some of the tools along the way. Part-time, roughly double them. They
are estimates to plan with, not promises.

---

## 1. Overview

```
Phase 0  Foundations & experiments ........ 2 wks
Phase 1  Core v2 (Rust) ................... 5 wks
Phase 2  Networking & devnet .............. 4 wks
Phase 3  Android MVP app .................. 6 wks
Phase 4  MVP friends test ................. 3 wks   ← MVP milestone
Phase 5  v1 features ...................... 5 wks
Phase 6  Hardening & security audit ....... 6 wks (incl. waiting for auditors)
Phase 7  Company & store prep ............. runs in parallel from Phase 3
Phase 8  Android public launch ............ 3 wks (closed test → staged rollout)
Phase 9  iPhone ........................... 8 wks
Phase 10 Later ideas ...................... ongoing

≈ 7–8 months full-time to the Android public launch, ≈ 9–10 months to iPhone.
```

Every phase ends with a **gate**: a short list of checks that must pass before
moving on.

---

## 1a. Fast track to a working prototype (decided 2026-12-12)

The user chose to reach a **working prototype first**: two real devices
meeting and chatting end to end (1-to-1 and a small group, encrypted) through
a Raspberry Pi as the relay, then come back and fill in the rest of this
roadmap. 1.10 (property tests) keeps running in parallel and lands at the run
count that passes in CI; the 10,000-run job becomes a nightly or manual check,
and its findings go to `known-issues.md` and the Gate 1 review.

### Milestone A: two computers over the Pi (≈ 2 weeks)
| # | Task | Done when |
|---|---|---|
| A.1 | `iroh-relay` on the Pi (LAN, `--dev` first) | Both computers reach it |
| A.2 | `firl-node`: one phone's state on a real `Store`, from the simulator's `Phone`; save sessions before sending (K32), own numbers kept durably (K33), outbox (K28), write only what changed (K25) | Kill-and-restart tests keep sessions, numbers and undelivered shares |
| A.3 | iroh transport, minimal slice of 2.1 (ADR + user approval: endpoint key certified by the device key, sync framing) | Two nodes sync through the relay |
| A.4 | `firl-cli`, minimal slice of 2.6 (dev only): identity, pasted QR meeting, contacts, 1-to-1, groups, send/read | Mac and Linux chat 1-to-1 and in a 3-member group through the Pi, one side offline and catching up |

### Milestone B: two Android phones (≈ 2–3 weeks)
| # | Task | Done when |
|---|---|---|
| B.1 | S1 on a real phone | Rust result shown on a phone |
| B.2 | Minimal UniFFI surface (slice of 1.12): start node, meet, send, chats, new-message events | Kotlin tests pass against it |
| B.3 | Android shell, `dev` variant only: software keys, QR show/scan or paste, chats list, chat, new group (built: `app/`, ADR 0036; manual cases B1–B10) | Two phones meet by QR and chat through the Pi, on Wi-Fi and on mobile data |
| B.4 | `firl-store-sqlcipher` for `aarch64-linux-android` (K27); dev-only fallback store if it fails. Since B.3 the app already opens its state in this store (`firl_node::host::open_dev_phone`) and CI builds it for Android; left: see it on a phone (manual case B9) and close K27 | Builds and keeps state across restarts on a phone |

### Deferred until after the prototype
1.10's 10k-run gate, 1.11, the Gate 1 review decisions
(K1, K8, K12, K29, K31), 2.2–2.5, 2.7–2.8, spikes S2/S4/S5, push and the
remaining Phase 3 screens. Then the order above resumes: finish Phase 1 and
Gate 1, then Phase 2 and Gate 2, then Phase 3 on top of the shell. Dev-only
shortcuts (software keys, pasted QR) stay behind the `dev` feature.

---

## 2. The MVP

**The MVP's purpose:** prove the core idea with **5–15 real friends on
Android**: you can only chat with people you've met, groups require everyone to
have met, and it's private and secure enough to trust.

### In the MVP
| Area | What's included |
|---|---|
| **Onboarding** | Hardware key created (StrongBox/TEE); **refuses phones without a hardware keystore**; name + photo; **recovery QR / 24 words** shown once and checked |
| **Meeting** | Mutual QR scan + Bluetooth + Noise handshake + **emoji check** + name/photo confirmation → MetCert |
| **Contacts** | Contact list; **unfriend** (one side is enough; the unfriender leaves shared groups) |
| **Chat** | 1-to-1 chats and **groups**: create, add member (all-pairs rule enforced), leave |
| **Encryption** | vodozemac: Olm pairwise, Megolm groups, rotation every **100 messages / 7 days** and on every membership change |
| **Delivery** | iroh direct + relay; catch-up sync (version vectors, first responder) |
| **Notifications** | Stateless wake-up server with **sealed tokens** (FCM, with UnifiedPush as an option) |
| **Lost phone** | **Recovery QR** → key rotation + revocation; contacts and groups come back; **fresh start** for messages |
| **Storage** | SQLCipher database with a hardware-wrapped key; no cloud backup; `FLAG_SECURE` |
| **Dev tools** | Dev builds: software keys, "paste QR", local devnet; all compiled out of release |

### Not in the MVP (comes later)
| Feature | When |
|---|---|
| Guardian mode (approvals, revoking approvals) | Phase 5 |
| Social recovery (3 of 5, 48 h wait) | Phase 5 |
| Majority-vote removal | Phase 5 |
| Offline sync over Bluetooth | Phase 5 |
| Attestation **enforced** (it's collected in the MVP) | Phase 5 |
| Block / report, delete identity | Phase 5 |
| iPhone | Phase 9 |
| Photos, voice notes, disappearing messages, home node | Phase 10 |

### MVP success criteria
- 5–15 friends use it for 2+ weeks.
- No crashes in core flows. **No messages lost** (every sent message eventually
  arrives once someone who has it is online).
- Meeting someone takes **under 30 seconds** for most pairs.
- Notifications arrive within ~10 seconds when the sender is online.
- No security bugs found by testers. Any found are fixed and get a regression test.

---

## 3. Phase 0: Foundations & experiments (≈ 2 weeks)

**Goal:** remove the biggest technical unknowns before building anything big.
Each experiment ("spike") is small, throwaway code, with a clear pass/fail check.

### 0.1 Repository and tools
- Set up the Mac and Linux machines as in `PLAN.md` §16.
- Create the project layout (`PLAN.md` §2.2):
  ```
  core/        Rust workspace (existing prototype moves here)
  app/         Android app (Gradle project: shared/, platform/, android/)
  devnet/      docker compose for the local network
  spikes/      throwaway experiments
  docs/        PLAN.md, ROADMAP.md, threat model
  ```
- Basic CI: `cargo test`, `cargo clippy`, `cargo audit` on every change.
- **Documentation and testing scaffolding** (`PLAN.md` sections 18 and 19):
  - move `CLAUDE.md` to the repo root and the plan/roadmap into `docs/`;
  - `docs/architecture/overview.md`, `ports.md`, `flows/` (start with
    `meeting.md`, `send-message.md`, `sync-catch-up.md`), `docs/protocol/`,
    `docs/adr/` with the 17 decisions as the first ADRs, `docs/testing.md`;
  - scripts: `check-deps`, `check-docs`, `gen-deps`, `check-flows`;
  - CI runs them plus the unit and integration test levels; a pull-request
    checklist ("tests at each level? docs and flows updated?").
- **Done when:** the existing 26 tests pass on both machines and in CI, and the
  doc and dependency checks run in CI.

### 0.2 Spike S1: Rust core inside an Android app
- A tiny Rust library exposing `fn hello(name: String) -> String` and one
  `async fn` (to prove async across the bridge), using **UniFFI** proc-macros.
- Build it for Android with `cargo ndk -t arm64-v8a -o app/src/main/jniLibs build`.
- Generate Kotlin bindings with `uniffi-bindgen`, and call them from a one-screen
  Compose app.
- **Pass:** the app shows the Rust result on the emulator **and** a real phone,
  and the async call works without freezing the screen.

### 0.3 Spike S2: hardware key signing, checked by Rust
- Kotlin: create an EC **P-256** key in Android Keystore (`PURPOSE_SIGN`,
  SHA-256, `setIsStrongBoxBacked(true)` with TEE fallback, user authentication
  required with a short timeout).
- Read `KeyInfo.securityLevel`. Show **STRONGBOX / TEE / SOFTWARE** on screen.
  SOFTWARE = the "refuse to run" path.
- Rust calls a Kotlin **callback interface** `DeviceSigner.sign(bytes)`, which
  signs (fingerprint prompt shown) and returns the signature.
- Rust verifies the signature with the `p256` crate (convert the Android DER
  signature format).
- Also request a **key attestation** certificate chain and save it to a file.
- **Pass:**
  - a signature made by the phone's hardware key verifies in Rust on the phone
    **and** on the Mac;
  - the emulator reports SOFTWARE (so the refuse path can be tested);
  - the attestation chain parses on the Mac and shows the hardware security level.

### 0.4 Spike S3: iroh on a real phone
- The Rust spike library starts an iroh endpoint (with the `INTERNET` permission)
  and connects to the **local relay on the Linux box** (`iroh-relay --dev`, LAN IP).
- A tiny `firl-cli` on the Mac connects to the phone by endpoint id and
  exchanges a message both ways.
- Test once on home Wi-Fi and once on mobile data (using n0's public relays for that test).
- **Pass:** messages go both ways in both tests. Note whether the connection
  became direct (hole-punched) or stayed on the relay.

### 0.5 Spike S4: Bluetooth between two Android phones
- Two phones: one advertises, one scans. Open an **L2CAP channel** and send
  ~100 KB both ways.
- Try on two different phone brands if possible (Bluetooth varies a lot between makers).
- **Pass:** a connection in under 5 seconds and data both ways. Note the speed and
  any brand-specific problems.

### 0.6 Spike S5: the iPhone link (decides Kotlin Multiplatform vs SwiftUI)
- A Kotlin Multiplatform project with a Compose Multiplatform screen that runs on
  Android and an iPhone (simulator, then your own iPhone through Xcode with a free
  Apple ID).
- Call the same Rust `hello` + async function on iPhone through Kotlin/Native
  bindings (e.g. **Gobley**).
- Create a **Secure Enclave** P-256 key (Swift, `CryptoKit.SecureEnclave`) on the
  real iPhone and sign from Rust through a callback.
- **Pass:** the Rust call works from the Compose screen on a real iPhone, and the
  Secure Enclave signature verifies in Rust.
- **Write a one-page decision:** if this was smooth, iPhone = Kotlin
  Multiplatform. If it was painful or fragile, iPhone = SwiftUI + UniFFI Swift
  bindings. Either way, Phases 1–8 are unaffected.

### 0.7 Spike S6: meeting by touching phones (NFC)
- Replaces the QR scan (and Bluetooth) of `PLAN.md` §6: decided in ADR 0037.
  Step 1 (the touch swaps the dev build's codes) is built; step 2 is built (2.3, ADR 0045).
- One touch: the phones settle who reads, then swap 400 bytes and 4 KB each way.
- **Pass:** 19 of 20 touches finish on both phones, typically under 1.5 s
  (`spikes/s6-nfc/README.md`).

### 0.8 Spike S7: an iPhone reads the touch (ADR 0038; moved to Phase 9)
- Moved to Phase 9 by the user (2026-12-14): Android first; 2.3 didn't wait for it. An iPhone app with Core NFC (`NFCTagReaderSession`, AID
  `F04649524C01` in Info.plist) touches an Android phone running the dev
  build and runs the reader side of `TouchSwap.kt`.
- **Pass:** 19 of 20 touches swap both codes, as S6; Core NFC passes the
  class `0x80` commands unchanged.

### 0.9 Spike S8: friend relays (ADR 0043, proposed)
- Before 2.9. One iroh endpoint with a list of relays (a Pi with
  `firl-relay`, then firl's), switching when the first goes away without a
  new cert; `iroh-relay` letting in only listed endpoint ids; an Android
  foreground service relaying while charging on Wi-Fi, for a night.
- **Pass:** two phones fall back to the Pi, then to firl's relay when the Pi
  is unplugged, within 10 s each; a phone not on the list is refused; the
  night's battery and data use is written down.

### Gate 0
- [ ] S1–S4 pass (S5 produces a written decision, whichever way it goes)
- [ ] Project layout and CI in place
- [ ] Top risks (section 13) updated with what the spikes taught us

---

## 4. Phase 1: Core v2 in Rust (≈ 5 weeks)

**Goal:** all the rules, crypto and storage, fully tested on a laptop. Nothing
mobile-specific yet.

| # | Task | Done when |
|---|---|---|
| 1.1 | `DeviceSigner` trait; **P-256** replaces Ed25519 for identity signatures; `SoftwareSigner` for tests | All existing tests pass using P-256 |
| 1.2 | Wire format: one encoding for every record, with a **protocol version** field | Round-trip tests; old-version messages handled |
| 1.3 | Records: `KeyRotation`, `KeyRevocation`, `ContactRevocation` (unfriend), `ApprovalRevocation`, `GuardianshipEnd`, `RemovalVote` | Each one has tests for valid, forged and expired cases |
| 1.4 | Rule engine: unfriender leaves shared groups; revoked approval → the child leaves; majority vote; **revocations win** over concurrent actions; deterministic tie-break for concurrent adds | Simulator scenarios for each, including concurrent races |
| 1.5 | Recovery: recovery key (generate, encode to QR + 24 words, restore); rotation carries contacts, groups and guardian links; fresh start for history; 48 h waiting period + cancel (for Phase 5's social recovery) | "Lose a phone, recover, keep chatting in every group" scenario passes |
| 1.6 | Encryption: vodozemac Olm sessions set up at meetings; Megolm per member per group; key sharing over Olm; rotation (100 msgs / 7 days / membership change) | Removed member can't decrypt new messages; relaying phones can't read anything |
| 1.7 | Storage: `Store` trait; SQLCipher implementation (key supplied by the app); in-memory one for tests | Kill-and-restart scenario keeps all state |
| 1.8 | Sync v2: revocations first; encrypted payloads; planner unchanged (first responder) | Existing sync scenarios pass with encryption on |
| 1.9 | Simulator v2: **seeded randomness**, packet loss, partitions, reboots | Any failure reproduces from one seed number |
| 1.10 | Property tests: "no group ever breaks the all-pairs rule", "all phones end in the same state", "removed/revoked keys never get new keys" | 10,000+ random runs pass |
| 1.11 | Fuzz targets for every decoder (messages, QR payloads, sync requests) | Each runs 1 hour with no crashes |
| 1.12 | UniFFI API surface for the app (what Kotlin can call) | Reviewed; documented in code |

### Gate 1
Review prepared in [`docs/gate1-review.md`](gate1-review.md): each decided
rule with its code and tests, the gaps, and the decisions for the Phase 1
review (boxes left for the user to tick).
- [ ] All rules from `PLAN.md` §15 are implemented and have tests
- [ ] Property tests and fuzzers clean
- [ ] `docs/threat-model.md` first draft

---

## 5. Phase 2: Networking & local devnet (≈ 4 weeks)

**Goal:** the real core talking over real networks, on your machines, before any app UI.

| # | Task | Done when |
|---|---|---|
| 2.1 | iroh transport: drives the sync planner; the iroh endpoint key is certified by the device key | Two CLI phones sync through the local relay |
| 2.2 | `Transport` trait for Bluetooth (byte pipe), with an in-memory implementation for tests | Sync works over the in-memory pipe |
| 2.3 | **Meeting handshake** (ADR 0037 step 2): touch payload (a commitment to a one-time key, where to reach the phone over iroh, timestamp) + Noise XX with a key commitment first (ADR 0038 point 4) over iroh + emoji code + identity, attestation and Olm key exchange (built: `firl-meet`, ADR 0045; Android NFC only; Bluetooth LE and one-way QR carriers wait for Phase 9) | Handshake tests pass, including a MITM attempt and an expired touch (and, with ADR 0038, a ground key) |
| 2.4 | **Wake-up server**: sealed tokens (encrypted to the server key), FCM + UnifiedPush senders, in-memory rate limit, no logging, no storage | Server restart loses nothing; a load test of 100 wake-ups/s on a small machine passes |
| 2.5 | Recovery discovery: publish/lookup the "I moved" record keyed by the recovery public key | Recovered CLI phone is found by its contacts |
| 2.6 | `firl-cli`: a full client in the terminal (meet via pasted QR, chat, groups, recover) | You can chat between Mac and Linux |
| 2.7 | `devnet/docker-compose.yml`: relay, wake-up server, ntfy, Toxiproxy, N CLI phones | `docker compose up` + one script runs every scenario |
| 2.8 | Scenario scripts: offline catch-up, flaky network, lost phone, unfriend, concurrent adds | All pass on the devnet |
| 2.9 | **Friend home relays** (if ADR 0043 is accepted): ask/accept/stop over Olm, `firl-relay` (iroh-relay letting in only accepted endpoint ids), pairing it with its owner's phone, a list of relays in `EndpointCert`, tried in order with firl's last | Two CLI phones that can't connect directly talk through a friend's relay; through firl's when it's off; someone not accepted is refused |
| 2.10 | **Mail on friend home relays** (ADR 0043 §8): mailbox key and list over Olm, deposit with signed receipt, through a go-between friend when one is online, pick-up and delete, padding, per-friend/per-sender/total limits, 14-day expiry; the "held by a friend" delivery state | Alice writes while Bob is off and then goes off herself; Bob comes on and gets it from the Pi; a full slot refuses rather than drops; the holder can't tell a message from an ack |

### Gate 2
- [ ] Full chat (encrypted, multi-group, recovery) works between CLI phones on the devnet
- [ ] Wake-up server verified to store nothing (restart test + code review)

---

## 6. Phase 3: Android MVP app (≈ 6 weeks)

**Goal:** the MVP feature list (section 2) as a real Android app.

### 3.1 Platform modules (Kotlin, behind interfaces in `app/platform`)
| Module | Contents |
|---|---|
| `DeviceSigner` | Keystore P-256, StrongBox → TEE fallback, **refuse if SOFTWARE** (release builds), biometric prompt with a short reuse window, attestation chain (built: `KeystoreSigner`, checked by `firl-attest`, ADR 0060) |
| `DbKeyProvider` | Hardware-wrapped AES key for SQLCipher (built: `KeystoreDbKey`, also the pickle and endpoint keys, ADR 0060) |
| `BleTransport` | Advertise/scan, L2CAP channel, permissions (Android 12+: `BLUETOOTH_SCAN`/`CONNECT`/`ADVERTISE`) |
| `QrScanner` / `QrDisplay` | CameraX + a QR library; full-brightness display |
| `PushService` | FCM (default) and UnifiedPush; hands sealed tokens to the core |
| `Background` | WorkManager for periodic sync; foreground service only during active sync |

### 3.2 Screens (Compose, in `app/shared`, no Android imports)
1. **Welcome** → hardware check (unsupported-phone screen) → name + photo → **recovery QR/words** (with a "check you saved it" step)
2. **Meet**: touch phones → handshake over iroh (ADR 0037) → **emoji + name/photo confirm** → "You and Sam are now friends"
3. **Chats list**
4. **Chat** (1-to-1 and group): messages, delivery state ("sent", "delivered to 3 of 4")
5. **New group** → pick contacts (people who haven't all met are greyed out, with a reason)
6. **Group info**: members, add member, leave
7. **Contacts**: list, contact details, **unfriend** (shows which groups you'll leave)
8. **Settings**: my key fingerprint, recovery, notifications, **lost phone? (recover)**, about
9. **Recover**: scan recovery QR / type 24 words

### 3.3 Release safety
- Dev-only features (software keys, paste QR, devnet addresses, attestation off)
  live in a `dev` build variant and a Rust feature flag.
- A CI check fails if a release build contains any of them.
- `FLAG_SECURE` on all screens; no cloud backup (`allowBackup=false`, `dataExtractionRules`).

### 3.4 Tests
- Kotlin unit tests for view models (fake core).
- **Maestro** flows on two emulators (dev build): onboarding, meet (paste QR),
  create group, chat, unfriend, recover.
- Manual checklist on two real phones: real meeting (camera + Bluetooth), push wake-up, hardware key, lost-phone recovery.

### Gate 3
- [ ] All MVP features work on 2 real phones against the devnet **and** the real relays
- [ ] Maestro flows pass in CI
- [ ] Release-build check passes (no dev features)

---

## 7. Phase 4: MVP friends test (≈ 3 weeks): the MVP milestone

- Deploy: 2 small relays (own servers) + the wake-up server.
- Distribute via **Google Play internal testing** (personal account, up to 100
  testers, no review delay) or a direct APK.
- Invite **5–15 friends**. Run a meet-up so everyone meets everyone. That's also
  the best usability test of the meeting flow.
- **No analytics** (by design). Collect feedback with a simple form and a group
  chat in the app itself. Testers can export a **debug log** that contains no
  message content.
- Weekly bug-fix builds.

### Gate 4 (= MVP success criteria, section 2)
- [ ] 2+ weeks of real use, no lost messages, meeting < 30 s, notifications < ~10 s
- [ ] Top feedback items triaged into Phase 5 or later

---

## 8. Phase 5: v1 features (≈ 5 weeks)

| # | Feature | Done when |
|---|---|---|
| 5.1 | **Guardian mode** (opt-in): link parent + child in person; approval requests (name + photo) sent to the parent; parent dashboard (contacts, groups, pending requests); approve / **revoke** (child leaves affected groups); end guardianship | Simulator + Maestro + 2-phone manual tests |
| 5.2 | **Social recovery**: choose 5 recovery friends; 3 co-sign in person; 48 h wait, cancellable by the old key; parent-only recovery for a child | End-to-end on real phones |
| 5.3 | **Majority-vote removal** UI | Tested in a 4-person group |
| 5.4 | **Offline Bluetooth sync** between nearby members (the "hop" scenario) | Works with Wi-Fi and mobile data off |
| 5.5 | **Attestation enforced** in release builds | Meeting with a modified/emulated app fails with a clear message |
| 5.6 | **Block / report** (required by both stores): block = local; report = the user chooses messages to send to firl's abuse contact | Store-policy checklist ticked |
| 5.7 | **Delete identity**: revoke key, tell contacts, wipe app | Contacts see the identity as revoked |
| 5.8 | Accessibility (screen reader labels, text scaling) and translations framework | Basic accessibility check passes |
| 5.9 | **Friend phone relays and mailboxes** (if ADR 0043 is accepted, after S8's battery numbers): wake windows at each catch-up turn, always on while charging on Wi-Fi, daily data cap; phones hold sealed mail within their limits; ask/accept/stop screens and what the friend will see | Two phones that can't connect directly talk through a third phone on a charger; a message left on a third phone while the receiver was off arrives when it comes back; battery use within the agreed budget |

### Gate 5
- [ ] Feature-complete for public launch
- [ ] Second friends-test round (1 week) with the new features

---

## 9. Phase 6: Hardening & security audit (≈ 6 weeks incl. waiting)

- Finalise the **threat model**, and a **protocol specification** document (auditors need it).
- Fuzzers running continuously (e.g. overnight on the Linux box).
- Dependency review (`cargo deny`, Gradle dependency check); pin versions.
- **External audit** of the Rust core + protocol + Android key handling.
  **Book auditors early (during Phase 3)**, because good firms have waiting lists.
- Fix all findings; add a regression test for each.
- Internal "attack day": try to break each rule from `PLAN.md` §1 with modified clients.

### Gate 6
- [ ] No open high/critical audit findings
- [ ] Audit summary ready to publish (it builds trust)

---

## 10. Phase 7: Company & store prep (in parallel, starting in Phase 3)

| When | Task |
|---|---|
| Phase 3 | Check the name is free (company register, trademarks, domain, app stores). Register **firl**; buy the domain; **fix the package name** (e.g. `app.firl.android`). It can never change on Google Play |
| Phase 3 | Apply for the **D-U-N-S number** (free, can take weeks) |
| Phase 4 | Create **firl organisation** developer accounts (Google $25 once; Apple $99/yr when iPhone starts) |
| Phase 5 | Privacy policy, terms, abuse contact, website (one page is enough) |
| Phase 5 | Store listing: description, screenshots, **13+ rating**, Data safety form, encryption declaration |
| Before Phase 8 | **Transfer the app** from the personal to the firl account; re-test push wake-ups after transfer |

---

## 11. Phase 8: Android public launch (≈ 3 weeks)

1. Production relays (2–3 regions) + wake-up server, with monitoring that contains no user data (up/down, load).
2. **Closed testing** track with the friends group (an organisation account doesn't need the 14-day/12-tester rule, but run it anyway for a final check).
3. Submit for review with clear review notes (how to test meeting with two devices, why Bluetooth and camera are needed).
4. **Staged rollout:** 5% → 20% → 50% → 100% over 1–2 weeks, watching crash reports (Play Console) and feedback.

### Gate 8
- [ ] 100% rollout, stable for 2 weeks

---

## 12. Phase 9: iPhone (≈ 8 weeks)

Using the decision from Spike S5:
- **Kotlin Multiplatform route:** move `app/shared` to KMP; Compose Multiplatform screens on iPhone.
- **SwiftUI route:** SwiftUI screens using UniFFI Swift bindings.

Either way, new iPhone-specific parts:
| Part | Notes |
|---|---|
| Secure Enclave `DeviceSigner`, App Attest | P-256 only (already the protocol's choice) |
| Core NFC reader | The iPhone always reads the touch; it can't act as a card outside the EEA (ADR 0038, deferred to this phase; spike S7 first). Same handshake as Android (ADR 0045) |
| CoreBluetooth transport | Background Bluetooth is limited on iPhone; meeting happens with the app open. Carries the meeting payload iPhone to iPhone, with emoji (ADR 0038, deferred to this phase; one-way QR in release decided here too) |
| Camera/QR | AVFoundation |
| APNs + **Notification Service Extension** | Runs the core briefly to fetch + decrypt. Tight memory limit, so test early |
| Keychain-wrapped database key | `ThisDeviceOnly` |

Then: Apple Developer ($99/yr, firl organisation) → TestFlight internal → external → App Store review → phased release.
**Cross-platform tests:** Android ↔ iPhone meeting, groups, recovery.

---

## 13. Top risks

| Risk | Impact | Mitigation / when we find out |
|---|---|---|
| Rust ↔ Kotlin on iPhone (Gobley) immature | iPhone UI choice | **Spike S5** in Phase 0; SwiftUI fallback |
| Bluetooth differs between Android brands | Meeting flow unreliable | **Spike S4** on two brands; QR-both-ways fallback |
| Android makers kill background apps (battery savers) | Late notifications | FCM high-priority wake-ups; in-app guide for problem brands |
| Friend relays (ADR 0043, proposed) see who talks to whom | People relay less, or feel watched by friends | Plain words on the ask and accept screens; relays used only when direct fails; firl's relays stay the fallback |
| No mailbox → messages wait if the sender goes offline | Users think messages are lost | Clear "waiting for Sam to come online" status; any-member relaying; friend mailboxes (ADR 0043, proposed) |
| vodozemac + P2P sync edge cases (missing session keys) | Undecryptable messages | Property tests in Phase 1; key re-request over Olm |
| Hardware keystore quirks across devices | Some phones can't sign reliably | Test on several devices in Phase 3; refuse list if needed |
| Store review (user content rules, encryption, age) | Launch delay | Block/report in Phase 5; detailed review notes; 13+ rating |
| Audit cost and waiting list | Launch delay / budget | Book in Phase 3; keep the core small and well documented |
| Recovery QR lost and no social recovery set up | User loses identity | Strong onboarding check; prompt to set up social recovery after 3 contacts |

---

## 14. Later ideas (Phase 10+)
- Photos and voice notes (end-to-end encrypted, sent peer to peer)
- Disappearing messages; panic wipe
- Optional **home node** (needs a design for an exception to one device per person)
- UWB distance check for meetings on supported phones
- Desktop app (would need a multi-device design)
- Reproducible builds, so anyone can check the store app matches the source
- **Independence from big companies** (goal 7, ADR 0043 §7): relay traffic that looks like HTTPS, wake-ups without FCM/APNs, a build outside the stores, working without firl's relays; needs its own ADR
