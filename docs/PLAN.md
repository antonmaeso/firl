# firl — Technical Plan

A chat app where you can only talk to people you've met in person, groups
require everyone to have met everyone, and parents approve their children's
contacts. This plan covers the technology for **strong security**, **one
codebase for iPhone and Android**, **easy local testing**, and a **fast path to
the App Store and Google Play**.

Decisions marked **[DECIDE]** need your call. Each has a recommendation.

---

## 1. Goals and threat model

### Goals
1. Only people who met in person can talk. Only all-pairs-met groups can exist.
2. Children's contacts need a parent's approval, and parents can revoke it.
3. Keys live in **hardware** and can't be copied off the phone.
4. Any key, approval or contact can be **revoked**, and the revocation spreads to every phone.
5. Messages are **end-to-end encrypted**. Nobody in between (relay, push service, network) can read them.
6. No phone numbers, emails, usernames or real-name verification.
7. **Make the internet safer and not controlled by big companies** (the user, 2026-12-14): no company, firl included, should be able to read, stop or block people talking. Friends' devices do the work where they can (ADR 0043).

### Who we defend against

| Attacker | What they try | Defence |
|---|---|---|
| Phone thief | Read messages, impersonate the owner | Hardware keys locked behind biometrics, encrypted database, remote revocation |
| Network / Wi-Fi snooper | Read or alter traffic | End-to-end encryption, authenticated QUIC (iroh) |
| Relay / push server operator | Read messages, see who talks to whom | E2E encryption; content-free pushes; sealed push tokens; the wake-up server stores nothing |
| Stranger | Get into a chat | Must meet in person: phones touch, and what the touch carried is bound to the encrypted handshake (ADR 0037) |
| Group member with a hacked app | Add someone who hasn't met everyone | Every phone checks every rule itself |
| Child bypassing a parent | Add unapproved contacts | Every phone checks approvals; OS parental controls stop reinstalling |
| Someone holding a stolen backup | Read history | Keys and database excluded from cloud backups |

**Out of scope (document this honestly):** a jailbroken/rooted phone, malware
with OS-level control, and people forced to unlock their phone. No app can
fully defend against those.

---

## 2. Architecture overview

```
┌──────────────── iPhone ────────────────┐   ┌─────────────── Android ───────────────┐
│ SwiftUI screens                        │   │ Jetpack Compose screens               │
│ Platform adapters (Swift):             │   │ Platform adapters (Kotlin):           │
│  • Secure Enclave signer               │   │  • Android Keystore/StrongBox signer  │
│  • CoreBluetooth  • Camera/QR          │   │  • Android BLE   • CameraX/QR         │
│  • APNs + Notification Service Ext.    │   │  • FCM                                │
├────────────── UniFFI bindings ─────────┤   ├────────────── UniFFI bindings ────────┤
│              firl-core (Rust) — the SAME code on both platforms               │
│  identity • metcerts • supervision • revocation • groups • encryption (vodozemac)│
│  sync planner • storage (SQLCipher) • iroh networking • protocol versioning      │
└──────────────────────────────────────────────────────────────────────────────────┘
                 │ iroh (QUIC) internet         │ Bluetooth LE (nearby, offline)
                 ▼                              ▼
         Your own iroh relays            other phones
         + stateless wake-up server (stores nothing)
```

### Why this shape
- **All security logic in one Rust library.** It's written once, tested once, and
  audited once. Rust prevents whole classes of memory bugs.
- **UniFFI** (from Mozilla) automatically generates Swift and Kotlin bindings
  from the Rust code. Element X (the Matrix client) ships its Rust SDK to iOS and
  Android this way, so it's proven at scale.
- **UI framework (decided): Kotlin + Jetpack Compose, Android first**, built so
  it can become **Kotlin Multiplatform + Compose Multiplatform** for iPhone later
  (see 2.1 and 2.2).
- **One device per person (decided).** Your identity is your phone's hardware
  key. Moving to a new phone is a key rotation (3.5); there are no linked
  tablets or desktops.

### 2.1 UI framework options

Whatever the UI, these parts are **always native code** (Kotlin on Android,
Swift on iPhone), because they're OS features: hardware key signing, Bluetooth,
camera/QR, push handling and the iOS Notification Service Extension. They're
small modules that call into, or are called by, the Rust core.

