# firl-attest

> Checks that a phone's identity key lives in secure hardware, made by the same app: Android Key Attestation chains, offline (ADR 0060).

**Consensus-critical:** no (only the two phones that meet run it, inside the meeting card; nothing it decides is stored or ordered)

## Purpose
Release builds require every phone met to prove that its identity key can't
be copied (PLAN.md 3.4, ADR 0003). On Android that proof is the Keystore's
attestation certificate chain. This crate reads and checks it without any
network, and also checks the phone's own key when it opens.

## Responsibilities
- `encode_android`: the proof's bytes (format 1: kind, count, 2-byte length
  + DER per certificate, leaf first; at most 8 certificates, 16 KiB).
- `verify(policy, key, proof)`: the chain (signatures, chained names,
  trusted root by public key), every certificate above the leaf valid when
  the key was made (the creation time in the attestation, or the time given
  if absent or later; the root by our own copy of its dates when we hold
  one; the leaf's dates are not used, ADR 0060), revocation list,
  extension only in the leaf,
  leaf key = identity key, attestation version ≥ 3, TEE or StrongBox for
  both levels, challenge `firl/identity/1`, generated (not imported) EC
  P-256 signing key that needs user authentication, locked bootloader and a
  verified (or policy-listed self-signed) OS, and the same app (package +
  signing digests) as the policy names. See the crate docs for the order.
- `verify_rsa_decrypt(policy, n, e, challenge, proof, now)`: the same chain
  and platform checks for a friend's RSA key (ADR 0069): the leaf key is
  `(n, e)`; e = 65537 and 2048 bits; decrypt only, no padding; no validity
  window; user authentication for each use, or, on Android 9 and 10 only, at
  most 5 s after one unlock; challenge as given (the words exchange's
  `key_challenge`).
- `Anchors`: Google's two hardware attestation roots built in (pinned by
  public key, files in `src/roots/`, from
  `https://android.googleapis.com/attestation/root`), more can be added.
- `Verifier` / `AndroidKeyAttestation`: the check behind an interface, so
  other proofs (Apple App Attest) or roots fit later.

**Not responsible for:**
- Making keys or fetching chains (`:platform-android`, `KeystoreSigner`);
  fetching the revocation list (K130); deciding when to check (`firl-node`:
  its own key at open, the other's card at a meeting through
  `firl_meet::Attestation`).

