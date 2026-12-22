//! The words-and-friends protocol over [`crate::words`] (ADR 0069), sans-IO.
//!
//! The owner's phone holds the secret `s` (a Shamir polynomial of degree
//! `K - 1` with `s` as constant term) only while setting up. This module is
//! the arithmetic of each step; the node and the app move the bytes.
//!
//! Enrolment of friend `i` (owner O, friend F with chip key `k_i`):
//! 1. O: [`owner_blind`] gives `r` and `r * P`; O sends the point to F.
//! 2. F: the chip computes `x(k_i * r * P)` after an unlock; [`friend_answer`]
//!    is the reference for that operation (the chip does it in the app).
//! 3. O: [`owner_finish_enrol`] unblinds to `x(k_i * P)`, makes the mask, and
//!    returns `share_i XOR mask_i`. F stores that and nothing else.
//!
//! Recovery: O's new phone does step 1 for each friend it meets, unmasks the
//! shares with [`owner_unmask`], and [`rebuild_secret`] tries each set of `K`
//! shares until `s * G` equals `R` from the RecoveryCert.

use crate::words::{
    blind, combine, mask_for, point_for_words, scalar_from_random, share_at, share_bytes,
    share_from_bytes, unblind, xor32, WordsError,
};
use firl_types::PublicKey;
use p256::elliptic_curve::group::GroupEncoding;
use p256::elliptic_curve::point::AffineCoordinates;
use p256::elliptic_curve::sec1::{FromSec1Point, Sec1Point};
use p256::{AffinePoint, NistP256, ProjectivePoint, Scalar};
use zeroize::Zeroizing;

/// The owner's secret while enrolment is open: `s` and the polynomial's
/// other coefficients. Never logged; `Debug` prints nothing secret.
pub struct SecretSet {
    /// The recovery secret, the polynomial's constant term.
    pub s: Scalar,
    /// The other `K - 1` coefficients, in order.
    pub coeffs: Vec<Scalar>,
}

impl std::fmt::Debug for SecretSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SecretSet(threshold {})", self.coeffs.len() + 1)
    }
}

impl SecretSet {
    /// A secret set from random scalars the caller drew: `s` and `k - 1`
    /// coefficients. `None` if one of them isn't a valid nonzero scalar (the
    /// caller draws again). A threshold of one (`k == 1`, the secret is the
    /// share) is made only in dev builds (ADR 0069).
    pub fn from_random(random: &[[u8; 32]], k: usize) -> Option<SecretSet> {
        let least = if cfg!(feature = "dev") { 1 } else { 2 };
        if k < least || random.len() < k {
            return None;
        }
        let s = scalar_from_random(&random[0])?;
        let coeffs = random[1..k]
            .iter()
            .map(scalar_from_random)
            .collect::<Option<Vec<_>>>()?;
        Some(SecretSet { s, coeffs })
    }

    /// The share for friend `index` (1 to 255): `f(index)`.
    pub fn share(&self, index: u8) -> (u8, Scalar) {
        (index, share_at(&self.s, &self.coeffs, index))
    }

    /// The bytes to seal: `s` then the coefficients, 32 bytes each.
    pub fn encode(&self) -> Zeroizing<Vec<u8>> {
        let mut out = Zeroizing::new(Vec::with_capacity(32 * (1 + self.coeffs.len())));
        out.extend_from_slice(&share_bytes(&self.s));
        for c in &self.coeffs {
            out.extend_from_slice(&share_bytes(c));
        }
        out
    }

    /// Reads [`SecretSet::encode`]'s bytes for a threshold of `k`.
    pub fn decode(bytes: &[u8], k: usize) -> Option<SecretSet> {
        if bytes.len() != 32 * k {
            return None;
        }
        let mut parts = bytes.chunks_exact(32).map(|c| {
            let mut a = [0u8; 32];
            a.copy_from_slice(c);
            share_from_bytes(&a)
        });
        let s = parts.next()??;
        let coeffs = parts.collect::<Option<Vec<_>>>()?;
        Some(SecretSet { s, coeffs })
    }
}

/// `R = s * G`, the recovery public key that goes into the RecoveryCert.
pub fn recovery_public_key(s: &Scalar) -> PublicKey {
    let p = (ProjectivePoint::GENERATOR * s).to_affine();
    let bytes = p.to_bytes();
    crate::parse_public_key(bytes.as_slice()).expect("a nonzero scalar gives a valid point")
}

