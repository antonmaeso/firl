# ADR 0060: Hardware keys and key attestation on Android

- **Status:** proposed (roadmap 3.1; built on branch `hardware-keys`. The number may need changing: other ADRs are being written in parallel)
- **Date:** 2026-12-15
- **Consensus-critical:** no. Nothing here changes a record, a signature
  format or a group rule: the identity key still signs the same bytes with
  ECDSA P-256 (ADR 0019), and the attestation travels only inside the
  meeting card (ADR 0045), which two phones check between themselves.
  Protocol version stays 1.

## Context
PLAN.md 3.1–3.4 and ADR 0002/0003 decided: the identity key is P-256 in
StrongBox or the TEE, never exported, usable only for a short while after
the owner unlocks; phones without a hardware keystore refuse to run (release
builds); key attestation is **required in release builds** and checked at
every meeting. Until now the core only had the hook (`Attestation::required`
refusing every card, K90), the app used software keys in a plain file, and
the database and pickle keys sat in that file too (K26).

Questions this ADR answers:
1. What exactly does a phone check in the other's attestation, offline?
2. What is the attestation "challenge", given that Android fixes it when the
   key is made?
3. How does Kotlin's key reach the core, and where do the database keys come
   from?
4. What does a dev build do, and what happens to existing dev installs?

## Decision
1. **A new crate, `firl-attest`** (not consensus-critical, sans-IO) checks an
   Android Key Attestation chain. `firl-meet` doesn't depend on it: its
   `Attestation` hook now holds any check (`Attestation::with`), and
   `firl-node` hands in `firl_attest::verify` under the phone's policy.
   The check sits behind a `Verifier` trait and a configurable `Anchors`
   list, so other roots or another kind of proof (Apple App Attest, Phase 9)
   fit without touching the meeting.
