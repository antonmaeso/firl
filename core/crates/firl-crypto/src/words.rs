//! The arithmetic of words-and-friends recovery (ADR 0069), sans-IO.
//!
//! Nothing here sends anything or keeps anything. The caller supplies all
//! randomness (`*_from_random` takes bytes it drew) and keeps the results.
//!
//! - [`words_from_entropy`] / [`canonical_words`]: the secret words (3 to 10
//!   from the 2,048-word BIP39 English list), and their canonical bytes.
//! - [`point_for_words`]: `P = hash_to_curve(words, salt)`, RFC 9380
//!   `P256_XMD:SHA-256_SSWU_RO_`.
//! - [`blind`] / [`unblind`]: the owner's blinded exchange with a friend's key
//!   `k`. The owner sends `r * P`, gets `x(k * r * P)` back, lifts it to a
//!   point and multiplies by `r^-1`, so it learns `x(k * P)` and the friend
//!   learns nothing about `P` (its key is never shown the words).
//! - [`split`] / [`combine`]: Shamir over the P-256 scalar field.
//! - [`mask_for`]: `mask_i = KDF(words, x(k_i * P), i)`; a share is stored as
//!   `share_i XOR mask_i`, which is uniform to a friend.
//! - [`slow_hash`]: Argon2id of the words and salt. It keys the owner's own
//!   chip HMAC, which protects the secret on the owner's phone (ADR 0069,
//!   the coordinator's call of 2026-12-22). Its output never goes to a friend.
//!
//! Consensus: nothing here is checked by other phones, but every phone must
//! compute the same values for the same inputs, so the constants below are
//! part of the design (ADR 0069). Changing one means a new ADR.

use crate::recovery::{wordlist_index, wordlist_word};
use p256::elliptic_curve::group::GroupEncoding;
use p256::elliptic_curve::point::AffineCoordinates;
use p256::elliptic_curve::sec1::FromSec1Point;
use p256::elliptic_curve::sec1::Sec1Point;
use p256::elliptic_curve::{Field, PrimeField};
use p256::hash2curve::GroupDigest;
use p256::{AffinePoint, FieldBytes, NistP256, ProjectivePoint, Scalar};
use zeroize::Zeroizing;

/// The fewest secret words a setup can use (ADR 0069: 3 to 10).
pub const MIN_WORDS: usize = 3;
/// The most secret words a setup can use.
pub const MAX_WORDS: usize = 10;
/// Words in the default setup (ADR 0069, decided 2026-12-22).
pub const DEFAULT_WORDS: usize = 6;

/// Domain tag for `P = hash_to_curve(words, salt)`.
const HASH_TO_CURVE_DST: &[u8] = b"firl/words-to-curve/v1";
/// Domain tag for the per-friend mask.
const MASK_CONTEXT: &str = "firl/words-mask/v1";
/// Domain tag for the slow hash's salt-independent output key.
const SECRET_KEY_CONTEXT: &str = "firl/words-secret-key/v1";

/// Argon2id: memory in KiB, passes, lanes. OWASP's minimum for Argon2id
/// (19 MiB, 2 passes, 1 lane); the phone check measures the time.
const ARGON_M_KIB: u32 = 19 * 1024;
const ARGON_T: u32 = 2;
const ARGON_P: u32 = 1;

/// Why words or points were refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WordsError {
    /// Not `MIN_WORDS..=MAX_WORDS` words; the count given.
    Count(usize),
    /// Word number `.0` (from 1) is not in the list.
    UnknownWord(usize),
    /// Not enough entropy bytes for the words asked for.
    NotEnoughEntropy,
    /// A point isn't on the curve, or isn't a valid encoding.
    BadPoint,
    /// A scalar isn't in range (zero, or not below the group order).
    BadScalar,
    /// Shamir shares can't be combined: a repeated or zero index, or none.
    BadShares,
    /// The slow hash could not run with these parameters.
    SlowHash,
}