| Option | One UI for both? | Talks to Rust core via | Notes |
|---|---|---|---|
| **Native** (Jetpack Compose + SwiftUI) | ❌ two UIs | UniFFI (mature; used by Element X) | Most direct hardware access and best platform feel. Twice the UI work. Fits Android-first: build Compose now, SwiftUI later |
| **Flutter** (Dart) | ✅ | `flutter_rust_bridge` (mature) | One UI, fast to build, good look on both. Hardware/Bluetooth/push are small native plugins you write. Adds the Dart language |
| **Kotlin Multiplatform + Compose Multiplatform** | ✅ (Compose UI on iOS too) | UniFFI for Android; iOS needs third-party bindings (e.g. Gobley) | Android code reused on iPhone. Rust ↔ Kotlin/Native bridging is the least mature piece |
| **React Native** (TypeScript) | ✅ | `uniffi-bindgen-react-native` (Mozilla, newer) | Big ecosystem. More layers (JS engine) in a security app |
| **Tauri 2 mobile** (Rust + web UI) | ✅ | Direct (it's Rust) | Whole app in Rust + HTML/CSS. The UI is a webview, which is extra attack surface, and mobile plugin support is younger |

**Recommendation:**
- If you want **one UI codebase and the fastest route to both stores: Flutter + flutter_rust_bridge.**
- If you'll do **Android first and iPhone much later**, or want the **most
  secure / polished result: Native** (Compose now, SwiftUI later).
- Avoid Tauri and React Native for this app, because of the extra layers between
  the UI and the security-critical code.

### 2.2 Chosen: Kotlin, Android first, Kotlin Multiplatform for iPhone later

The full module structure is in **section 17 (Architecture)**.

- **Android now:** Rust core → **UniFFI Kotlin bindings** → Compose app. Mature path.
- **iPhone later:** turn `app/shared` into a Kotlin Multiplatform module, so the
  same Compose screens run on iPhone via Compose Multiplatform. The Rust core
  reaches Kotlin on iPhone through Kotlin/Native bindings (e.g. **Gobley**,
  third-party: the least mature link, so test it in Phase 0).
- **Fallback if that link isn't good enough:** SwiftUI screens on iPhone using
  UniFFI's Swift bindings (mature). The Rust core, protocol and design are unchanged.
- **Rules to keep the door open:** no `android.*` imports outside
  `:platform-android` and `:app`; all hardware behind the `:platform-api`
  interfaces; view models hold no platform types (section 17.5).

---

## 3. Keys and hardware

### 3.1 Key hierarchy

| Key | Where it lives | Used for | If lost |
|---|---|---|---|
| **Device identity key** (P-256) | Secure Enclave / StrongBox (or TEE). **Can't be exported.** | Signing MetCerts, approvals, revocations; certifying the keys below | Revoke it using the recovery key, then re-key |
| **Recovery key** (P-256) | **Not on the phone.** Shown once as a QR code + 24 words to print or write down | Signing "revoke my old key, my new key is X" | Fall back to social recovery (3.4) |
| **Messaging keys** (Curve25519, vodozemac) | Encrypted database; the database key is wrapped by a hardware key | End-to-end encryption sessions | Re-created automatically |
| **iroh endpoint key** (Ed25519) | Encrypted database | Network address/transport auth | Re-created; the identity key signs the new one |

**Why P-256?** The Secure Enclave only supports P-256 (NIST curve), and P-256
is supported by hardware keystores across Android. The current prototype uses
Ed25519, so it needs a `Signer` trait with P-256 (see 3.3).

### 3.2 Hardware protection settings

**iPhone**
- The key is created inside the Secure Enclave with
  `kSecAttrAccessibleWhenUnlockedThisDeviceOnly`. It never syncs to iCloud and
  never leaves the chip.
- Access control `.biometryCurrentSet` + `.privateKeyUsage`. Re-enrolling Face ID
  invalidates the key, so a thief who adds their own face gets nothing.
- An authentication session (`LAContext`) is reused for a few minutes, so users
  don't scan their face for every message.

**Android**
- `KeyGenParameterSpec` with `setIsStrongBoxBacked(true)`, falling back to the TEE if
  StrongBox isn't present. Set `setUserAuthenticationRequired(true)` with a
  short validity window, and `setInvalidatedByBiometricEnrollment(true)`.
- **DECIDED:** phones without a hardware-backed keystore **refuse to run**. The
  app checks at first launch (Android: `KeyInfo.getSecurityLevel()` must be
  `TRUSTED_ENVIRONMENT` or `STRONGBOX`; iPhone: `SecureEnclave.isAvailable`) and
  shows a clear "this phone isn't supported" screen. The iOS Simulator and
  emulators use software keys in **dev builds only**.

### 3.3 Hardware in the Rust core
The core never touches keys directly. It calls a trait that the apps implement:

```rust
trait DeviceSigner {            // implemented in Swift (Secure Enclave) and Kotlin (Keystore)
    fn public_key(&self) -> P256PublicKey;
    fn sign(&self, msg: &[u8]) -> Result<P256Signature, SignError>; // may show Face ID
}
```

- In tests, a `SoftwareSigner` implements the same trait, so every rule can be
  tested on a laptop.
- UniFFI supports "callback interfaces", so Rust can call Swift/Kotlin for signing.

### 3.4 Key attestation (proving the key is in real hardware)
When two people meet, each phone also sends proof that its key really lives in
secure hardware **in the genuine app**:
- **Android:** Key Attestation. The keystore returns a certificate chain to
  Google's root showing the key is hardware-backed. The other phone can check it
  offline.
- **iPhone:** App Attest. The attestation is signed by Apple's App Attest root and
  covers a hash of our identity key. It can also be checked offline.
- **DECIDED:** attestation is **required in release builds**: a meeting fails if
  the other phone's attestation doesn't verify. It's switched off in dev builds so
  emulators work, and a CI check makes sure release builds have it on.

### 3.5 Recovery (losing your phone). DECIDED

**Two ways to recover** (either is enough):
1. **Recovery QR** (adults): created at setup, printed or written down (24
   words), never stored on the phone. Scanning it on a new phone signs the move.
2. **Social recovery:** **a majority of your chosen friends, at least 3**
   (3 of 5, 4 of 7; ADR 0050) meet you in person with your new phone and
   co-sign. For a **supervised child**, **one parent alone** is enough.

Either produces a signed **KeyRotation** record: "old key → new key".

**What gets recovered:**

| | Recovered? | How |
|---|---|---|
| Your identity | ✅ | Everyone who knew the old key accepts the new one |
| Contacts (MetCerts) | ✅ | The rotation carries them over. No re-meeting needed |
| Groups | ✅ all of them | Each group gets the rotation; members swap your old key for the new one, and their phones set up new encryption sessions with you |
| Parent links and approvals | ✅ | Carried over, both for parents and children |
| New messages | ✅ | From the moment groups process the rotation |
| Old message history | ❌ **Decided: fresh start** | It was only on the lost phone and is **not** re-shared by friends. A lost phone means a clean start, and nobody's old messages travel again |

**How the new phone finds your friends** (it starts knowing nothing):
- At each meeting, phones also exchange **recovery public keys** (not the
  recovery secret).
- **Social recovery:** the friends who co-sign are standing with you. Their
  phones hand over your contacts and groups (as they know them), and the
  rotation spreads from there.
- **Recovery QR (alone):** the new phone publishes a small signed "Alice moved,
  here's how to reach her" record in iroh's public address directory, keyed by
  your recovery public key. Your contacts' apps check this for the people they
  know. Once one contact connects, everything else follows by normal sync.
  Our own server still stores nothing.

**Safety rules:**
- **Everyone is told:** contacts see "Alice moved to a new phone" with an emoji
  code they can check the next time they meet.
- **Waiting period for social recovery:** 48 hours, during which the old key can
  cancel it (protects against 3 friends ganging up to steal your identity).
  Recovery-QR moves and parent moves for a child take effect immediately.
- The old key is **revoked** by the same record, so a stolen phone is cut off.
- The recovery QR is as powerful as your phone, so the app tells users to keep it
  somewhere safe (like a spare house key).

---

## 4. Revocation (the new feature)

Every revocation is a small **signed record**. Records sync **before** anything
else, are stored permanently, and are checked by every rule on every phone.

| Revocation | Who can sign it | Effect |
|---|---|---|
| **Device key revoked** (lost/stolen phone) | Recovery key, k-of-n social recovery, a parent (for a child), or the device itself | Key is dead everywhere: removed from all groups, its future messages rejected, encryption sessions rotated |
| **Key rotation** (new phone) | Same as above | Old key revoked, new key takes over its contacts and groups |
| **Parent approval revoked** | That child's parent | **Decided:** the child leaves every group containing that contact, and can't be re-added with them unless the parent approves again |
| **Contact removed** ("unfriend") | Either person in the MetCert (one side is enough) | The MetCert stops counting, so the two can't share a new group. **Decided:** the person who unfriended automatically leaves every group they share with the other person. (Leaving can only remove yourself, so unfriending can't be used to kick others out.) |
| **Guardianship ended** (child grows up) | Parent, or an end date set at creation | The child becomes unsupervised |
| **Member removed from a group** | **Decided: majority vote.** Removal happens once **more than half of the other members** have signed a vote. Votes expire after 7 days. Anyone can always leave by themselves | Removed, and every member's encryption session rotates |

### Making revocation take effect quickly and safely
- **Revocations go first:** the sync summary includes a revocation counter, and
  missing revocations are fetched before messages.
- **Pushed on every channel:** iroh, Bluetooth, and a content-free push wake-up.
- **Encryption rotation:** when someone is removed or revoked, every remaining
  member starts a new sending session, shared only with remaining members. The
  removed key can't read anything new, even if it held old session keys.
- **Exposure window:** a phone that is offline hasn't heard about the revocation
  yet. That's unavoidable in P2P. It's limited because a stolen phone's key also
  needs the owner's biometrics. Show the user "revocation reached 4 of 5 members".

