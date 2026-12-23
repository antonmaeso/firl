//! # firl-crypto
//!
//! Consensus-critical cryptography. Every phone must accept and reject exactly
//! the same keys and signatures, so the rules here are fixed by ADR 0019:
//!
//! - Identity keys are **P-256**, stored as SEC1 **compressed** points
//!   ([`PublicKey`], 33 bytes). [`parse_public_key`] accepts compressed or
//!   uncompressed SEC1 bytes (Android and iPhone hand out uncompressed) and
//!   always returns the compressed form.
//! - Signatures are **ECDSA over SHA-256 of the message**, encoded as raw
//!   `r ‖ s` ([`Signature`], 64 bytes), with **low S** required: a signature
//!   whose `s` is above half the curve order is rejected, so no signature can
//!   be changed into a second valid encoding of itself.
//! - [`signature_from_der`] turns the DER signatures that hardware keystores
//!   produce into the canonical low-S raw form.
//!
//! - [`hash`]: BLAKE3 over a list of byte strings (used for ids such as
//!   group ids).
//!
//! The crate never creates keys or signs: that's the `DeviceSigner` port
//! (`firl-ports`), so private keys stay in the phone's secure hardware.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod recovery;
pub mod rsa_exchange;
pub mod words;
pub mod words_protocol;

pub use firl_types::{PublicKey, Signature};

use p256::ecdsa::signature::Verifier;
use p256::ecdsa::{Signature as EcdsaSignature, VerifyingKey};
use p256::elliptic_curve::scalar::IsHigh;

/// Why a signature check failed. Callers should treat every variant the same
/// way (reject the record); the detail is for tests and debug logs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerifyError {
    /// The public key bytes are not a valid P-256 point.
    InvalidKey,
    /// The signature bytes are malformed (`r` or `s` is zero or out of range).
    MalformedSignature,
    /// `s` is in the high half of the curve order. Only low-S is accepted.
    HighS,
    /// Well-formed, but not this key's signature over this message.
    BadSignature,
}

impl std::fmt::Display for VerifyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            VerifyError::InvalidKey => "invalid public key",
            VerifyError::MalformedSignature => "malformed signature",
            VerifyError::HighS => "signature is not in low-S form",
            VerifyError::BadSignature => "signature does not verify",
        })
    }
}

impl std::error::Error for VerifyError {}

/// Why bytes couldn't be turned into a key or signature.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParseError {
    /// Not a valid SEC1 encoding of a P-256 point (wrong length, wrong prefix,
    /// or not on the curve).
    InvalidKey,
    /// Not a valid DER-encoded ECDSA P-256 signature.
    InvalidSignature,
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            ParseError::InvalidKey => "not a valid P-256 public key",
            ParseError::InvalidSignature => "not a valid DER ECDSA P-256 signature",
        })
    }
}

impl std::error::Error for ParseError {}

/// Checks that `sig` is `key`'s low-S ECDSA P-256 signature over SHA-256 of
/// `msg`.
pub fn verify(key: &PublicKey, msg: &[u8], sig: &Signature) -> Result<(), VerifyError> {
    if !matches!(key.as_bytes()[0], 0x02 | 0x03) {
        return Err(VerifyError::InvalidKey);
    }
    let vk = VerifyingKey::from_sec1_bytes(key.as_bytes()).map_err(|_| VerifyError::InvalidKey)?;
    let sig =
        EcdsaSignature::from_slice(sig.as_bytes()).map_err(|_| VerifyError::MalformedSignature)?;
    if bool::from(sig.s().is_high()) {
        return Err(VerifyError::HighS);
    }
    vk.verify(msg, &sig).map_err(|_| VerifyError::BadSignature)
}

/// Convenience for rule code: `true` exactly when [`verify`] returns `Ok`.
pub fn is_valid(key: &PublicKey, msg: &[u8], sig: &Signature) -> bool {
    verify(key, msg, sig).is_ok()
}