impl std::fmt::Display for WordsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WordsError::Count(n) => write!(f, "{n} words; a setup uses {MIN_WORDS} to {MAX_WORDS}"),
            WordsError::UnknownWord(i) => write!(f, "word {i} is not in the list"),
            WordsError::NotEnoughEntropy => write!(f, "not enough random bytes for the words"),
            WordsError::BadPoint => write!(f, "not a point on the curve"),
            WordsError::BadScalar => write!(f, "not a valid scalar"),
            WordsError::BadShares => write!(f, "the shares can't be combined"),
            WordsError::SlowHash => write!(f, "the slow hash failed"),
        }
    }
}

impl std::error::Error for WordsError {}

/// The secret words from random bytes: `count` words of 11 bits each, from
/// the BIP39 English list (ADR 0069 step 1). The caller supplies at least
/// `ceil(count * 11 / 8)` random bytes.
pub fn words_from_entropy(random: &[u8], count: usize) -> Result<Vec<String>, WordsError> {
    check_count(count)?;
    let need = (count * 11).div_ceil(8);
    if random.len() < need {
        return Err(WordsError::NotEnoughEntropy);
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let mut idx = 0usize;
        for b in 0..11 {
            let bit = i * 11 + b;
            let set = (random[bit / 8] >> (7 - bit % 8)) & 1;
            idx = (idx << 1) | usize::from(set);
        }
        out.push(
            wordlist_word(idx)
                .ok_or(WordsError::UnknownWord(i + 1))?
                .to_string(),
        );
    }
    Ok(out)
}

/// Whether `word` is one of the 2,048 BIP39 English words (the list the
/// words are made from, ADR 0069). Pure; checks one word at a time.
pub fn is_word(word: &str) -> bool {
    crate::recovery::wordlist_index(word).is_some()
}

/// The canonical bytes of the words: the words in order, single spaces
/// between them, lower case. Refuses a wrong count and words not in the list.
pub fn canonical_words(words: &[String]) -> Result<Zeroizing<Vec<u8>>, WordsError> {
    check_count(words.len())?;
    let mut out = Zeroizing::new(Vec::new());
    for (i, w) in words.iter().enumerate() {
        if wordlist_index(w).is_none() {
            return Err(WordsError::UnknownWord(i + 1));
        }
        if i > 0 {
            out.push(b' ');
        }
        out.extend_from_slice(w.as_bytes());
    }
    Ok(out)
}

fn check_count(n: usize) -> Result<(), WordsError> {
    if (MIN_WORDS..=MAX_WORDS).contains(&n) {
        Ok(())
    } else {
        Err(WordsError::Count(n))
    }
}

/// `P = hash_to_curve(words, salt)` on P-256 (RFC 9380, suite
/// `P256_XMD:SHA-256_SSWU_RO_`), with the firl domain tag. `words` are the
/// canonical bytes ([`canonical_words`]).
pub fn point_for_words(words: &[u8], salt: &[u8; 16]) -> ProjectivePoint {
    let mut msg = Vec::with_capacity(words.len() + salt.len() + 1);
    msg.push(words.len() as u8);
    msg.extend_from_slice(words);
    msg.extend_from_slice(salt);
    <NistP256 as GroupDigest>::hash_from_bytes(&[&msg], &[HASH_TO_CURVE_DST])
        .expect("hash-to-curve accepts any message and a short tag")
}

/// A random scalar from 32 bytes the caller drew: `None` if it is zero or
/// not below the group order (the caller draws again).
pub fn scalar_from_random(bytes: &[u8; 32]) -> Option<Scalar> {
    let s = Option::<Scalar>::from(Scalar::from_repr(FieldBytes::from(*bytes)))?;
    (!bool::from(s.is_zero())).then_some(s)
}