### Ordering
Two conflicting changes at the same time (e.g. "add Dan" while Dan's approval is
being revoked) need one deterministic rule so every phone ends in the same state:
- **Revocations win.** If a revocation and an action that depends on the revoked
  thing are concurrent, the action is void, **unless the action was already
  final**: every other member had acknowledged it before learning of the
  revocation (decided by the user 2026-12-12; ADR 0022). Then the action
  stands and the revocation still takes effect (the unfriender / the child
  leaves), so a member can't undo a settled add by claiming not to have seen
  it. Honest phones acknowledge membership changes with a content-free `Seen`.
  A revocation counts by its own signatures wherever it is posted, even
  inside a message that is itself void (e.g. posted by someone no longer a
  member): it only ever makes adds harder (decided by the user at the Gate 1
  review, 2026-12-14; K8).
- For two adds at once that together break the all-pairs rule: keep the one
  **first in the deterministic order**, void the other. The order is causal
  order; among messages whose dependencies are all placed, the one with the
  lower entry hash goes first (`BLAKE3("firl/entry" ‖ frame)`; ADR 0022). In the simple
  case of two concurrent adds that is "the lower hash wins". Every phone
  computes the same answer. (This precise wording was confirmed by the user
  at the Gate 1 review, 2026-12-14; K12.)

---

## 5. Encryption

**DECIDED: vodozemac (Olm + Megolm).** MLS is kept in mind for later if decentralised MLS matures.

| | vodozemac (Olm/Megolm) | MLS (openmls) |
|---|---|---|
| Works without a central server ordering changes | ✅ Designed for decentralised Matrix | ⚠️ Needs all members to agree on one order of group changes, which is hard P2P |
| Maturity | Rust, used by Element on millions of devices, audited (Least Authority, 2022) | Newer IETF standard (RFC 9420), Rust impl is good |
| Post-compromise security | Pairwise (Olm): yes. Group (Megolm): only when sessions rotate | Built-in |
| Fit for small friend groups | ✅ | ✅ |

**How it fits together:**
- **Pairwise:** each pair of contacts has an Olm session (double ratchet), set up
  at the in-person meeting. The hardware identity key signs the Olm device keys,
  so they're tied to the person you met.
- **Groups:** each member has a Megolm sending session, shared with the other
  members over their pairwise Olm channels.
- **Rotation (decided):** each member's group sending session rotates after
  **100 messages or 7 days, whichever comes first**, and **always** on any
  membership change, unfriend or revocation (required so removed people can't
  read new messages).
- The existing rules (MetCerts, supervision, revocation) decide **who** gets keys.
  Encryption only enforces it.
- The sync protocol carries **ciphertext**. Signatures and the per-author
  numbering stay as they are, and relaying phones can't read anything.

---

## 6. Meeting in person (touch)

✅ **Decided (ADR 0037, 2026-12-13): people touch phones (NFC) instead of
scanning QR codes, and the handshake runs over the internet (iroh) instead of
Bluetooth.** The touch carries what the QR code below would: the one-time
key, the time, and where to reach the phone. Steps 3 to 5 stay, over iroh.
Both people confirm before anything is signed. Open: phones without NFC, and
iPhone to iPhone.

✅ **Changed (ADR 0068 point 13, 2026-12-20): the touch goes over Bluetooth LE
on every phone**, held within about 10 cm; NFC is in dev builds only. The
handshake and the emoji stay as below, and the emoji are the check.

✅ **Decided (ADR 0038 point 4, 2026-12-14; built in ADR 0045):** one
handshake for every carrier: the touch carries a **commitment** to a one-time
key, then **Noise XX** runs over iroh; both phones check the revealed key
against the commitment, show 4 emoji derived from both one-time keys and the
touch, and sign the MetCert only after both people confirm. Android first.

**Deferred to Phase 9 (iPhone), rest of ADR 0038:** an iPhone can read a
touch but can't answer as a card outside the EEA, so an iPhone always reads.
Where touch can't work (iPhone to iPhone, phones without NFC), Bluetooth LE
carries the payload and both people compare the emoji; a one-way QR scan is
the fallback.

The original design, for its reasoning and as a possible fallback:

### The earlier design: QR + Bluetooth

The current prototype checks Bluetooth signal strength, which can be spoofed.
The improved handshake **cryptographically binds** the QR scan to the Bluetooth
channel:

1. Each phone shows a QR code with: protocol version, a **one-time handshake
   key** (ephemeral X25519), a random Bluetooth service id, and a timestamp.
2. Both scan. Each phone now knows the other's one-time key **from the camera**,
   which can't be faked remotely.
3. They connect over Bluetooth LE and run a **Noise** handshake (KK pattern,
   `snow` crate; ADR 0038 proposes XX with a key commitment) using those keys. A relay attacker can't complete it without
   the keys the cameras saw.
4. Inside that encrypted channel they exchange identity keys, attestations
   (3.4) and Olm keys, and both sign the MetCert.
5. **Both screens show the other person's name and photo, plus a 4-emoji code.**
   Both confirm the emoji match and that it's the right person.
- QR codes expire after 30 seconds and are single-use.
- **Optional:** use **UWB distance** on phones that have it (newer iPhones,
  some Android) to require being within ~1 m.
- The same channel is used to **link a parent and child** and for **social recovery**.

Fallback if Bluetooth fails: both scan a **second** QR code, so data goes both
ways by camera. This is slower but works everywhere.

---

## 7. Networking

| Need | Technology |
|---|---|
| Internet P2P | **iroh** (Rust, QUIC, hole punching), running inside the core |
| Relay fallback | **Self-hosted `iroh-relay`** in 2–3 regions (small VPS each). Never use someone else's relays in production. *Accepted, not built yet (ADR 0043): friends you met can relay for you, by request, with firl's relays last* |
| Nearby / offline | **Bluetooth LE** with L2CAP channels for speed. Native code feeds bytes into the core through a `Transport` trait |
| Phone was offline | Phones catch each other up (the existing sync planner). No mailbox on a server (decided); friends' phones may hold sealed mail (ADR 0043) |
| Waking a sleeping iPhone | **APNs** push. A **Notification Service Extension** runs the Rust core briefly to fetch and decrypt, then shows the notification. Android: **FCM** data message |

### The wake-up server (stateless, holds no data). DECIDED: no mailbox
Phones that are asleep can only be woken through Apple's/Google's push services
(or UnifiedPush on Android), so a tiny server is needed. It **stores nothing**:
no database, no accounts, no messages, no logs of requests.

**Sealed push tokens:** the server never keeps a phone's push address. The
phone carries it instead:
1. Bob's phone gets its push token (APNs / FCM / UnifiedPush endpoint).
2. It encrypts the token with the **server's public key** → a "sealed token" only
   the server can open.
3. Bob gives the sealed token to his contacts (at the meeting, and via sync if it
   changes). They can't read it.

**Sending:**
1. Alice's phone tries to reach Bob directly (iroh / Bluetooth).
   If Bob's app is open he's reachable, so the message is delivered and **no push is sent**.
2. Only if Bob is unreachable: Alice sends Bob's sealed token to the server.
3. The server opens it **in memory**, sends a **content-free** wake-up push, and forgets it.
4. Bob's phone wakes and fetches the encrypted message **directly from Alice's
   phone** (on iPhone, inside the Notification Service Extension), decrypts it
   and shows it. If Alice has gone offline by then, Bob gets a generic
   "New message" and the message arrives at the next sync.

