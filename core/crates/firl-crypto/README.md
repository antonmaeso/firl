# firl-crypto

> Consensus-critical cryptography: P-256 ECDSA verification and canonical key/signature parsing.

**Consensus-critical:** yes
(Yes = every phone must run identical logic. Changes need a protocol version, an ADR and user approval.)

## Purpose
Every phone must accept and reject exactly the same signatures. This crate is
the single place where that rule lives (ADR 0019).

## Responsibilities

- `rsa_exchange`: the RSA-2048 blinded exchange for words recovery (ADR 0069, exchange kind RSA): full-domain hash of the words, salt and the friend's key; blind with a fresh r; check the friend's answer against e; unblind; mask each share. Refuses any key that is not an odd 2048-bit modulus with e = 65537. `key_challenge(friend, owner, salt)` is the attestation challenge a friend's key is made with (a hash of the label, both identity keys and the salt).
- Verify ECDSA P-256 signatures over SHA-256, **low S only**.
- Parse SEC1 public keys (standard prefixes only) into compressed form.
- Convert hardware signatures (DER from Android, raw from iPhone) into the canonical low-S `r ‖ s`.
- `hash`: BLAKE3 over concatenated parts (group ids).

**Not responsible for:**
- Holding private keys or signing (`DeviceSigner` in `firl-ports`).
- Noise and encryption sessions (later Phase 1–2 tasks).

## Public API
- `verify(key, msg, sig) -> Result<(), VerifyError>`; `is_valid(...) -> bool`.
- `parse_public_key(sec1) -> Result<PublicKey, ParseError>`.
- `signature_from_der(der)`, `signature_from_raw(raw) -> Result<Signature, ParseError>`.
- `hash(parts) -> [u8; 32]` (BLAKE3).
- `recovery::RecoverySecret` (1.5, ADR 0023): `from_entropy`, `from_words` / `words` (24 BIP39 English words), `from_qr_payload` / `qr_payload`, `public_key`, `sign`; `RecoveryError`. The secret is never shown by `Debug` and is wiped on drop; randomness comes from the caller.
- `words` (ADR 0069): the words-and-friends arithmetic, sans-IO. `words_from_entropy` / `canonical_words` (3 to 10 BIP39 words), `point_for_words` (RFC 9380 hash-to-curve, P-256), `blind` / `unblind` (the blinded exchange: lift `x(k·rP)`, multiply by `r⁻¹`), `split` / `combine` (Shamir over the P-256 scalar field), `mask_for` / `xor32` / `share_bytes` / `share_from_bytes`, `slow_hash` (Argon2id, for the owner's chip HMAC only), `secret_key`. Randomness is always supplied by the caller.
- `words_protocol` (ADR 0069): the protocol steps over `words`: `SecretSet` (the secret `s` and its polynomial, from caller randomness), `recovery_public_key` (R = s·G), `check_point` (standard SEC1 forms, on the curve, not the identity), `friend_answer` (the reference for a friend's chip), `owner_blind`, `owner_finish_enrol`, `owner_unmask`, `rebuild_secret` (tries each set of K shares until s·G = R). Also `words::seal_secret` / `open_secret` (ChaCha20-Poly1305) for the secret at rest.
- Re-exports `PublicKey`, `Signature` from `firl-types`.

## Commands / events
None.

## Ports
- **Uses:** none (pure functions).
- **Implements:** none.

## Depends on / used by
- **Features:** `software-chip` (test stand-in for a friend's chip); `dev` (threshold of one for the words secret, ADR 0069; turned on only by `firl-node`'s `dev`).
- **Depends on:** `firl-types`. External: `p256` 0.14 (features `ecdsa`, `std`, `group-digest` for RFC 9380; RustCrypto, pure Rust), `chacha20poly1305` 0.11 (secret at rest, no default features), `argon2` 0.5 (Argon2id, no default features; RustCrypto, pure Rust; already in the lock through another crate), `blake3` 1, `sha2` 0.11 (BIP39 checksum; already used by `p256`), `zeroize` 1 (wipes the recovery secret; already used by `p256`). `crypto-bigint` 0.7 (features `alloc`; RustCrypto, pure Rust; already in the lock through `rsa`) for the RSA-2048 words exchange (`rsa_exchange`, ADR 0069): public operations only (blind, check, unblind), with no RSA private-key code in the library. Tests use a fixed 2048-bit test key, never used outside tests. The BIP39 English wordlist is embedded (`src/bip39_english.txt`, checked against its official SHA-256). Dev: `proptest`, `bip39` 2 (cross-checks our word encoding).
- **Used by:** `firl-protocol`, `firl-prototype`, `firl-attest` (SEC1 key parsing); `firl-node` (`HardwareSigner`: DER signatures from the app); `firl-ports` (dev-dependency, contract tests).

## Invariants & security guarantees
- The same 24 words give the same recovery key on every phone and platform; the derivation is pinned by `derived_key_never_changes` (ADR 0023).
- A typo or swapped word is caught by the checksum (`typos_and_wrong_counts_are_caught`); a damaged QR is refused (`qr_round_trips_and_damage_is_caught`).
- The recovery secret never appears in `Debug` output (`debug_never_shows_the_secret`).
- High-S twins of valid signatures are rejected (`rfc6979_vector_in_high_s_form_is_rejected`, property `the_high_s_twin_of_a_valid_signature_is_rejected`).
- Non-standard key prefixes (e.g. `05` "compact") and off-curve points are rejected (`bad_key_encodings_are_rejected`, `point_not_on_curve_is_rejected`).
- Any bit flip in message or signature fails; another key never verifies (properties `any_bit_flip_in_the_message_fails`, `any_bit_flip_in_the_signature_fails`, `another_key_never_verifies`).
- Exact behaviour pinned by the RFC 6979 A.2.5 known-answer test (`rfc6979_vector_verifies_in_low_s_form`, `rfc_private_key_matches_rfc_public_key`).
- No `unsafe` (`#![forbid(unsafe_code)]`).

## Errors
- `VerifyError` (`InvalidKey`, `MalformedSignature`, `HighS`, `BadSignature`): reject the record; the variant is only for tests and debug logs.
- `ParseError` (`InvalidKey`, `InvalidSignature`): refuse the input (e.g. a bad QR code or a broken keystore result).

## Testing
- Unit tests and known-answer vectors in `src/lib.rs`.
- Property tests in `tests/properties.rs` (256 random cases each).
- Recovery key in `tests/recovery.rs`: official BIP39 vectors, wordlist hash, pinned derived key (computed independently), typos/checksum, QR damage, agreement with the `bip39` crate (64 cases).
- Fuzzing (roadmap 1.11): `core/fuzz` targets `crypto` (key and signature parsing, `verify`) and `recovery` (the 24 words and the recovery QR payload); `docs/testing.md`, "Fuzzing".
- Run: `cd core && cargo nextest run -p firl-crypto`.

## Related flows & ADRs
- Flows: `docs/architecture/flows/meeting.md` (MetCert signatures), `send-message.md`.
- ADRs: 0002, 0019.