/// The blinded point `r * p`, compressed (33 bytes): what the owner sends.
pub fn blind(p: &ProjectivePoint, r: &Scalar) -> [u8; 33] {
    let q = (*p * r).to_affine();
    let mut out = [0u8; 33];
    out.copy_from_slice(q.to_bytes().as_slice());
    out
}

/// `x(k * P)` from the friend's answer `x(k * r * P)`: lifts the x-coordinate
/// to a point (either y; `x` is the same for `±Q`), multiplies by `r^-1`, and
/// returns the x-coordinate. Refuses an x that is not on the curve, so a
/// bad answer can't become a mask.
pub fn unblind(answer_x: &[u8; 32], r: &Scalar) -> Result<[u8; 32], WordsError> {
    let mut sec1 = [0u8; 33];
    sec1[0] = 0x02;
    sec1[1..].copy_from_slice(answer_x);
    let enc = Sec1Point::<NistP256>::from_bytes(sec1).map_err(|_| WordsError::BadPoint)?;
    let lifted: Option<AffinePoint> = AffinePoint::from_sec1_point(&enc).into();
    let lifted = lifted.ok_or(WordsError::BadPoint)?;
    let r_inv = Option::<Scalar>::from(r.invert()).ok_or(WordsError::BadScalar)?;
    let kp = (ProjectivePoint::from(lifted) * r_inv).to_affine();
    let x = kp.x();
    let mut out = [0u8; 32];
    out.copy_from_slice(&x);
    Ok(out)
}

/// The share at `x` of the polynomial `secret + Σ coeffs[j] · x^(j+1)`.
pub fn share_at(secret: &Scalar, coeffs: &[Scalar], x: u8) -> Scalar {
    let x = Scalar::from(u64::from(x));
    let mut acc = Scalar::ZERO;
    for c in coeffs.iter().rev() {
        acc = (acc + c) * x;
    }
    acc + secret
}

/// Shamir shares of `secret` as points on a polynomial of degree
/// `coeffs.len()`: `f(0) = secret`, `f(x) = secret + Σ coeffs[j] · x^(j+1)`.
/// Shares are for indices 1..=`n`. `coeffs` are random (the caller draws
/// them), so the threshold is `coeffs.len() + 1`.
pub fn split(secret: &Scalar, coeffs: &[Scalar], n: u8) -> Vec<(u8, Scalar)> {
    (1..=n)
        .map(|i| {
            let x = Scalar::from(u64::from(i));
            let mut acc = Scalar::ZERO;
            // Horner: ((c_k x + c_{k-1}) x + … ) x + secret.
            for c in coeffs.iter().rev() {
                acc = (acc + c) * x;
            }
            (i, acc + secret)
        })
        .collect()
}

/// The secret at 0 from `shares` (Lagrange interpolation). Any number of
/// shares at least the threshold gives the secret; fewer gives an arbitrary
/// value (the caller checks it against R, ADR 0069). Refuses repeated or zero
/// indices, and no shares.
pub fn combine(shares: &[(u8, Scalar)]) -> Result<Scalar, WordsError> {
    if shares.is_empty() {
        return Err(WordsError::BadShares);
    }
    for (i, (x, _)) in shares.iter().enumerate() {
        if *x == 0 || shares[..i].iter().any(|(y, _)| y == x) {
            return Err(WordsError::BadShares);
        }
    }
    let mut secret = Scalar::ZERO;
    for (i, (xi, yi)) in shares.iter().enumerate() {
        let xi_s = Scalar::from(u64::from(*xi));
        let mut num = Scalar::ONE;
        let mut den = Scalar::ONE;
        for (j, (xj, _)) in shares.iter().enumerate() {
            if i == j {
                continue;
            }
            let xj_s = Scalar::from(u64::from(*xj));
            num *= xj_s;
            den *= xj_s - xi_s;
        }
        let den_inv = Option::<Scalar>::from(den.invert()).ok_or(WordsError::BadShares)?;
        secret += *yi * num * den_inv;
    }
    Ok(secret)
}