- **Presence is decided by the sender**, not tracked by the server: no push if
  the recipient is reachable.
- **Abuse limit:** per-token rate limiting, kept in memory only.
- **What it can still see:** briefly, in memory, a push token and the sender's IP.
  Request logging is turned off. Apple/Google see that *some* push reached the phone.
- Token format, hand-over, rate limit and keys: ADR 0046 (`firl-wake`, `firl-wake-server`).
- Open source, so anyone can check it stores nothing. **You** must host it, because
  APNs/FCM only accept pushes signed with the app publisher's credentials.

**No store-and-forward mailbox (decided).** If nobody who has a message is
online, it waits. This is reduced by:
- **Any member relays:** every group member's phone can pass on any message,
  because messages are signed and encrypted. Bigger groups → fewer delays.
- **Optional home node:** a user can mark an always-on device they own (e.g. an
  old Android phone on a charger) as a relay member device that stays online.
  It's the same person's device in "relay only" mode: it holds the encrypted
  group data and passes it on, but can't send as the user. *Open: this needs a
  careful exception to "one device per person", so it's v2.*
- **Mailbox-ready protocol:** messages are self-contained encrypted blobs, so an
  optional mailbox can be added later without changing the protocol.

### Friend relays and mailboxes (ADR 0043; mailboxes built in the core, relaying live traffic not yet)
People can relay for friends they met, by request: a friend asks, you accept,
decline or stop. A relay forwards only between people its owner accepted.
**Phones only** (the user, 2026-12-18: no home Pi or PC relays): a phone
relays in short wake windows and all the time while charging on Wi-Fi, never
in the background on iPhone. Phones try: direct, friend phone relays, the
public relay last; so `EndpointCert` carries a short list of
relays. A friend relay can't read anything, but sees who talks to whom and
when, and knows those people; the app says so when asking and accepting.
**Friend mailboxes** (the user wants them, 2026-12-14): when Bob is away,
Alice leaves the message with a friend of both who relays for Bob, sealed to
a mailbox key of Bob's and padded, so the holder can't read it or tell what
it is. Alice gets a receipt and sees "waiting with a friend". The holder's
app shows nothing about it (one ask covers relaying and mail). Where
possible Alice hands it over through a go-between, another friend, so the
holder doesn't learn it's from her; its device still learns that someone
left something for Bob, and when he picked it up. Capped (1 MB per friend, 5 MB in total
on a phone by default, set in Settings; 14 days; full means refused, never dropped). firl's servers
still hold nothing. Hard-to-block, company-free delivery is a goal (goal 7);
the rest of it gets its own ADR.

### Protocol versioning
Phones update at different times. Every message and handshake carries a
protocol version. Each app supports the current version and the previous one.
Breaking changes need two releases.

---

## 8. Data on the phone

- **SQLite + SQLCipher** (encrypted database). The database key is randomly
  generated and **wrapped by a hardware key** (Keychain `ThisDeviceOnly` /
  Android Keystore AES key).
- **No cloud backups:**
  - iOS: `isExcludedFromBackup` on files, `ThisDeviceOnly` keychain items.
  - Android: `android:allowBackup="false"` + `dataExtractionRules`.
- **Screen privacy:** Android `FLAG_SECURE` (blocks screenshots and recents
  thumbnail). iOS: blur the app-switcher snapshot.
- **Optional:** disappearing messages, and a panic wipe that revokes the key and
  deletes everything.
- **Delete identity** button: revokes the key and wipes the app. Apple requires
  account deletion (Guideline 5.1.1(v)), and this satisfies it.

---

## 9. Supervision on real devices

The in-app rules are enforced cryptographically (already built and tested).
On a child's device:
- The parent sets up the phone with **Screen Time** (iOS, Family Sharing) or
  **Family Link** (Android), to block deleting/reinstalling the app and
  installing other chat apps. The onboarding should guide parents through this.
- **Parent dashboard** on the parent's phone: list of the child's contacts and
  groups, pending approval requests (name + photo taken at the meeting),
  approve/revoke buttons.
- Approval requests travel to the parent over the normal encrypted pairwise channel.
- Both stores now offer **age-signal APIs** (Apple's Declared Age Range, Google
  Play Age Signals) because of new age-assurance laws. Use them to suggest
  supervised setup for under-16s, but don't rely on them as security.

---

## 10. Testing: everything locally, easily

The **mandatory testing policy** (unit, integration and end-to-end, and what
every change must include) is in **section 19**. This section describes the
tools and environments.

### Layer 1: Rust core on your laptop (most tests live here)
- Unit tests + the **phone simulator** (already exists, 26 tests). Extend it with:
  - seeded randomness → every failure is reproducible with one number
  - packet loss, delay, network partitions, phones rebooting mid-sync
  - revocation races (revoke vs. add at the same time)
- **Property tests** (`proptest`): e.g. "after any random sequence of meetings,
  adds, removes and revocations, no group ever contains two people who haven't
  met", and "all phones end in the same state after syncing".
- **Fuzzing** (`cargo fuzz`) of every decoder: messages, QR payloads,
  handshakes, sync requests. Runs locally and in CI.
- **Crypto test vectors** for signatures, handshakes and rotation.
- `SoftwareSigner` stands in for hardware keys.
- Command: `cargo test` (seconds), `cargo fuzz run <target>` (as long as you like).

### Layer 2: real networking on one machine
- A **CLI version of the app** (`firl-cli`) built on the same core.
- A `docker compose` setup: an `iroh-relay`, the wake-up server (+ ntfy), and N CLI
  "phones", with **Toxiproxy** to inject latency and outages.
- Scripted scenarios (e.g. `./scenarios/offline-catchup.sh`) run the full stack:
  real iroh, real encryption, real storage.
- In-memory Bluetooth (a byte pipe) tests the handshake logic without radios.

### Layer 3: bindings
- Swift tests (XCTest) and Kotlin tests (JUnit) call the generated bindings, to
  catch FFI mistakes early. They run on macOS / Linux.

### Layer 4: apps on emulators
- **Maestro** for end-to-end UI flows on both platforms, using one simple YAML per flow.
- **Dev builds only:** a "paste QR code" option and software keys, so two
  emulators can "meet". Compiled out of release builds (a Rust feature flag + a
  build variant), with a CI check that release binaries don't contain them.
- Limits of emulators: the iOS Simulator has **no Secure Enclave** and **no
  Bluetooth**. The Android emulator has a software-backed Keystore but no
  StrongBox.

### Layer 5: real phones (hardware keys, Bluetooth, camera, push)
- Minimum kit: **2 iPhones + 2 Android phones** (one older, one newer each).
- A short manual checklist for each release: meet, group, offline catch-up,
  parent approve/revoke, lost-phone recovery, push wake-up.
- Optional: cloud device farms (Firebase Test Lab, BrowserStack) for wider coverage.

### Layer 6: security checks
- CI: `cargo clippy`, `cargo audit` / `cargo deny` (known-vulnerable or
  badly-licensed dependencies), dependency pinning.
- Write a **threat model document** and keep it updated.
- **Before public launch: an external security audit** of the protocol and core
  (firms like Trail of Bits, NCC Group, Least Authority, Cure53). Budget weeks,
  and money. Strongly recommended for anything marketed as "very secure" or used by children.