/// Checks a point a friend or owner received: a SEC1 P-256 point (33 bytes
/// compressed or 65 uncompressed), on the curve, not the identity. Returns it
/// compressed. Refused points never reach the chip.
pub fn check_point(bytes: &[u8]) -> Result<[u8; 33], WordsError> {
    // Only the standard SEC1 forms: 0x02/0x03 (33 bytes) and 0x04 (65 bytes).
    match (bytes.first(), bytes.len()) {
        (Some(0x02 | 0x03), 33) | (Some(0x04), 65) => {}
        _ => return Err(WordsError::BadPoint),
    }
    let enc = Sec1Point::<NistP256>::from_bytes(bytes).map_err(|_| WordsError::BadPoint)?;
    let affine: Option<AffinePoint> = AffinePoint::from_sec1_point(&enc).into();
    let affine = affine.ok_or(WordsError::BadPoint)?;
    let compressed = affine.to_bytes();
    if compressed.len() != 33 {
        return Err(WordsError::BadPoint);
    }
    let mut out = [0u8; 33];
    out.copy_from_slice(compressed.as_slice());
    Ok(out)
}

/// The reference for a friend's chip: `x(k * point)` for a checked point.
/// The phone's own key does this inside its Keystore; the trial compares
/// against this function.
pub fn friend_answer(k: &Scalar, point: &[u8]) -> Result<[u8; 32], WordsError> {
    let p = check_point(point)?;
    let enc = Sec1Point::<NistP256>::from_bytes(p).map_err(|_| WordsError::BadPoint)?;
    let affine: Option<AffinePoint> = AffinePoint::from_sec1_point(&enc).into();
    let affine = affine.ok_or(WordsError::BadPoint)?;
    let out = (ProjectivePoint::from(affine) * k).to_affine();
    let mut x = [0u8; 32];
    x.copy_from_slice(&out.x());
    Ok(x)
}

/// What the owner keeps for one enrolment round: the blinding `r`, and the
/// point sent to the friend.
pub struct Blinding {
    /// The random blind (never sent).
    pub r: Scalar,
    /// `r * P`, compressed: what the friend gets.
    pub point: [u8; 33],
}

/// Step 1 of enrolment or recovery: `r * P` for the words and salt. `random`
/// is 32 random bytes; `None` if they aren't a valid nonzero scalar.
pub fn owner_blind(words: &[u8], salt: &[u8; 16], random: &[u8; 32]) -> Option<Blinding> {
    let r = scalar_from_random(random)?;
    let p = point_for_words(words, salt);
    let point = blind(&p, &r);
    Some(Blinding { r, point })
}

/// Step 3 of enrolment: from the friend's answer, the masked share
/// `share XOR mask` that the friend stores. `index` is the friend's index.
pub fn owner_finish_enrol(
    words: &[u8],
    blinding: &Blinding,
    answer_x: &[u8; 32],
    index: u8,
    share: &Scalar,
) -> Result<[u8; 32], WordsError> {
    let x_kp = unblind(answer_x, &blinding.r)?;
    let mask = mask_for(words, &x_kp, index);
    Ok(xor32(&share_bytes(share), &mask))
}

/// Recovery: the share behind a friend's stored masked share, from the
/// friend's answer. `None` if the unmasked bytes aren't a valid scalar.
pub fn owner_unmask(
    words: &[u8],
    blinding: &Blinding,
    answer_x: &[u8; 32],
    index: u8,
    masked: &[u8; 32],
) -> Result<Option<Scalar>, WordsError> {
    let x_kp = unblind(answer_x, &blinding.r)?;
    let mask = mask_for(words, &x_kp, index);
    Ok(share_from_bytes(&xor32(masked, &mask)))
}

/// Recovery: the secret from `shares`, trying every set of `k` of them until
/// `s * G` equals `r`. A wrong share (a dishonest friend, or wrong words)
/// makes every set fail, and the result is `None`.
pub fn rebuild_secret(shares: &[(u8, Scalar)], k: usize, r: &PublicKey) -> Option<Scalar> {
    if k == 0 || shares.len() < k {
        return None;
    }
    let mut idx: Vec<usize> = (0..k).collect();
    loop {
        let chosen: Vec<(u8, Scalar)> = idx.iter().map(|&i| shares[i]).collect();
        if let Ok(s) = combine(&chosen) {
            if recovery_public_key(&s) == *r {
                return Some(s);
            }
        }
        // Next combination in lexicographic order.
        let mut i = k;
        let mut advanced = false;
        while i > 0 {
            i -= 1;
            if idx[i] < shares.len() - k + i {
                idx[i] += 1;
                for j in i + 1..k {
                    idx[j] = idx[j - 1] + 1;
                }
                advanced = true;
                break;
            }
        }
        if !advanced {
            return None;
        }
    }
}

/// Signs `msg` with the words secret `s`, whose public key is R = s·G (the
/// recovery cert's recovery signature). Deterministic ECDSA, as every firl
/// signature. `None` if `s` is zero.
pub fn sign_with_secret(s: &Scalar, msg: &[u8]) -> Option<firl_types::Signature> {
    use p256::ecdsa::signature::Signer;
    let nz = p256::NonZeroScalar::new(*s).into_option()?;
    let key = p256::ecdsa::SigningKey::from(nz);
    let sig: p256::ecdsa::Signature = key.sign(msg);
    crate::signature_from_raw(&sig.to_bytes()).ok()
}