2. **What is checked** (`firl_attest::verify`, all offline):
   - the chain (leaf first, at most 8 certificates, 16 KiB): each one signed
     by the next (ECDSA P-256/P-384, RSA PKCS#1 v1.5; SHA-256/384/512), names
     chained, the last one's key one of the **trusted roots** — by default
     Google's two hardware attestation roots, pinned by public key (the RSA
     root whose 2016, 2019 and 2022 certificates share one key, and "Key
     Attestation CA1", P-384, 2025), taken from
     `https://android.googleapis.com/attestation/root`;
   - no certificate serial on the policy's **revocation list**;
   - **only the leaf carries the attestation extension**: someone with a
     genuine hardware key can't sign a made-up certificate below it;
   - the leaf's key **is** the card's identity key (the card's records are
     signed by that key, and the endpoint cert names the endpoint the
     connection authenticated, so a copied proof is useless);
   - attestation version ≥ 3 (Keymaster 4: phones made for Android 9 or
     later; a phone updated to 9 from 8 may keep Keymaster 3, attestation
     version 2, and is refused, as the BV9800Pro was on 2026-12-15); attestation and KeyMint security
     level TEE or StrongBox (**never software**); challenge
     `firl/identity/1`; in the hardware-enforced list: origin GENERATED
     (not imported), EC P-256, purpose SIGN, user authentication required
     (no `noAuthRequired`); root of trust: bootloader locked and boot state
     Verified (or SelfSigned with a boot key the policy lists, e.g.
     GrapheneOS's; none listed yet);
   - the **app** that made the key (attestation application id: package
     names and signing-certificate digests) equals this phone's own, read
     from its own attestation. No digest is written into the code, and a
     re-signed (modified) app can't meet the genuine one. This field is
     written by Android's keystore, outside the TEE: it is as trustworthy as
     the verified OS above it.
   - every certificate above the leaf was valid when the key was made
     (amended 2026-12-20, review finding 1: an expired intermediate passed
     before). "When the key was made" is the creation time the Keystore
     writes in the attestation's software list (tag 701, milliseconds),
     or now if it is absent or later than now. Intermediates are judged by
     the dates the phone sends, as of that time. So a key made while its
     chain was valid stays accepted after the chain expires; remote
     provisioning issues short-lived intermediates, and this is why.
     The root is judged by our own copy of its dates when we hold one: a
     phone may send an old copy that has expired (the Blackview BV9800Pro
     carries one that ended 2026-05-24), and the root is trusted by its key
     anyway. Roots we hold no copy of are judged by the phone's copy. A
     certificate whose dates can't be read is refused.
     **Trust limit:** the creation time is in the software-enforced list,
     written by Android's keystore outside the TEE. That is the same trust
     the application id already relies on (above), but a phone with a
     compromised OS can write any creation time. The worst it gains is a
     check made as of an earlier date, so an expired intermediate can pass
     for a key that claims an earlier creation time. Revocation (K130) is
     what stops a leaked batch key; the date check does not.
     Not verified against a real phone chain yet: no test chain with this
     tag from a phone is in the repo (K131). The leaf's own dates are not
     used: Keystore sets them to 1970 unless the app asks otherwise, and
     firl's key generation doesn't ask.
   - Not checked: the leaf's dates (above) and the verified-boot hash (OS
     builds vary).
3. **The challenge is fixed**: Android sets it only when a key is made and
   can't attest an existing key again, so it can't be a value from the
   meeting. Freshness comes from elsewhere: the proof only says "this key
   lives in hardware"; the meeting itself proves the phone holds that key
   now (its card is signed by it, and its MetCert signature follows). A
   fresh attested key per meeting would prove a TEE exists, not that the
   identity key lives in it.
4. **Own check at open.** `firl_node::host::open_phone` checks the phone's
   own chain under Google's roots. A build without `dev` refuses to open if
   it fails ("this phone's key isn't protected well enough: …"), so a
   release phone with a software key, an unlocked bootloader or no
   attestation never runs; otherwise its app id becomes the policy for
   everyone met. Dev builds open with any key, meet without attestation
   (`Attestation::off`, as before), and report how the key would fare
   (`FirlNode.keyProtection()`, shown on the You screen).
5. **FFI** (`firl-ffi`): a UniFFI foreign trait `HardwareKey` (`publicKey()`
   SEC1, `attestationChain()` DER list, `sign(message)` DER
   `SHA256withECDSA`, errors `KeyException.NeedsAuth/Cancelled/
   KeyInvalidated/Unavailable`), and a constructor in every build:
   `FirlNode.open(folder, key, storageKey, relay, relayOnly)`. The core turns
   each DER signature into raw low-S (ADR 0019) and **verifies it before
   use** (`firl_node::host::HardwareSigner`); a wrong answer becomes
   `SignError::Unavailable`. `openDev` stays, dev only.
6. **Storage key** (K26): the app keeps 32 random bytes in its no-backup
   files, wrapped with AES-256-GCM (label `firl/storage/1` as associated
   data) by a Keystore AES key (StrongBox if present, else TEE; software
   refused in release). The core makes the SQLCipher, pickle and iroh
   endpoint keys from it with BLAKE3 (`firl/storage/{db,pickle,endpoint}/1`).
   The AES key needs no unlock, so the phone catches up in the background;
   it can't leave the phone, so a copied file opens nothing.
7. **Unlock window**: the identity key works for **300 s** after the owner
   unlocks (screen lock or the app's BiometricPrompt; strong biometrics or
   the device credential). A signature asked outside the window fails at
   once with `NeedsAuth` (never blocks): a meeting's Confirm says "unlock
   the phone, then confirm again"; a queued message stays queued and goes
   on the next try. The app shows the phone's prompt when the key asked
   (`KeyUnlock`); a dismissed prompt isn't shown again for a minute.
8. **Dev builds and old installs**: a new dev install uses the Keystore
   like a release build, but accepts a software-backed key (emulators) and
   asks for an unlock only if the phone has a screen lock. A dev install
   from before this change (it has the `secrets` file) keeps its software
   keys; to move it to hardware keys, clear the app's data (dev builds only;
   the contacts and chats on that phone are lost).

## Privacy (and the project's goal)
The roots are **Google's**: by default only phones Google certifies (and
GrapheneOS on Pixels, whose chains also end at Google's root) can meet in a
release build. That puts a big company's list in the path of who may use
the app, against the project's goal. It is accepted for now because it is
the only widely available proof that a key can't be copied, and because:
- the check is **offline**: Google never learns of a meeting;
- the roots are a list (`Anchors::with`), and other operating systems'
  boot keys can be allowed (`Policy::os_keys`): GrapheneOS's first, others
  as they're asked for; an ADR records each addition;