### CI (GitHub Actions or similar)
- Linux runner: Rust tests, fuzz smoke tests, Android build + emulator Maestro run, docker scenarios.
- macOS runner: iOS build, Swift binding tests, iOS Simulator Maestro run.

---

## 11. Releasing to the stores quickly

### Company and accounts (decided)
- Company: **firl** (*friends in real life*). Register it, then get a free
  **D-U-N-S number** for it (needed by Apple, and for Google organisation accounts).
  Start this during the beta, because it can take a while.
- Develop and test on **personal** developer accounts. Transfer to **firl**
  organisation accounts **before the public launch**, then re-test pushes (the
  push keys belong to the account).
- **Choose the app's package name / bundle id now, under the company's
  domain** (e.g. if you own `firl.app`: `app.firl.android` / `app.firl.ios`).
  On Google Play the package name **can never change**, even after transfer.
- Before committing to the name, check it's free: company register, trademark
  search (UK IPO / USPTO / EUIPO), domain names, and the App Store / Play store
  for apps with the same or a confusingly similar name.

### One-time setup
- **Apple Developer Program:** $99/year. **Google Play Console:** $25 once.
  - An organisation account needs a D-U-N-S number (free, can take a while).
    **Start this early.**
- **fastlane** for both stores: `match` (iOS signing), `pilot` (TestFlight),
  `supply` (Google Play). One command per release.

### Beta channels
- **TestFlight**
  - Internal testers: up to 100, no review, minutes after upload.
  - External testers: up to 10,000, needs a light beta review.
- **Google Play**
  - Internal testing: up to 100 testers, almost instant.
  - Closed testing.
- ⚠️ **New personal Google Play accounts must run a closed test with at least
  12 testers for 14 days** before going to production. Plan for this, or use an
  organisation account.

### Things that can slow review down, and how to prepare
| Topic | What's needed |
|---|---|
| User-generated content (Apple 1.2, Google UGC policy) | In-app **block** and **report**, plus a published way to contact you about abuse. In P2P you can't read content, but you must offer reporting (e.g. the reporter can choose to send specific messages to you) and respond |
| Children | **Decided: 13+ app**, with **opt-in guardian mode**. Not listed in Apple's Kids Category or as designed for children on Google Play, which avoids their stricter rules. Still needs a careful privacy policy and an honest age rating |
| Encryption export | Both stores ask. Standard E2E messaging encryption usually qualifies for the mass-market exemption, but it must be declared (`ITSAppUsesNonExemptEncryption` on iOS). Check the current rules when you file |
| Privacy labels / Data safety form | Easy for this app: almost nothing collected |
| Account deletion | The "delete identity" button (section 8) |
| Background Bluetooth & notifications | Explain the use in the permission prompts and in review notes |

### Release habits
- **Staged rollouts** (Play: percentage rollout; App Store: phased release).
- Keep the previous protocol version working (section 7).
- A **kill switch for features** needs a server, so keep the tiny server's config
  endpoint as the place for it, or ship without one.

---

## 12. Tech stack summary

| Area | Choice |
|---|---|
| Core language | Rust |
| Bindings | UniFFI → Swift + Kotlin |
| UI | SwiftUI, Jetpack Compose |
| Identity / authority signatures | P-256 in Secure Enclave / StrongBox / TEE |
| Pairwise + group encryption | vodozemac (Olm + Megolm) |
| Meeting handshake | Touch over Bluetooth LE held close (key commitment; ADR 0068; NFC in dev builds) + Noise XX (`snow`) over iroh + emoji check (ADR 0045); iPhone / one-way QR carriers in Phase 9; optional UWB |
| Internet transport | iroh + self-hosted iroh-relay |
| Storage | SQLite + SQLCipher, hardware-wrapped key |
| Push | UnifiedPush/FCM (Android), APNs + Notification Service Extension (iPhone), tiny **stateless** open-source wake-up server with sealed tokens |
| Testing | cargo test, proptest, cargo-fuzz, phone simulator, docker compose + Toxiproxy, XCTest/JUnit, Maestro, real devices |
| Release | fastlane, TestFlight, Play internal → closed → production |

---

## 13. Roadmap

The full roadmap, the MVP scope and the Phase 0 guide are in **`ROADMAP.md`**.
In short: Phase 0 experiments → Rust core v2 → networking & devnet → Android
MVP app → friends test (**MVP**) → v1 features → security audit → Android launch
→ iPhone.

Since 2026-12-12 a fast track to a working prototype (two computers, then two
Android phones, through a Raspberry Pi relay) comes first: `ROADMAP.md` §1a.

---

## 14. Changes to the existing prototype
- Replace direct Ed25519 use with the `DeviceSigner` trait (P-256), keeping a software signer for tests.
- Add records: `KeyRotation`, `KeyRevocation`, `ApprovalRevocation`, `ContactRevocation`, `GuardianshipEnd`.
- Sync: revocations first; ordering rules from section 4.
- Replace the in-memory `Replica` storage with SQLCipher behind a `Store` trait (in-memory version kept for tests).
- Upgrade the meeting exchange to the Noise-bound handshake (section 6).
- Seeded randomness in the simulator.

---

## 15. Open decisions

| # | Decision | Recommendation |
|---|---|---|
| 1 | UI framework | ✅ **Decided: Kotlin + Compose, Android first; Kotlin Multiplatform for iPhone later (SwiftUI fallback)** |
| 2 | Phones without a hardware keystore | ✅ **Decided: refuse to run** |
| 3 | Attestation required? | ✅ **Decided: required in release builds, off in dev builds** |
| 4 | Olm/Megolm vs MLS | ✅ **Decided: vodozemac (Olm + Megolm)**; group sessions rotate every 100 messages or 7 days, and on every membership change |
| 5 | One device per person, or several (phone + tablet)? | ✅ **Decided: one device per person.** A new phone = key rotation (3.5) |
| 6 | Recovery method | ✅ **Decided: recovery QR/words, or a majority of your chosen friends, at least 3 (3 of 5; ADR 0050), in person (48 h waiting period); one parent for a child.** Recovers identity, contacts and all groups (3.5) |
| 7 | Store-and-forward mailbox server | ✅ **Decided: no mailbox.** Stateless wake-up server only; members relay for each other. *Changed by ADR 0043: friends' devices may hold sealed mail for each other; firl's servers still hold nothing* |
| 8 | Who can remove group members | ✅ **Decided: majority vote** (more than half of the other members); anyone can leave |
| 9 | Unfriending someone you share groups with | ✅ **Decided: one-sided unfriend is enough; the person who unfriended leaves the shared groups** |
| 10 | Revoked approval for a child | ✅ **Decided: the child leaves every group containing that contact** |
| 11 | Target ages | ✅ **Decided: 13+.** Guardian mode is **opt-in** (e.g. a parent and a 13–15-year-old choose to set it up) |
| 12 | Individual or organisation developer account | ✅ **Decided: personal account for development and testing; organisation account under the company *firl* (friends in real life) before public launch** |
| 13 | After recovery, re-share old message history? | ✅ **Decided: no. A lost phone is a fresh start** |
| 14 | Architecture style | ✅ **Decided: ports and adapters, sans-IO engine, policies as plug-ins, event-sourced record log, commands-in/events-out API** (section 17) |
| 15 | Crate granularity | ✅ **Decided: start with fewer crates (17.3) and split along the documented boundaries as they grow** |
| 16 | Dependency injection (Kotlin) | ✅ **Decided: Koin** (works with Kotlin Multiplatform) |
| 17 | Documentation and testing | ✅ **Decided: every module documented; interaction docs kept current; unit + integration + e2e tests required; enforced by CI and `CLAUDE.md`** (sections 18, 19) |
| 18 | Friends relaying and holding mail for each other | ✅ **Decided (ADR 0043, 2026-12-20):** opt-in, by request, only between people who met; friends' phones only, no home relays; the public relay last; friends hold sealed, text-only mail, a few MB set in the app. |