/// The 32-byte mask for friend `index`: `KDF(words, x(k_i * P), i)`. Only the
/// owner's phone computes it (it knows the words), after the friend's answer.
pub fn mask_for(words: &[u8], x_kp: &[u8; 32], index: u8) -> [u8; 32] {
    let mut h = blake3::Hasher::new_derive_key(MASK_CONTEXT);
    h.update(&(words.len() as u32).to_be_bytes());
    h.update(words);
    h.update(x_kp);
    h.update(&[index]);
    *h.finalize().as_bytes()
}

/// `a XOR b`, for a share and its mask.
pub fn xor32(a: &[u8; 32], b: &[u8; 32]) -> [u8; 32] {
    let mut out = [0u8; 32];
    for (o, (x, y)) in out.iter_mut().zip(a.iter().zip(b.iter())) {
        *o = x ^ y;
    }
    out
}

/// A share's 32 bytes (big-endian), as stored masked.
pub fn share_bytes(share: &Scalar) -> [u8; 32] {
    let mut out = [0u8; 32];
    out.copy_from_slice(&share.to_repr());
    out
}

/// A share from 32 bytes (unmasked). `None` if not a valid nonzero scalar.
pub fn share_from_bytes(bytes: &[u8; 32]) -> Option<Scalar> {
    scalar_from_random(bytes)
}

/// Argon2id of the canonical words and the salt, for the owner's chip HMAC
/// (ADR 0069). 32 bytes. Slow on purpose: each guess costs this much on top
/// of the unlock.
pub fn slow_hash(words: &[u8], salt: &[u8; 16]) -> Result<Zeroizing<[u8; 32]>, WordsError> {
    use argon2::{Algorithm, Argon2, Params, Version};
    let params =
        Params::new(ARGON_M_KIB, ARGON_T, ARGON_P, Some(32)).map_err(|_| WordsError::SlowHash)?;
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut out = Zeroizing::new([0u8; 32]);
    argon
        .hash_password_into(words, salt, out.as_mut())
        .map_err(|_| WordsError::SlowHash)?;
    Ok(out)
}

/// The key that encrypts the owner's secret, from the chip's HMAC output over
/// [`slow_hash`] (ADR 0069). Domain-separated, so the HMAC output is never used
/// as a key directly.
pub fn secret_key(hmac_output: &[u8; 32]) -> Zeroizing<[u8; 32]> {
    Zeroizing::new(blake3::derive_key(SECRET_KEY_CONTEXT, hmac_output))
}

/// Seals the owner's secret material (`s` and the polynomial, ADR 0069) under
/// `key` with a fresh `nonce`. The output is `nonce ‖ ciphertext ‖ tag`, and
/// is what the phone keeps at rest: useless without the chip's HMAC, which
/// needs the words and an unlock.
pub fn seal_secret(
    key: &[u8; 32],
    nonce: &[u8; 12],
    plaintext: &[u8],
) -> Result<Vec<u8>, WordsError> {
    use chacha20poly1305::aead::{Aead, KeyInit};
    use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
    let key = Key::from(*key);
    let nonce_bytes = *nonce;
    let nonce = Nonce::from(*nonce);
    let cipher = ChaCha20Poly1305::new(&key);
    let ct = cipher
        .encrypt(&nonce, plaintext)
        .map_err(|_| WordsError::SlowHash)?;
    let mut out = Vec::with_capacity(12 + ct.len());
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ct);
    Ok(out)
}