- revocation (K130) must be fetched without telling Google who meets whom
  (e.g. shipped with app updates or fetched through the relay).
What the other person learns from a proof: the phone's OS patch level, its
verified-boot key and hash (which OS build), the app's package and signing
digests, and on older phones a batch certificate shared by many phones of
one model. No unique device id (it isn't asked for). Only the person met in
person sees it, inside the encrypted meeting channel.

## Alternatives considered
- **Check in `firl-meet`:** pulls certificate and RSA code into the
  handshake crate; a separate crate keeps the hook small and swappable.
- **x509-cert (RustCrypto) to read certificates:** it re-encodes the signed
  part before checking signatures, which breaks on the not-quite-DER
  certificates some keystores write; a 150-line DER reader checks the bytes
  as received, is fuzzed (`attestation` target), and needs no derive
  macros.
- **`ring` / `rustls-webpki` for the chain:** already in the tree through
  iroh, but webpki applies TLS rules (validity dates, key usage) that
  Android chains don't follow, and `ring` isn't pure Rust. The pure-Rust
  RustCrypto crates (`p256` already used, `p384`, `rsa` 0.10, which fixes
  RUSTSEC-2023-0071) do only signature checks here.
- **A per-meeting challenge (a fresh attested key each time):** proves the
  phone has a TEE, not that the identity key is in it.
- **Hard-coding the release signing-certificate digest:** needs a release
  key first and a code change to rotate it; comparing with the phone's own
  attestation needs neither.
- **Invalidate the key on new biometric enrolment (PLAN.md 3.2):** Android
  applies this only to keys asked per use, not to keys with a reuse window
  (K133).
- **Block on a biometric prompt inside `sign`:** the core signs while
  holding the phone's lock and in the background; failing fast and retrying
  after the unlock keeps both working.

## Consequences
- Good: release builds can meet (K90 fixed) and refuse software keys,
  rooted or unlocked phones and modified apps, offline; the database and
  pickle keys are hardware-wrapped on Android (K26 narrowed to iPhone); dev
  phones get hardware keys too, and testers can see the verdict on the You
  screen.
- Bad / costs:
  - Phones that Google doesn't certify, or whose maker runs another root,
    can't use a release build until their root is added.
  - New dependencies: `p384` 0.14, `rsa` 0.10 (with `sha2`'s `oid`
    feature); all Apache-2.0 OR MIT, pure Rust.
  - No real phone's chain is in the tests yet (K131): the tests build chains
    with the exact extension layout, and the real roots' signatures are
    checked; the first real chain must come from a phone (manual cases H3).
  - Clearing the screen lock invalidates the identity key; recovery
    (ADR 0008) is then the way back.
- Follow-up work: fetch and hand in the revocation list (K130); prompt before
  Confirm rather than after (K134, done: Confirm waits for the unlock); GrapheneOS boot keys; Apple App Attest
  behind `Verifier` (Phase 9).

## Affected modules, flows and docs
- Modules: new `firl-attest`; `firl-meet` (`Attestation::with`);
  `firl-node` (`Identity::attested`, `Node::set_attestation`,
  `host::open_phone`, `HardwareSigner`); `firl-ffi` (`HardwareKey`,
  `KeyError`, `FirlNode.open`, `keyProtection`); `firl-fuzz`;
  `:platform-api` (`DeviceSigner`, `DbKeyProvider`, `KeyUnlock`);
  `:platform-android` (`KeystoreSigner`, `KeystoreDbKey`, `UnlockState`,
  `UnlockPrompt`, `KeyPolicy`); `:app`; `:domain` (`KeyProtection`);
  `:testing`; `:feature-settings`.
- Flows: `docs/architecture/flows/meeting.md`,
  `docs/architecture/flows/app-restart.md`.
- Protocol docs: `docs/protocol/meeting.md` (the card's attestation bytes).
- Also: ADR 0002, 0003, 0019, 0045; PLAN.md 3.2–3.4; ROADMAP 3.1;
  `docs/known-issues.md` (K26, K90, K130–K135); `docs/manual-testing.md`
  (H cases); `docs/threat-model.md`.
- The release flavour (ADR 0070) uses `KeyPolicy.RELEASE` through
  `HardwarePhoneOpener` (K132 closed when the two were merged).