---

## 16. Local development setup (Mac + Linux)

Everything here is free. **Tools are installed as they're needed**: each step
of the roadmap gives the exact commands at the point they're first used. This
section is the full reference.

The **Mac** is the main development machine: it's the
only one that can build iPhone apps, and it can do Android too. The **Linux**
machine is the always-on **local test network** (relay, push, flaky-network
simulation), the place for long fuzzing runs, and a second Android build
machine.

### 16.1 Who does what

| Task | Mac | Linux |
|---|---|---|
| Write code (Rust core, Kotlin, Swift) | ✅ main | optional |
| `cargo test` / simulator / property tests | ✅ | ✅ |
| Build + run the **Android** app (emulator and real phone) | ✅ | ✅ (optional) |
| Build + run the **iPhone** app | ✅ **only here** | ❌ impossible |
| Local relay, push server (ntfy), Toxiproxy | possible | ✅ **main**: always on, reachable by phones over Wi-Fi |
| `docker compose` multi-phone scenarios | possible | ✅ main |
| Long fuzzing runs (hours) | short runs | ✅ main |
| Maestro UI tests | ✅ | ✅ (Android only) |

### 16.2 Mac setup

**Apple Silicon note:** the Android emulator on an M-series Mac runs ARM
system images, so the emulator and real phones both use the
`aarch64-linux-android` Rust target. No x86 Android target is needed on the Mac.

Apple's command-line tools (needed by everything else):
```bash
xcode-select --install
```

Homebrew (package manager), if not installed: follow https://brew.sh

Rust:
```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

Rust targets for Android phones/emulator and for iPhone + iPhone simulator:
```bash
rustup target add aarch64-linux-android aarch64-apple-ios aarch64-apple-ios-sim
```

Nightly toolchain (only for fuzzing):
```bash
rustup toolchain install nightly
```

Rust helper tools:
```bash
cargo install cargo-ndk cargo-nextest cargo-audit cargo-deny cargo-fuzz cargo-llvm-cov
```

Docs checks (link checker, Node.js for the diagram renderer):
```bash
brew install lychee node
```
```bash
npm install -g @mermaid-js/mermaid-cli
```

Apps and tools via Homebrew (Android Studio, Docker, phone screen mirroring, Java for Maestro):
```bash
brew install --cask android-studio
```
Containers: **Rancher Desktop** (already installed). In Rancher Desktop →
Preferences → Container Engine, choose **dockerd (moby)** so the normal `docker`
and `docker compose` commands work.
```bash
brew install scrcpy
brew install --cask temurin@21
```

Maestro (UI test runner):
```bash
curl -fsSL "https://get.maestro.mobile.dev" | bash
```

Then, by hand:
1. **Xcode** from the Mac App Store. Open it once to accept the licence and
   install the iOS simulator. In Xcode → Settings → Accounts, sign in with your
   Apple ID. The free account can install apps on **your own** iPhone for testing
   (they expire after 7 days). The $99 program is only needed for TestFlight / App Store.
2. **Android Studio** → SDK Manager → SDK Tools: tick **NDK (Side by side)** and
   **Android SDK Platform-Tools**. Then Device Manager → create an emulator
   (a recent Pixel, ARM image).
3. Add to `~/.zshrc` (adjust the NDK version to the one installed), then
   open a new terminal and check with `adb version` and `java -version`:
   ```bash
   export ANDROID_HOME="$HOME/Library/Android/sdk"
   export ANDROID_NDK_HOME="$ANDROID_HOME/ndk/<version>"
   export PATH="$PATH:$ANDROID_HOME/platform-tools:$ANDROID_HOME/emulator"
   export JAVA_HOME="$(/usr/libexec/java_home -v 21)"
   ```
   Java 21 is what CI and the S1 spike use. Homebrew's `openjdk` formula
   isn't found by `java_home`; the `temurin@21` cask is. Android Studio's
   own Java works too: `export JAVA_HOME="/Applications/Android Studio.app/Contents/jbr/Contents/Home"`.
   Phones over Wi-Fi instead of a cable: `docs/running.md` §5.
4. **Rancher Desktop** (already installed): set the container engine to
   **dockerd (moby)** as above, and give it at least 4 GB of memory.
5. Editors:
   - **Zed** (already installed) for the Rust core and docs. Rust support
     (rust-analyzer) is built in.
   - **Android Studio** (IntelliJ-based) for the Kotlin/Compose app: Compose
     previews, Gradle, the emulator and the debugger. Install the **Kotlin
     Multiplatform** plugin when the iPhone work starts.
   - **Xcode** only for the small Swift parts and for building/signing the iPhone app.

### 16.3 Linux setup (Ubuntu/Debian assumed)

Build tools, Git, curl:
```bash
sudo apt update && sudo apt install -y build-essential git curl pkg-config
```

Docker: install Docker Engine + the compose plugin from Docker's official
instructions for your distro (https://docs.docker.com/engine/install/), then
let your user run it without sudo:
```bash
sudo usermod -aG docker $USER
```

Rust, nightly for fuzzing, and the tools:
```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```
```bash
rustup toolchain install nightly
```
```bash
cargo install cargo-nextest cargo-audit cargo-deny cargo-fuzz cargo-llvm-cov
```
```bash
cargo install iroh-relay --features server
```

Docs checks (link checker, Node.js for the diagram renderer):
```bash
cargo install lychee
```
```bash
sudo apt install -y nodejs npm && sudo npm install -g @mermaid-js/mermaid-cli
```

Optional, to also build/run Android on Linux: install Android Studio
(https://developer.android.com/studio), the NDK as on the Mac, and:
```bash
rustup target add aarch64-linux-android x86_64-linux-android
```
```bash
cargo install cargo-ndk
```
The emulator needs hardware virtualisation. Check `ls /dev/kvm` exists, and
add yourself to the `kvm` group if needed.

### 16.4 The Linux box as the local test network

The repo will contain a `devnet/docker-compose.yml` that starts:

| Service | Port | Purpose |
|---|---|---|
| `iroh-relay` (dev mode) | 3340 | Local relay. Phones and CLI "phones" connect through it |
| `ntfy` | 8080 | Local UnifiedPush server for wake-ups |
| `toxiproxy` | 8474 (control) | Adds delay, packet loss and outages on demand |
| `firl-cli` × N | — | Simulated phones running the real core over the real network |

Start it:
```bash
cd devnet && docker compose up -d
```

- **Real phones on the same Wi-Fi** use the Linux box's LAN IP in **debug builds**
  (e.g. `http://192.168.1.50:3340`). Release builds always use the real relays.