/// Parses a SEC1 P-256 public key (33-byte compressed or 65-byte
/// uncompressed), checks it is a point on the curve, and returns it in
/// compressed form.
///
/// Only the standard SEC1 prefixes are accepted (`02`/`03` with 33 bytes,
/// `04` with 65). The underlying library also takes non-standard forms
/// (e.g. `05` "compact"); allowing them would give one key several encodings.
pub fn parse_public_key(sec1: &[u8]) -> Result<PublicKey, ParseError> {
    match (sec1.first(), sec1.len()) {
        (Some(0x02 | 0x03), 33) | (Some(0x04), 65) => {}
        _ => return Err(ParseError::InvalidKey),
    }
    let vk = VerifyingKey::from_sec1_bytes(sec1).map_err(|_| ParseError::InvalidKey)?;
    let point = vk.to_sec1_point(true);
    let bytes: [u8; firl_types::PUBLIC_KEY_LEN] = point
        .as_bytes()
        .try_into()
        .map_err(|_| ParseError::InvalidKey)?;
    Ok(PublicKey(bytes))
}

/// BLAKE3 hash of `parts` concatenated in order.
///
/// No separators are added: callers must make the split unambiguous (fixed
/// lengths, or at most one variable-length part, placed last) and start with
/// a domain label.
pub fn hash(parts: &[&[u8]]) -> [u8; 32] {
    let mut h = blake3::Hasher::new();
    for p in parts {
        h.update(p);
    }
    *h.finalize().as_bytes()
}

/// Converts a DER-encoded ECDSA P-256 signature (what Android Keystore's
/// `SHA256withECDSA` returns) into firl's canonical form: raw `r ‖ s` with
/// `s` normalised to low S.
pub fn signature_from_der(der: &[u8]) -> Result<Signature, ParseError> {
    let sig = EcdsaSignature::from_der(der).map_err(|_| ParseError::InvalidSignature)?;
    Ok(to_canonical(&sig))
}

/// Converts a raw `r ‖ s` signature (what the iPhone Secure Enclave returns)
/// into firl's canonical form, normalising `s` to low S.
pub fn signature_from_raw(raw: &[u8]) -> Result<Signature, ParseError> {
    let sig = EcdsaSignature::from_slice(raw).map_err(|_| ParseError::InvalidSignature)?;
    Ok(to_canonical(&sig))
}

