# Architecture decision records

Template: `docs/templates/adr.md`. Supersede with a new ADR; don't rewrite accepted ones.

| # | Decision | Consensus-critical |
|---|---|---|
| [0001](0001-rust-core-kotlin-android-first.md) | Rust core, Kotlin/Compose, Android first | no |
| [0002](0002-hardware-p256-keys.md) | Hardware-backed P-256 keys; refuse phones without a hardware keystore | yes |
| [0003](0003-attestation-required-in-release.md) | Key attestation required in release builds | yes |
| [0004](0004-vodozemac-encryption.md) | End-to-end encryption with vodozemac (Olm + Megolm) | yes |
| [0005](0005-unfriend-one-sided-unfriender-leaves.md) | Unfriend is one-sided; the unfriender leaves shared groups | yes |
| [0006](0006-one-device-per-person.md) | One device per person | yes |
| [0007](0007-no-mailbox-stateless-wake-server.md) | No mailbox; stateless wake-up server with sealed tokens | no |
| [0008](0008-recovery.md) | Recovery: recovery QR or 3-of-5 friends; parent for a child; fresh start | yes |
| [0009](0009-guardian-mode.md) | Opt-in guardian mode with parent approvals | yes |
| [0010](0010-majority-vote-removal.md) | Majority vote to remove a group member | yes |
| [0011](0011-age-13-plus.md) | 13+ app with opt-in guardian mode | no |
| [0012](0012-company-and-accounts.md) | Company firl; personal accounts first, organisation before launch | no |
| [0013](0013-module-structure.md) | Highly modular structure (ports and adapters, sans-IO) | no |
| [0014](0014-policies-as-plugins.md) | Rules as plug-in policies | yes |
| [0015](0015-event-sourced-core.md) | Event-sourced core with commands, events and queries | yes |
| [0016](0016-koin-di.md) | Koin for dependency injection | no |
| [0017](0017-docs-and-tests-enforced.md) | Documentation and tests are mandatory and checked | no |
| [0018](0018-first-responder-sync.md) | Version-vector sync asking the first responder | yes |
| [0019](0019-p256-key-and-signature-encoding.md) | P-256 encoding: compressed keys, low-S raw `r ‖ s` signatures over SHA-256 | yes |
| [0020](0020-wire-format-postcard-versioned-frames.md) | Wire format: canonical postcard in versioned frames | yes |
| [0021](0021-revocation-and-key-change-records.md) | Revocation, key-change and vote records | yes |
| [0022](0022-deterministic-group-rules.md) | Deterministic group rules: causal log, ordered replay, revocations win | yes |
| [0023](0023-recovery-keys-and-key-changes-in-groups.md) | Recovery keys, recovery certs and key changes in groups | yes |
| [0024](0024-encryption-sessions.md) | Encryption sessions: device keys, sealed chat, key sharing and rotation | yes |
| [0025](0025-store-port-and-sqlcipher.md) | The `Store` port, the SQLCipher adapter and saving phone state | no |
| [0026](0026-incremental-group-state.md) | Apply a message on top of the group state when it had seen everything | yes |
| [0027](0027-message-times-never-go-back.md) | Message times never go back along causality; votes judged at their message's time | yes |
| [0028](0028-sync-membership-first-and-before-sending.md) | Sync fetches membership changes first, and phones sync before sending | yes |
| [0029](0029-refusals-carry-the-proof.md) | A sync refusal carries the signed messages that put the requester out | yes |
| [0030](0030-sync-replies-sealed-per-hop.md) | Sync replies are sealed to the asking member over Olm | yes |
| [0031](0031-carry-key-changes-into-new-groups.md) | Create and Add carry members' earlier key changes | yes |
| [0032](0032-seeded-simulator-runs.md) | Simulator runs replay from one seed | no |
| [0033](0033-iroh-transport-for-the-prototype.md) | Phones talk over iroh: endpoint certificates and network packets | wire only |
| [0034](0034-hour-long-test-codes.md) | Meeting codes that last an hour, in test builds only | no |
| [0035](0035-uniffi-facade.md) | The Kotlin app calls the core through one small UniFFI object | no |
| [0036](0036-android-dev-shell.md) | The Android prototype is a dev-only shell over the UniFFI object | no |
| [0037](0037-meet-by-touch.md) | People meet by touching phones (NFC), not by scanning | step 2 built non-consensus (ADR 0045) |
| [0038](0038-meeting-on-iphone.md) | Meeting on iPhone: the iPhone reads, Bluetooth and emoji where touch can't (partly accepted: point 4; the rest Phase 9) | no (point 4 built as ADR 0045) |
| [0039](0039-removing-a-contact-on-real-phones.md) | How a phone removes a contact: who is told, and what the other phone does | no |
| [0040](0040-public-test-relay-in-dev-builds.md) | Dev builds use a public test relay unless told otherwise | no |
| [0041](0041-notifications-and-catching-up.md) | Notifications, and catching up every 15 minutes | no |
| [0042](0042-writing-a-message-queues-it.md) | Writing a message keeps it on the phone; it's sent in the background | no |
| [0043](0043-friend-relays.md) | Friends relay and hold mail for each other, by request and opt-in (proposed) | no |
| [0044](0044-byte-pipe-framing.md) | Exchanges over a byte pipe (Bluetooth), framed in `firl-ports` | no |
| [0045](0045-meeting-handshake-noise-xx.md) | Meeting handshake: Noise XX with a key commitment over iroh (Android) | no |
| [0046](0046-wake-up-tokens-and-server.md) | Wake-up tokens sealed to the server's key, and the stateless wake-up server (proposed: handing tokens over needs approval) | no (handing over: a `DirectBody` variant) |
| [0047](0047-recovery-discovery.md) | Recovery discovery: "I moved" cards in the Mainline DHT (proposed; number may change) | no |
| [0048](0048-trusted-time-for-future-dates.md) | A deterministic bound on future dates ("trusted time") (proposed: waits for the user, it slows time checks in quiet groups) | yes |
| [0049](0049-excused-revocation-is-applied.md) | A revocation whose effect ran at a final action is applied itself, never void by that effect (K31) | yes |
| [0050](0050-social-recovery-majority-of-chosen-friends.md) | Social recovery needs a majority of the chosen friends, at least 3 (K70) | yes |
| [0051](0051-supervision-known-without-the-child.md) | Recovery hands back guardian links (done); supervision known without the child's help (proposed, K72 (b)) | yes (the proposal) |
| [0052](0052-bounded-sync-planning.md) | The sync planner plans a bounded window per summary (K47) | yes (sync) |
| [0053](0053-replay-round-bound-is-a-rule.md) | The 8-round bound on cut-off replay is part of the rules, and tests record the rounds used (K7) | yes (documents an existing rule) |
| [0062](0062-onboarding-and-recovery-in-the-app.md) | Onboarding and recovery in the app: words once, checked, replaceable until the first meeting (proposed; number may change) | no |
| [0060](0060-hardware-keys-and-attestation-on-android.md) | Hardware keys on Android (Keystore, StrongBox → TEE, unlock window), the wrapped storage key, and the key attestation check (`firl-attest`, Google roots by default; proposed, number may change) | no |
| [0063](0063-three-amigos-recovery.md) | Three Amigos recovery: friends vouch in person and publish the move in the DHT; words optional; contacts look the middle way; a later recovery cert counts after 48 h (accepted; part 7 K153 to come; number may change) | yes |
| [0064](0064-waiting-chats.md) | A chat whose members' phones don't answer waits and is made later (`waiting_chats`) | no |
| [0065](0065-names-and-photos-at-the-meeting.md) | Names and photos are swapped at the meeting, inside the card (proposed) | no |
| [0066](0066-dev-fewer-vouches.md) | Dev builds can lower how many friends must vouch (1 or 2), set in the app; release builds never (Three Amigos testing) | yes |
| [0067](0067-excused-only-when-the-effect-ran.md) | A revocation's own turn is skipped only if its effect, run at a final action, took someone out (K156) | yes |
| [0068](0068-meet-over-bluetooth-up-close.md) | Meeting over Bluetooth held close (Android first; NFC in dev builds only); emoji are the check | no |
| [0070](0070-release-variant-and-release-safety.md) | A release flavour built against the core without `dev`, checked in CI for dev parts; `FLAG_SECURE`, no backups, no logging (proposed; number may change) | no |
| [0080](0080-a-build-for-friends.md) | A build for friends: the release key only in a hand-run CI environment, R8 without renaming, n0's public relay as the build's default (proposed; number may change) | no |
| [0081](0081-a-debug-log-without-content.md) | A debug log on the phone that takes no text (fixed events, numbers, enums, error types and code locations), shared by the person from You → Help (proposed; number may change) | no |
| [0090](0090-background-work-wakes-on-change.md) | The core's background work sleeps until something changes or comes due; decrypted texts kept in memory (K39; proposed, number may change) | no |