- Debug builds allow plain `http://` to the local network only (Android
  `network_security_config` for debug; iOS `NSAllowsLocalNetworking`).
- Give the Linux box a **fixed LAN IP** (router setting), and open ports 3340 and
  8080 in its firewall for the local network only.
- Nothing on this box needs to be reachable from the internet.

### 16.5 Phones

- **Android phone(s):** Settings → About → tap *Build number* 7 times →
  Developer options → turn on **USB debugging** (and **Wireless debugging** to
  test without a cable: `adb pair`). Connect, accept the prompt, and check:
  ```bash
  adb devices
  ```
- **iPhone (when iOS starts):** connect by cable, trust the Mac, turn on
  Settings → Privacy & Security → **Developer Mode**, then run the app from Xcode.
- Two real phones are needed for Bluetooth meetings, camera QR scanning,
  hardware keys (StrongBox / Secure Enclave) and real push wake-ups.

### 16.6 Check everything is installed

On the Mac:
```bash
rustc --version && cargo nextest --version && cargo ndk --version
```
```bash
xcodebuild -version && xcrun simctl list devices available | head
```
```bash
adb --version && emulator -list-avds && maestro --version && docker compose version
```

On Linux:
```bash
rustc --version && docker compose version && iroh-relay --version
```

### 16.7 Daily workflow

```
Mac:    edit code
Mac:    cargo nextest run                 → all rules, seconds
Mac:    build app → run on emulator       → screens & flows (Maestro)
Linux:  docker compose up (devnet)        → relay + push + flaky network, always on
Mac:    run app on 2 real phones, pointed at the Linux devnet
                                          → Bluetooth meeting, hardware keys, push
Linux:  cargo fuzz run <target> overnight → finds parsing bugs
```

### 16.8 Later, optional
- **CI:** GitHub Actions free minutes (macOS runner for iOS, Linux runner for
  everything else), or run a self-hosted runner on the Linux box for free.
- **Distribution from the Mac:** fastlane (`brew install fastlane`) once you
  start TestFlight / Play uploads.

---

## 17. Architecture (highly modular)

### 17.1 Principles
1. **Ports and adapters.** The core defines interfaces ("ports") for everything
   outside it: keys, storage, network, Bluetooth, clock, randomness, push,
   discovery. Swappable modules ("adapters") implement them.
2. **Sans-IO engine.** Rules, sync, the meeting handshake and recovery are pure
   state machines: inputs in, decisions out. No network, disk or clock access
   inside them. Deterministic, fast to test, easy to audit.
3. **Dependencies point inward only.** UI → app wiring → adapters → engine →
   rules → foundation. Never the reverse. Checked by CI (17.6).
4. **Policies are plug-ins.** Each rule set (all-pairs met, guardian approvals,
   membership/voting/unfriend, revocation) implements one `Policy` interface. The
   policy engine runs all of them on every action and returns accept / wait /
   reject with a reason.
5. **Event sourcing.** The ordered log of signed records (MetCert, Add, Vote,
   Revocation, Rotation, messages…) is the source of truth. All state is rebuilt
   from it. This gives replay for debugging, simulation and audits.
6. **Commands in, events out.** Apps send commands (`SendMessage`,
   `StartMeeting`, `ApproveContact`…), listen to events (`MessageReceived`,
   `ContactAdded`, `MemberRemoved`…), and read query models (chat list, contact
   list). The UI never reaches into core internals.

### 17.2 Layers

```
┌──────────────────────────── Android / iPhone app ─────────────────────────────┐
│ feature modules (screens + view models) → :domain → :core-bridge              │
│ platform adapters: Keystore signer, BLE, camera/QR, push, DB key              │
└──────────────────────────────────────┬────────────────────────────────────────┘
                              UniFFI   │  commands ↓   events ↑   queries
┌──────────────────────────────── Rust core ────────────────────────────────────┐
│ firl-ffi       thin facade over firl-node                                     │
│ firl-node      orchestrator: wires ports + adapters, async event loop         │
│ adapters       firl-store-sqlcipher, firl-net-iroh (+ memory adapters)        │
│ engine         sync · handshake · sessions (vodozemac) · recovery  (sans-IO)  │
│ rules          policy engine + policies: meet · guardian · membership ·       │
│                revocation; group state rebuilt from the log                   │
│ foundation     types · crypto · protocol (wire encoding, versions, records)   │
│ ports          DeviceSigner · Store · Transport · Clock · Rng · Discovery ·   │
│                WakeSender                                                     │
└───────────────────────────────────────────────────────────────────────────────┘
```

### 17.3 Rust crates (starting set)

Start with these. Each has the internal module boundaries of the finer design,
so a crate can be split later without redesign.

| Crate | Contains | May depend on | Consensus-critical |
|---|---|---|---|
| `firl-types` | ids, public keys, time, error types | — | ✅ |
| `firl-crypto` | P-256 verify, hashing, Noise wrapper | types | ✅ |
| `firl-protocol` | wire encoding + **protocol versions**; all signed records and their verification | types, crypto | ✅ |
| `firl-ports` | the port traits + in-memory/test adapters | types, protocol | — |
| `firl-rules` | `Policy` trait, policy engine, the policies (meet, guardian, membership, revocation), group state from the log | protocol | ✅ |
| `firl-engine` | sync planner, meeting handshake, sessions (vodozemac + rotation), recovery | rules, protocol, ports | ✅ (sync/sessions protocol) |
| `firl-store-sqlcipher` | `Store` adapter | ports | — |
| `firl-net-iroh` | `Transport` + `Discovery` adapters | ports | — |
| `firl-node` | orchestrator, commands/events/queries API | everything above | — |
| `firl-ffi` | UniFFI facade | node | — |
| tools: `firl-sim`, `firl-cli`, `firl-wake-server` | simulator, terminal client, wake-up server | as needed (the server: types, crypto, protocol only) | — |

### 17.4 Two kinds of module
| Kind | Rule |
|---|---|
| **Consensus-critical** (✅ above) | Every phone must run **identical** logic, or phones disagree about who's in a group. Never optional, never feature-flagged off. Any behaviour change needs a **new protocol version**, an ADR (18.4), updated property tests, and only activates when every member of the group supports that version |
| **Local** (adapters, UI features, push, storage) | Free to swap, add or leave out per platform or build, as long as the port contract tests pass |

Example: guardian mode's **screens** are an optional feature module, but its
**policy** is in every build. Otherwise a phone without it could accept an add
that a supervised child's phone rejects.

### 17.5 Android modules (Gradle)

| Module | Job | May depend on |
|---|---|---|
| `:core-bridge` | generated UniFFI bindings; core events as Kotlin `Flow`s | — |
| `:domain` | plain-Kotlin models and use cases | core-bridge |
| `:platform-api` | interfaces: `DeviceSigner`, `BleTransport`, `QrScanner`, `PushService`, `DbKeyProvider` | — |
| `:platform-android` | Android implementations | platform-api |
| `:designsystem` | theme, shared components | — |
| `:feature-onboarding`, `:feature-meet`, `:feature-chat`, `:feature-groups`, `:feature-contacts`, `:feature-guardian`, `:feature-recovery`, `:feature-settings` | one feature each: screens + view models | domain, designsystem, platform-api |
| `:app` | Koin dependency injection, navigation, entry point | everything |