fn to_canonical(sig: &EcdsaSignature) -> Signature {
    let bytes = sig.normalize_s().to_bytes();
    let mut out = [0u8; firl_types::SIGNATURE_LEN];
    out.copy_from_slice(&bytes);
    Signature(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use p256::ecdsa::signature::Signer;
    use p256::ecdsa::SigningKey;

    /// RFC 6979 appendix A.2.5: P-256, SHA-256, message "sample".
    const RFC_X: &str = "C9AFA9D845BA75166B5C215767B1D6934E50C3DB36E89B127B8A622B120F6721";
    const RFC_UX: &str = "60FED4BA255A9D31C961EB74C6356D68C049B8923B61FA6CE669622E60F29FB6";
    const RFC_UY: &str = "7903FE1008B8BC99A41AE9E95628BC64F2F1B20C2D7E9F5177A3C294D4462299";
    const RFC_R: &str = "EFD48B2AACB6A8FD1140DD9CD45E81D69D2C877B56AAF991C34D0EA84EAF3716";
    /// The RFC's `s`, which is in the high half of the curve order.
    const RFC_S_HIGH: &str = "F7CB1C942D657C41D436C7A1B6E29F65F3E900DBB9AFF4064DC4AB2F843ACDA8";
    /// `n - RFC_S_HIGH`: the same signature in low-S form.
    const RFC_S_LOW: &str = "0834E36AD29A83BF2BC9385E491D6099C8FDF9D1ED67AA7EA5F51F93782857A9";

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    fn rfc_key() -> PublicKey {
        let mut sec1 = vec![4u8];
        sec1.extend(hex(RFC_UX));
        sec1.extend(hex(RFC_UY));
        parse_public_key(&sec1).unwrap()
    }

    fn raw(r: &str, s: &str) -> Signature {
        let mut b = [0u8; 64];
        b[..32].copy_from_slice(&hex(r));
        b[32..].copy_from_slice(&hex(s));
        Signature(b)
    }

    fn signer(seed: u8) -> (SigningKey, PublicKey) {
        let sk = SigningKey::from_slice(&[seed; 32]).unwrap();
        let pk = parse_public_key(&sk.verifying_key().to_sec1_bytes()).unwrap();
        (sk, pk)
    }

    fn sign(sk: &SigningKey, msg: &[u8]) -> Signature {
        let sig: EcdsaSignature = sk.sign(msg);
        signature_from_raw(&sig.to_bytes()).unwrap()
    }

    #[test]
    fn rfc6979_vector_verifies_in_low_s_form() {
        let key = rfc_key();
        assert_eq!(verify(&key, b"sample", &raw(RFC_R, RFC_S_LOW)), Ok(()));
    }

    #[test]
    fn rfc6979_vector_in_high_s_form_is_rejected() {
        // Same signature, other encoding: refused, so signatures can't be mangled.
        let key = rfc_key();
        assert_eq!(
            verify(&key, b"sample", &raw(RFC_R, RFC_S_HIGH)),
            Err(VerifyError::HighS)
        );
    }

    #[test]
    fn normalising_the_rfc_vector_gives_low_s() {
        let mut both = hex(RFC_R);
        both.extend(hex(RFC_S_HIGH));
        assert_eq!(signature_from_raw(&both).unwrap(), raw(RFC_R, RFC_S_LOW));
    }

    #[test]
    fn rfc_private_key_matches_rfc_public_key() {
        let sk = SigningKey::from_slice(&hex(RFC_X)).unwrap();
        let pk = parse_public_key(&sk.verifying_key().to_sec1_bytes()).unwrap();
        assert_eq!(pk, rfc_key());
        // RFC 6979 is deterministic: this signer reproduces the RFC's signature.
        assert_eq!(sign(&sk, b"sample"), raw(RFC_R, RFC_S_LOW));
    }

    #[test]
    fn compressed_and_uncompressed_parse_to_the_same_key() {
        let key = rfc_key();
        assert_eq!(key.as_bytes().len(), 33);
        assert!(matches!(key.as_bytes()[0], 2 | 3));
        assert_eq!(parse_public_key(key.as_bytes()).unwrap(), key);
    }

    #[test]
    fn wrong_message_is_rejected() {
        let (sk, pk) = signer(1);
        let sig = sign(&sk, b"hello");
        assert_eq!(verify(&pk, b"hellp", &sig), Err(VerifyError::BadSignature));
    }

    #[test]
    fn someone_elses_signature_is_rejected() {
        let (_, alice) = signer(1);
        let (mallory_sk, _) = signer(2);
        let forged = sign(&mallory_sk, b"I, Alice, approve");
        assert!(!is_valid(&alice, b"I, Alice, approve", &forged));
    }

    #[test]
    fn zero_signature_is_malformed() {
        let (_, pk) = signer(1);
        assert_eq!(
            verify(&pk, b"x", &Signature([0; 64])),
            Err(VerifyError::MalformedSignature)
        );
    }

    #[test]
    fn signature_with_s_at_or_above_order_is_malformed() {
        let (_, pk) = signer(1);
        assert_eq!(
            verify(&pk, b"x", &Signature([0xff; 64])),
            Err(VerifyError::MalformedSignature)
        );
    }

    #[test]
    fn point_not_on_curve_is_rejected() {
        let mut bad = *rfc_key().as_bytes();
        // x = 1 has no y on P-256, so neither 02 nor 03 prefix makes a point.
        bad[1..].copy_from_slice(&[0; 32]);
        bad[32] = 1;
        assert_eq!(parse_public_key(&bad), Err(ParseError::InvalidKey));
        let sig = raw(RFC_R, RFC_S_LOW);
        assert_eq!(
            verify(&PublicKey(bad), b"sample", &sig),
            Err(VerifyError::InvalidKey)
        );
    }

    #[test]
    fn bad_key_encodings_are_rejected() {
        let good = rfc_key();
        // 05 ("compact") is a real point to the library but not standard SEC1:
        // accepting it would give one person two different keys.
        for prefix in [0x00, 0x01, 0x04, 0x05, 0x06, 0x07, 0xff] {
            let mut wrong_prefix = *good.as_bytes();
            wrong_prefix[0] = prefix;
            assert_eq!(parse_public_key(&wrong_prefix), Err(ParseError::InvalidKey));
            assert_eq!(
                verify(&PublicKey(wrong_prefix), b"sample", &raw(RFC_R, RFC_S_LOW)),
                Err(VerifyError::InvalidKey),
                "prefix {prefix:#04x}"
            );
        }
        // x >= the field prime would be a second encoding of a small x.
        let mut x_too_big = [0xffu8; 33];
        x_too_big[0] = 2;
        assert_eq!(parse_public_key(&x_too_big), Err(ParseError::InvalidKey));
        assert_eq!(parse_public_key(&[0u8]), Err(ParseError::InvalidKey)); // the identity point
        assert_eq!(parse_public_key(&[]), Err(ParseError::InvalidKey));
        assert_eq!(
            parse_public_key(&good.as_bytes()[..32]),
            Err(ParseError::InvalidKey)
        );
    }

    #[test]
    fn der_signature_converts_and_verifies() {
        let (sk, pk) = signer(3);
        let sig: EcdsaSignature = sk.sign(b"meet");
        let der = sig.to_der();
        let canonical = signature_from_der(der.as_bytes()).unwrap();
        assert_eq!(verify(&pk, b"meet", &canonical), Ok(()));
    }

    #[test]
    fn high_s_der_is_normalised() {
        let mut both = hex(RFC_R);
        both.extend(hex(RFC_S_HIGH));
        let der = EcdsaSignature::from_slice(&both).unwrap().to_der();
        let canonical = signature_from_der(der.as_bytes()).unwrap();
        assert_eq!(canonical, raw(RFC_R, RFC_S_LOW));
        assert_eq!(verify(&rfc_key(), b"sample", &canonical), Ok(()));
    }

    #[test]
    fn garbage_signatures_dont_parse() {
        assert_eq!(
            signature_from_der(&[0x30, 0x02, 0x01]),
            Err(ParseError::InvalidSignature)
        );
        assert_eq!(
            signature_from_raw(&[1; 63]),
            Err(ParseError::InvalidSignature)
        );
        assert_eq!(
            signature_from_raw(&[0; 64]),
            Err(ParseError::InvalidSignature)
        );
    }

    #[test]
    fn hash_is_blake3_of_the_concatenation() {
        // BLAKE3 of the empty input (from the BLAKE3 test vectors).
        let empty = hex("AF1349B9F5F9A1A6A0404DEA36DCC9499BCB25C9ADC112B7CC9A93CAE41F3262");
        assert_eq!(hash(&[]).to_vec(), empty);
        assert_eq!(hash(&[b"ab", b"c"]), hash(&[b"abc"]));
        assert_ne!(hash(&[b"abc"]), hash(&[b"abd"]));
    }

    #[test]
    fn errors_display() {
        for e in [
            VerifyError::InvalidKey,
            VerifyError::MalformedSignature,
            VerifyError::HighS,
            VerifyError::BadSignature,
        ] {
            assert!(!e.to_string().is_empty());
        }
        for e in [ParseError::InvalidKey, ParseError::InvalidSignature] {
            assert!(!e.to_string().is_empty());
        }
    }
}