## Public API
- `verify(&Policy, &PublicKey, &[u8], now: u64) -> Result<Verified, Refusal>`
  (`now` in Unix seconds, from the caller's clock).
- `Policy { anchors, app, os_keys, revoked }`, `Policy::google()`,
  `Policy::for_app(AppId)`.
- `Anchors::google()`, `Anchors::none()`, `Anchors::with(name, spki)`.
- `Verified { level, root, stock_os, app }`, `Level` (`Software`,
  `TrustedEnvironment`, `StrongBox`), `AppId { packages, signatures }`.
- `Refusal` (`reason()`, `Display`): `Missing`, `Malformed`, `BrokenChain`,
  `UnknownRoot`, `Revoked`, `Expired`, `OtherKey`, `NoAttestation`, `TooOld`,
  `Software`, `WrongChallenge`, `WrongKind`, `NoUserAuth`, `UntrustedOs`,
  `OtherApp`, `WrongUse` (RSA key not decrypt-only, unpadded, 2048 bits,
  e = 65537), `TimeWindow` (validity window, or unlocked too long).
- `verify_rsa_decrypt(&Policy, n: &[u8], e: u64, challenge: &[u8], &[u8], now: u64)`,
  `RSA_BITS`, `RSA_EXPONENT`, `MAX_UNLOCK_WINDOW_SECS`.
- `encode_android`, `CHALLENGE`, `MAX_PROOF`, `MAX_CHAIN`,
  `ANDROID_KEY_ATTESTATION`; `Verifier`, `AndroidKeyAttestation`.

## Commands / events
None.

## Ports
- **Uses:** none (sans-IO: no network, clock or randomness).
- **Implements:** none.

## Depends on / used by
- **Depends on:** `firl-types` (`PublicKey`), `firl-crypto` (SEC1 key
  parsing); external, all pure Rust, Apache-2.0 OR MIT, verification only:
  `p256` 0.14 (ECDSA, already in the tree), `p384` 0.14 (Google's 2025
  root), `rsa` 0.10 (PKCS#1 v1.5 for Google's RSA root and older chains;
  0.10 is the release that fixes RUSTSEC-2023-0071, which in any case
  concerns private-key operations, never done here; it brings `pkcs1` 0.8
  and `crypto-primes` 0.7, both Apache-2.0 OR MIT), `sha2` 0.11 (with
  `oid`). Certificates are read by this crate's own DER reader (`der.rs`):
  signatures are checked over the bytes as received.
- **Used by:** `firl-node` (feature `host`: `open_phone`), `core/fuzz`.

## Invariants & security guarantees
- 🔒 A chain from an unknown root is refused (`a_chain_from_an_unknown_root_is_refused`); a tampered certificate or names that don't chain are refused (`a_broken_chain_is_refused`).
- 🔒 A CA certificate that is expired or not yet valid is refused, and the dates are inclusive (`an_expired_or_not_yet_valid_ca_is_refused`, `a_ca_is_valid_exactly_between_its_dates`); a CA with unreadable dates is refused (`a_ca_with_unreadable_dates_is_refused`). The leaf's dates are not used (`an_expired_leaf_is_not_checked_for_dates`). A root is judged by our copy of its dates, so an old copy a phone sends does not refuse it (`a_root_is_judged_by_our_own_copy_of_its_dates`). A key made while its chain was valid stays accepted after expiry (`a_key_made_while_its_chain_was_valid_stays_accepted`).
- 🔒 A made-up certificate signed by a genuine hardware key is refused (`a_fake_leaf_signed_by_a_genuine_hardware_key_is_refused`).
- 🔒 Someone else's proof with your key is refused (`a_proof_for_another_key_is_refused`); revoked certificates are refused (`a_revoked_certificate_is_refused`).
- 🔒 Software keys, old attestation, another challenge, imported keys, non-P-256 or non-signing keys, keys without user authentication, unlocked bootloaders, unverified or unlisted OSes and other apps are refused (`what_the_hardware_says_must_be_right`); a listed OS key is accepted (`another_os_is_accepted_only_if_the_policy_lists_its_boot_key`).
- The built-in Google roots parse and their own signatures (RSA-4096 and P-384) check out, and a changed signature doesn't (`googles_roots_are_built_in_and_their_signatures_check_out`).
- Any bytes are read without panicking (`proofs_that_cannot_be_read_are_refused`, `every_single_byte_change_is_read_without_panicking`, fuzz target `attestation`).

## Errors
`Refusal`: the first check that failed. The meeting only sees "refused"
(`MeetError::Attestation`); the phone's own `Refusal` is shown on the You
screen and, in release builds, refuses to open the phone.

## Testing
- Unit tests in `src/tests.rs` (chains built and signed in the test with the
  extension's exact layout, under a test root; the real Google roots) and
  `src/der.rs`.
- Integration: `firl-node` (`host` tests: a release build refuses a key
  without attestation), `firl-ffi` (`keyProtection`).
- Fuzzing: `core/fuzz` target `attestation`.
- Real chains from phones: manual cases H1–H4 (`docs/manual-testing.md`),
  K131.
- Run: `cd core && cargo test -p firl-attest`.

## Related flows & ADRs
- Flows: `docs/architecture/flows/meeting.md`, `docs/architecture/flows/app-restart.md`.
- ADRs: 0060 (this crate), 0003 (attestation required), 0045 (the meeting card), 0002.