- Feature modules **can't depend on each other** or on `:platform-android`.
- No `android.*` imports outside `:platform-android` and `:app`, so everything
  else can move to Kotlin Multiplatform for iPhone.

### 17.6 Enforcing the boundaries
- **Rust:** `scripts/check-deps` reads `cargo metadata` and fails CI if any crate
  depends on something not allowed by table 17.3. Consensus-critical crates also
  `#![forbid(unsafe_code)]`.
- **Kotlin:** Gradle module boundaries, plus **Konsist** architecture tests
  (e.g. "no `android.*` outside `:platform-android`/`:app`", "feature modules
  don't import each other").
- **Contract tests (19.3):** one shared test suite per port, run against every
  adapter. A new adapter is accepted once it passes.

---

## 18. Documentation (must stay current)

Documentation is part of the code: a change isn't finished until the docs match it.

### 18.1 What exists
```
CLAUDE.md                      rules for AI agents working in the repo (18.6)
docs/
  PLAN.md, ROADMAP.md          this plan and the roadmap
  architecture/
    overview.md                layers, module map, principles (from section 17)
    dependencies.md            GENERATED module dependency graph (Rust + Gradle)
    ports.md                   every port: contract, adapters, contract tests
    flows/                     one file per cross-module flow (18.3)
  protocol/
    wire-format.md             encoding, versions, compatibility rules
    records.md                 every signed record: fields, who signs, checks
  adr/NNNN-title.md            architecture decision records (18.4)
  threat-model.md
  gate1-review.md              Gate 1: every decided rule, its code and tests; decisions due
  testing.md                   how to run every test level (section 19)
  templates/                   module README + ADR templates
<every crate and Gradle module>/README.md   (18.2)
```

### 18.2 Every module has a README
Using `docs/templates/module-readme.md`, with these required headings:
**Purpose · Responsibilities (and non-responsibilities) · Public API ·
Commands/events (if any) · Ports used/implemented · Depends on / used by ·
Invariants & security guarantees · Consensus-critical? · Errors · Testing
(where tests live, how to run) · Related flows & ADRs.**

Plus in-code docs: Rust `#![deny(missing_docs)]` on public items (rustdoc);
KDoc on public Kotlin APIs (Dokka).

### 18.3 Interaction docs (flows)
How modules work together is documented as **flows**, one file each, with a
**Mermaid sequence diagram** (renders on GitHub) and a step list naming the
modules, commands, events and records involved:

`meeting.md` · `send-message.md` · `receive-and-wake.md` · `sync-catch-up.md` ·
`create-group.md` · `add-member.md` · `removal-vote.md` · `unfriend.md` ·
`guardian-link.md` · `guardian-approve-revoke.md` · `recovery-qr.md` ·
`recovery-social.md` · `key-revocation.md` · `session-rotation.md`

**Rule:** any change to how modules call each other, to commands/events, or to
records **must update the affected flow files in the same change.**

### 18.4 Architecture decision records (ADRs)
Every significant decision gets a short file (`docs/templates/adr.md`): context,
decision, alternatives, consequences. The 17 decisions in section 15 become the
first ADRs. Decisions are changed by a new ADR that supersedes the old one, not
by editing history.

### 18.5 Automatic checks (CI fails if any fail)
| Check | Tool |
|---|---|
| Every module has a README with all required headings | `scripts/check-docs` |
| `dependencies.md` matches the real dependency graph | `scripts/gen-deps --check` |
| Public items documented | rustdoc `deny(missing_docs)`, Dokka warnings as errors |
| Mermaid diagrams render | `mermaid-cli` |
| No broken links in docs | `lychee` |
| Every flow file mentions only modules/commands/events that exist | `scripts/check-flows` (greps names against the code) |
| Change touches a module's public API, records or events but not its docs | PR checklist + `scripts/check-docs --changed` warning |

### 18.6 `CLAUDE.md`
A `CLAUDE.md` at the repository root tells AI coding agents to read the relevant
docs **before every change**, keep them updated, and add tests at every required
level. It's part of the repo and reviewed like code.

---

## 19. Testing policy (mandatory)

**No change is complete without tests.** Every change adds or updates tests at
each level it affects. A bug fix starts with a failing test that reproduces it.

### 19.1 Unit tests: one module in isolation
| Where | What | Tools |
|---|---|---|
| Every Rust crate | Functions, records, each policy, state machines (handshake, sync planner, sessions) | `cargo nextest`, `proptest` |
| Every Kotlin module | View models (with a fake core), use cases, mappers | JUnit, Turbine (Flows), Compose UI tests |
| Speed | Whole unit suite **under ~1 minute**, runs on every change | |

### 19.2 Integration tests: several modules together
| What | How |
|---|---|
| Core end to end in one process | `firl-node` with in-memory adapters: meet, groups, chat, revocation, recovery |
| **Simulator** scenarios | `firl-sim`: many phones, seeded randomness, loss, partitions, reboots, races |
| **Property tests** | "no group ever breaks the all-pairs rule", "all phones converge", "revoked keys never get new keys" |
| **Port contract tests** | Same suite against every adapter (memory + SQLCipher stores; in-memory + iroh + BLE transports) |
| FFI | Kotlin tests calling the real Rust library through `:core-bridge` |
| Android adapters | Instrumented tests on the emulator (Keystore, database key, permissions) |
| **Devnet** | `docker compose` relay + wake-up server + ntfy + Toxiproxy + CLI phones; scenario scripts |

### 19.3 End-to-end tests: the real app, like a user
| What | How |
|---|---|
| App flows on **two emulators** (dev build, paste-QR meeting, software keys) against the devnet | **Maestro**: onboarding, meet, group, chat, unfriend, vote, guardian approve/revoke, recovery |
| Hardware paths (StrongBox, real Bluetooth, camera, push wake-up) | **Real-device checklist** on 2+ phones, every release candidate |
| Later: Android ↔ iPhone | Same Maestro flows + cross-platform checklist |

### 19.4 Other required tests
- **Fuzzing:** every decoder has a fuzz target; short runs in CI, long runs nightly on the Linux box.
- **Security regression tests:** every attack from the threat model (forged
  records, hacked-client adds, tampered relays, replayed QR codes…) has a test
  proving it's rejected.
- **Coverage targets:** consensus-critical crates ≥ 90% lines; other Rust and
  Kotlin modules ≥ 80% (`cargo llvm-cov`, Kover). Coverage may not drop in a change.

### 19.5 When each level runs
| Trigger | Runs |
|---|---|
| Every change (locally + CI) | unit, integration (in-process + simulator + property), lint, doc checks, dependency checks |
| Every change touching `app/` or the FFI | + Android instrumented tests |
| Key moments: before merging a change to meeting, chat, sync or the FFI | + quick e2e (start, meet, chat); never on every change (decided 2026-12-14) |
| Nightly | + devnet scenarios, long fuzzing, full property-test runs (more cases) |
| Release candidate | everything + the real-device checklist |