/// Opens what [`seal_secret`] sealed. `None` if the key is wrong or the data
/// was changed.
pub fn open_secret(key: &[u8; 32], sealed: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    use chacha20poly1305::aead::{Aead, KeyInit};
    use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
    if sealed.len() < 12 {
        return None;
    }
    let (nonce, ct) = sealed.split_at(12);
    let key = Key::from(*key);
    let nonce: [u8; 12] = nonce.try_into().ok()?;
    let nonce = Nonce::from(nonce);
    let cipher = ChaCha20Poly1305::new(&key);
    cipher.decrypt(&nonce, ct).ok().map(Zeroizing::new)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORDS: &[&str] = &["abandon", "ability", "able", "about", "above", "absent"];

    fn words6() -> Vec<String> {
        WORDS.iter().map(|w| w.to_string()).collect()
    }

    #[test]
    fn rfc_9380_vector_for_p256_matches_the_library() {
        // RFC 9380 test vector, P256_XMD:SHA-256_SSWU_RO_, msg = "", with the
        // RFC's own DST: x-coordinate of the output point.
        let p = <NistP256 as GroupDigest>::hash_from_bytes(
            &[b""],
            &[b"QUUX-V01-CS02-with-P256_XMD:SHA-256_SSWU_RO_"],
        )
        .unwrap();
        let x = p.to_affine().x();
        assert_eq!(
            hex(&x),
            "2c15230b26dbc6fc9a37051158c95b79656e17a1a920b11394ca91c44247d3e4"
        );
    }

    fn hex(b: &[u8]) -> String {
        b.iter().map(|x| format!("{x:02x}")).collect()
    }

    #[test]
    fn words_round_trip_through_the_list() {
        let w = words6();
        let bytes = canonical_words(&w).unwrap();
        assert_eq!(&bytes[..], b"abandon ability able about above absent");
        // 6 words = 66 bits: 9 bytes of entropy.
        let random = [0xA5u8; 9];
        let got = words_from_entropy(&random, 6).unwrap();
        assert_eq!(got.len(), 6);
        assert!(canonical_words(&got).is_ok());
    }

    #[test]
    fn bad_word_counts_and_words_are_refused() {
        assert_eq!(canonical_words(&words6()[..2]), Err(WordsError::Count(2)));
        let mut w = words6();
        w[3] = "notaword".into();
        assert_eq!(canonical_words(&w), Err(WordsError::UnknownWord(4)));
        assert_eq!(
            words_from_entropy(&[0; 3], 6),
            Err(WordsError::NotEnoughEntropy)
        );
        assert_eq!(words_from_entropy(&[0; 16], 11), Err(WordsError::Count(11)));
    }

    #[test]
    fn point_for_words_is_deterministic_and_depends_on_salt_and_words() {
        let w = canonical_words(&words6()).unwrap();
        let salt = [7u8; 16];
        let p1 = point_for_words(&w, &salt).to_affine().to_bytes();
        let p2 = point_for_words(&w, &salt).to_affine().to_bytes();
        assert_eq!(p1, p2);
        let p3 = point_for_words(&w, &[8u8; 16]).to_affine().to_bytes();
        assert_ne!(p1, p3);
        let other = canonical_words(&words6()[..5]).unwrap();
        // Five words are refused by canonical_words, but point_for_words is
        // only given valid bytes; a different message still gives a different point.
        assert_ne!(p1, point_for_words(&other, &salt).to_affine().to_bytes());
    }

    #[test]
    fn blind_then_unblind_gives_x_of_k_times_p() {
        // The friend's key k, the owner's P and r. The friend answers
        // x(k * r * P); the owner's unblind must give x(k * P).
        let p = point_for_words(&canonical_words(&words6()).unwrap(), &[1u8; 16]);
        let k = scalar_from_random(&[0x11; 32]).unwrap();
        let r = scalar_from_random(&[0x22; 32]).unwrap();
        let blinded = blind(&p, &r);
        // What the chip does: k * (r * P), then the x-coordinate.
        let blinded_point = Sec1Point::<NistP256>::from_bytes(blinded).unwrap();
        let blinded_affine: AffinePoint =
            Option::from(AffinePoint::from_sec1_point(&blinded_point)).unwrap();
        let answer = (ProjectivePoint::from(blinded_affine) * k).to_affine();
        let mut answer_x = [0u8; 32];
        answer_x.copy_from_slice(&answer.x());
        let got = unblind(&answer_x, &r).unwrap();
        let mut expect = [0u8; 32];
        expect.copy_from_slice(&(p * k).to_affine().x());
        assert_eq!(got, expect);
    }

    #[test]
    fn unblind_refuses_an_x_not_on_the_curve() {
        // x = 0 gives x^3 + ax + b = b, and b is a non-square for P-256? Use
        // an x that has no square root: find one deterministically.
        let r = scalar_from_random(&[0x22; 32]).unwrap();
        let mut refused = false;
        for i in 0u8..=255 {
            let x = [i; 32];
            if unblind(&x, &r) == Err(WordsError::BadPoint) {
                refused = true;
                break;
            }
        }
        assert!(refused, "some x in 0..=255 is not on the curve");
    }

    #[test]
    fn shamir_three_of_five_recovers_and_two_do_not() {
        let secret = scalar_from_random(&[0x33; 32]).unwrap();
        let coeffs = [
            scalar_from_random(&[0x44; 32]).unwrap(),
            scalar_from_random(&[0x55; 32]).unwrap(),
        ];
        let shares = split(&secret, &coeffs, 5);
        assert_eq!(combine(&shares[..3]).unwrap(), secret);
        assert_eq!(combine(&[shares[4], shares[0], shares[2]]).unwrap(), secret);
        assert_eq!(
            combine(&shares).unwrap(),
            secret,
            "more than the threshold also works"
        );
        assert_ne!(
            combine(&shares[..2]).unwrap(),
            secret,
            "two shares are not enough"
        );
    }

    #[test]
    fn combine_refuses_repeats_and_zero_index() {
        let s = Scalar::from(5u64);
        assert_eq!(combine(&[(1, s), (1, s)]), Err(WordsError::BadShares));
        assert_eq!(combine(&[(0, s)]), Err(WordsError::BadShares));
        assert_eq!(combine(&[]), Err(WordsError::BadShares));
    }

    #[test]
    fn masks_hide_shares_and_unmask_back() {
        let secret = scalar_from_random(&[0x33; 32]).unwrap();
        let shares = split(&secret, &[scalar_from_random(&[0x44; 32]).unwrap()], 3);
        let words = canonical_words(&words6()).unwrap();
        let x_kp = [9u8; 32];
        let (idx, share) = shares[0];
        let masked = xor32(&share_bytes(&share), &mask_for(&words, &x_kp, idx));
        assert_ne!(masked, share_bytes(&share));
        // With the right answer, unmask gives the share back.
        let unmasked = xor32(&masked, &mask_for(&words, &x_kp, idx));
        assert_eq!(share_from_bytes(&unmasked), Some(share));
        // A different friend's answer does not.
        let wrong = xor32(&masked, &mask_for(&words, &[1u8; 32], idx));
        assert_ne!(share_from_bytes(&wrong), Some(share));
    }

    #[test]
    fn sealed_secret_opens_only_with_the_key() {
        let key = [3u8; 32];
        let sealed = seal_secret(&key, &[4u8; 12], b"secret material").unwrap();
        assert_eq!(&open_secret(&key, &sealed).unwrap()[..], b"secret material");
        assert!(open_secret(&[5u8; 32], &sealed).is_none());
        let mut bad = sealed.clone();
        let last = bad.len() - 1;
        bad[last] ^= 1;
        assert!(open_secret(&key, &bad).is_none());
    }

    #[test]
    fn slow_hash_is_deterministic_and_salted() {
        let words = canonical_words(&words6()).unwrap();
        let a = slow_hash(&words, &[1u8; 16]).unwrap();
        let b = slow_hash(&words, &[1u8; 16]).unwrap();
        let c = slow_hash(&words, &[2u8; 16]).unwrap();
        assert_eq!(a, b);
        assert_ne!(a, c);
        let key = secret_key(&a);
        assert_ne!(*key, *a, "the chip output is never the key itself");
    }
}
