//! The RSA-2048 blinded exchange for words recovery (ADR 0069, exchange kind
//! RSA). It replaces the P-256 blinded ECDH on Android, where ECDH with a
//! per-use key isn't reliable on all phones.
//!
//! The owner's phone does public operations only: it blinds, checks the
//! friend's answer and unblinds. The friend's chip does the one private
//! operation, `y = m^d mod n`, which the tests run in software with a test key.
//!
//! - `h = FDH(words, salt, friend's n)`: a full-domain hash, reduced mod `n`.
//! - The owner blinds `m = h * r^e mod n` with a fresh random `r`.
//! - The friend answers `y = m^d mod n`; the owner refuses `y` unless
//!   `y^e == m mod n`, then unblinds `x = y * r^-1 mod n` (= `h^d mod n`).
//! - Each share is masked with `mask_rsa(words, x, index)`.
//!
//! Only moduli of exactly 2048 bits, odd, with the exponent 65537 are
//! accepted. The owner's secret values (`r`, `m`, `x`) are zeroized on drop
//! where this module holds them.

use crypto_bigint::{BoxedUint, NonZero, Odd, Resize};
use zeroize::Zeroizing;

/// The modulus size, in bits.
pub const RSA_BITS: u32 = 2048;
/// The modulus size, in bytes.
pub const RSA_BYTES: usize = 256;
/// The only public exponent accepted (F4).
pub const RSA_E: u32 = 65537;
/// Bytes expanded before reduction, so the reduction bias is negligible.
const WIDE_BYTES: usize = 384;

/// Why an RSA exchange step was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RsaError {
    /// The friend's key isn't a 2048-bit odd modulus with exponent 65537.
    Key,
    /// A value is out of range (not below `n`, or not invertible).
    Range,
    /// The friend's answer doesn't check against the public key.
    Answer,
}

/// A friend's RSA public key as the owner's phone accepts it.
pub struct FriendKey {
    value: BoxedUint,
    n: Odd<BoxedUint>,
    n_bytes: [u8; RSA_BYTES],
}

impl FriendKey {
    /// The modulus, as the 256 big-endian bytes it was given as.
    pub fn modulus(&self) -> &[u8; RSA_BYTES] {
        &self.n_bytes
    }
}

/// A fresh blinding for one ask: `r` in big-endian bytes, zeroized on drop.
pub struct Blinding {
    r: Zeroizing<[u8; RSA_BYTES]>,
}

/// Accepts a friend's modulus `n` (256 big-endian bytes) and exponent `e`
/// only when `n` is an odd 2048-bit number and `e` is 65537.
pub fn friend_key(n: &[u8], e: u32) -> Result<FriendKey, RsaError> {
    if e != RSA_E || n.len() != RSA_BYTES {
        return Err(RsaError::Key);
    }
    // The top bit must be set, so the modulus has exactly 2048 bits.
    if n[0] & 0x80 == 0 {
        return Err(RsaError::Key);
    }
    let value = BoxedUint::from_be_slice(n, RSA_BITS).map_err(|_| RsaError::Key)?;
    let odd: Option<Odd<BoxedUint>> = Option::from(Odd::new(value.clone()));
    let n = odd.ok_or(RsaError::Key)?;
    let mut n_bytes = [0u8; RSA_BYTES];
    n_bytes.copy_from_slice(&value.to_be_bytes());
    Ok(FriendKey { value, n, n_bytes })
}

/// The friend's check of a blinded message `m` before its chip answers: `m`
/// must be 256 bytes and below `n`, and at least 2.
pub fn check_message(key: &FriendKey, m: &[u8]) -> Result<(), RsaError> {
    if m.len() != RSA_BYTES {
        return Err(RsaError::Range);
    }
    let value = BoxedUint::from_be_slice(m, RSA_BITS).map_err(|_| RsaError::Range)?;
    if value < BoxedUint::from(2u32) || value >= key.value {
        return Err(RsaError::Range);
    }
    Ok(())
}

/// A software stand-in for a friend's chip: `y = m^d mod n` after the range
/// check. Only for tests (feature `software-chip`); a phone's chip does this.
#[cfg(any(test, feature = "software-chip"))]
pub fn software_chip(key: &FriendKey, d: &[u8], m: &[u8]) -> Result<[u8; RSA_BYTES], RsaError> {
    check_message(key, m)?;
    let d = BoxedUint::from_be_slice(d, RSA_BITS).map_err(|_| RsaError::Range)?;
    let m = BoxedUint::from_be_slice(m, RSA_BITS).map_err(|_| RsaError::Range)?;
    let y = m.pow_mod(&d, &key.n);
    let mut out = [0u8; RSA_BYTES];
    out.copy_from_slice(&y.to_be_bytes());
    Ok(out)
}

fn expand(label: &str, parts: &[&[u8]], len: usize) -> Vec<u8> {
    let mut hasher = blake3::Hasher::new_derive_key(label);
    for part in parts {
        hasher.update(&(part.len() as u64).to_le_bytes());
        hasher.update(part);
    }
    let mut out = vec![0u8; len];
    hasher.finalize_xof().fill(&mut out);
    out
}

/// A value below `n`, from wide bytes: reduced mod `n`, then cut to the
/// modulus width.
fn reduce(wide: &[u8], n: &BoxedUint) -> BoxedUint {
    let precision = (wide.len() * 8) as u32;
    let x = BoxedUint::from_be_slice_truncated(wide, precision);
    let modulus = n.clone().resize(precision);
    let nz: NonZero<BoxedUint> = Option::from(NonZero::new(modulus)).expect("n is non-zero");
    let r = x.rem(&nz);
    r.resize(RSA_BITS)
}

fn exponent() -> BoxedUint {
    BoxedUint::from(RSA_E)
}

/// `h = FDH(words, salt, n)`: a point below `n`, bound to this friend's key.
fn point(words: &[u8], salt: &[u8; 16], key: &FriendKey) -> BoxedUint {
    let wide = expand(
        "firl/words-rsa-point/v1",
        &[words, salt, &key.n_bytes],
        WIDE_BYTES,
    );
    reduce(&wide, &key.value)
}

/// The point `h` for these words, salt and friend key, as bytes. It is public:
/// the owner and the friend's chip both compute it.
pub fn point_bytes(words: &[u8], salt: &[u8; 16], key: &FriendKey) -> [u8; RSA_BYTES] {
    let h = point(words, salt, key);
    let mut out = [0u8; RSA_BYTES];
    out.copy_from_slice(&h.to_be_bytes());
    out
}

/// A fresh blinding `r` (invertible mod `n`) from 64 random bytes.
pub fn blinding(random: &[u8; 64], key: &FriendKey) -> Result<Blinding, RsaError> {
    let wide = expand("firl/words-rsa-blind/v1", &[random], WIDE_BYTES);
    let r = reduce(&wide, &key.value);
    if bool::from(r.is_zero()) || Option::<BoxedUint>::from(r.invert_odd_mod(&key.n)).is_none() {
        return Err(RsaError::Range);
    }
    let mut bytes = Zeroizing::new([0u8; RSA_BYTES]);
    bytes.copy_from_slice(&r.to_be_bytes());
    Ok(Blinding { r: bytes })
}

/// The message the owner sends the friend: `m = h * r^e mod n`.
pub fn blind(
    words: &[u8],
    salt: &[u8; 16],
    key: &FriendKey,
    blinding: &Blinding,
) -> Result<[u8; RSA_BYTES], RsaError> {
    let r = BoxedUint::from_be_slice(&blinding.r[..], RSA_BITS).map_err(|_| RsaError::Range)?;
    let h = point(words, salt, key);
    let re = r.pow_mod(&exponent(), &key.n);
    let m = h.mul_mod(&re, &modulus_nz(key));
    let m = Zeroizing::new(m);
    let mut out = [0u8; RSA_BYTES];
    out.copy_from_slice(&m.to_be_bytes());
    Ok(out)
}

fn modulus_nz(key: &FriendKey) -> NonZero<BoxedUint> {
    Option::from(NonZero::new(key.value.clone())).expect("n is non-zero")
}

/// Checks the friend's answer `y` against `m` and unblinds it: returns
/// `x = y * r^-1 mod n`, which is `h^d mod n`. Refuses `y` not below `n`, or
/// one whose `e`-th power isn't `m`.
pub fn unblind(
    key: &FriendKey,
    m: &[u8; RSA_BYTES],
    answer: &[u8; RSA_BYTES],
    blinding: &Blinding,
) -> Result<Zeroizing<[u8; RSA_BYTES]>, RsaError> {
    let y = BoxedUint::from_be_slice(answer, RSA_BITS).map_err(|_| RsaError::Range)?;
    if y >= key.value {
        return Err(RsaError::Range);
    }
    let m_val = BoxedUint::from_be_slice(m, RSA_BITS).map_err(|_| RsaError::Range)?;
    if y.pow_mod(&exponent(), &key.n) != m_val {
        return Err(RsaError::Answer);
    }
    let r = BoxedUint::from_be_slice(&blinding.r[..], RSA_BITS).map_err(|_| RsaError::Range)?;
    let r_inv: BoxedUint = Option::from(r.invert_odd_mod(&key.n)).ok_or(RsaError::Range)?;
    let x = y.mul_mod(&r_inv, &modulus_nz(key));
    let mut out = Zeroizing::new([0u8; RSA_BYTES]);
    out.copy_from_slice(&x.to_be_bytes());
    Ok(out)
}

/// The mask for one share: `KDF(words, x, index)`, 32 bytes.
pub fn mask_rsa(words: &[u8], x: &[u8; RSA_BYTES], index: u8) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new_derive_key("firl/words-rsa-mask/v1");
    hasher.update(&(words.len() as u64).to_le_bytes());
    hasher.update(words);
    hasher.update(x);
    hasher.update(&[index]);
    *hasher.finalize().as_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A TEST KEY, 2048 bits, generated for these tests only. Never used
    /// outside tests.
    const TEST_N: &str = "b6fa7dca6943750df6e7ac8827d224b04bd825f9e09a6cd2141c55852ec03ea999680c0a83add10bae7148125bf871b5bdd50fd1dcbe099f5691b2edb5414d4a957d6e97f42a22f3ccdcafe32c87400b31d92f1251be267c5e3ab8bd480275ab3a5f978196e2942465bb9925ca9010eb4640e9ba11d3f4259fb0f6cf5a81968a5a36179f099f93d4f23cb76c6756dde4bf1af47a60370c42564590a265369f3bb2786e72f2dad74cbc801c9b41a254ad23338a5cc1e20a9e2773dc13500c0049ab2fc22263cf79984df0f79585f28d4de2eddf6dcd41ac755b3b8127d7df18721917586acaa3ca10cd85bcfa5797343aefbb670e25b64c13a7596c0b1e3c15e3";
    const TEST_D: &str = "b12f633bec2ebc5ce7687433ec8b9ba773ea3cebf948d073a5b1c246937ce9b105b23166c5183dc3d80a2e4648f50df77579aa360851a5b3bbfa9e8f7ce35d5b09e34a82ae9756fd4ab5b14484cbfb825ba4f9e5fd6dea8aa81ca8e3f1a52018cd0fe0004701e57e515d15f1f873054f2eda90f9f3659198154921d6acc7abe36e058638a8af5f70103accb639fd55b7bfbd2b288ad39149feb4404e7c9f28dc757d912740e35c7907bfd3d7dcaa2e19ade9f6cd81487e532d68f5c964a0c7be7c7e82ab3f8ed881be47fd2546a50d610658a2429323dead05796222116b7d25b053708004beaa9de3cd01280c2c76a82813bb639a2cf3e31bb17660cfb174b1";

    fn hex(s: &str) -> Vec<u8> {
        let s = s.trim();
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    fn test_key() -> FriendKey {
        friend_key(&hex(TEST_N), RSA_E).unwrap()
    }

    /// The friend's chip, in software: `y = m^d mod n`, refusing `m` not in
    /// range.
    fn friend_answer(m: &[u8; RSA_BYTES], key: &FriendKey) -> [u8; RSA_BYTES] {
        let d = BoxedUint::from_be_slice(&hex(TEST_D), RSA_BITS).unwrap();
        let m = BoxedUint::from_be_slice(m, RSA_BITS).unwrap();
        assert!(m < key.value, "the chip refuses m out of range");
        let y = m.pow_mod(&d, &key.n);
        let mut out = [0u8; RSA_BYTES];
        out.copy_from_slice(&y.to_be_bytes());
        out
    }

    const WORDS: &[u8] = b"test words";
    const SALT: [u8; 16] = [7; 16];

    #[test]
    fn owner_and_friend_agree_on_h_to_the_d() {
        let key = test_key();
        let blind_r = blinding(&[3; 64], &key).unwrap();
        let m = blind(WORDS, &SALT, &key, &blind_r).unwrap();
        let answer = friend_answer(&m, &key);
        let x = unblind(&key, &m, &answer, &blind_r).unwrap();
        // h^d computed directly, without any blinding.
        let h = point(WORDS, &SALT, &key);
        let d = BoxedUint::from_be_slice(&hex(TEST_D), RSA_BITS).unwrap();
        let direct = h.pow_mod(&d, &key.n).to_be_bytes();
        assert_eq!(&x[..], &direct[..]);
    }

    #[test]
    fn a_wrong_answer_is_refused() {
        let key = test_key();
        let blind_r = blinding(&[3; 64], &key).unwrap();
        let m = blind(WORDS, &SALT, &key, &blind_r).unwrap();
        let mut answer = friend_answer(&m, &key);
        answer[255] ^= 1;
        assert_eq!(
            unblind(&key, &m, &answer, &blind_r).err(),
            Some(RsaError::Answer)
        );
    }

    #[test]
    fn an_answer_not_below_n_is_refused() {
        let key = test_key();
        let blind_r = blinding(&[3; 64], &key).unwrap();
        let m = blind(WORDS, &SALT, &key, &blind_r).unwrap();
        let answer = [0xff; RSA_BYTES];
        assert_eq!(
            unblind(&key, &m, &answer, &blind_r).err(),
            Some(RsaError::Range)
        );
    }

    #[test]
    fn each_ask_blinds_afresh_and_unblinds_the_same() {
        let key = test_key();
        let a = blinding(&[1; 64], &key).unwrap();
        let b = blinding(&[2; 64], &key).unwrap();
        let ma = blind(WORDS, &SALT, &key, &a).unwrap();
        let mb = blind(WORDS, &SALT, &key, &b).unwrap();
        assert_ne!(ma, mb, "a fresh r gives a fresh message");
        let xa = unblind(&key, &ma, &friend_answer(&ma, &key), &a).unwrap();
        let xb = unblind(&key, &mb, &friend_answer(&mb, &key), &b).unwrap();
        assert_eq!(xa, xb);
    }

    #[test]
    fn a_key_that_is_even_small_or_not_2048_bits_is_refused() {
        let mut even = hex(TEST_N);
        let last = even.len() - 1;
        even[last] &= !1;
        assert!(friend_key(&even, RSA_E).is_err());
        let mut small = vec![0u8; RSA_BYTES];
        small[RSA_BYTES - 1] = 3;
        assert!(friend_key(&small, RSA_E).is_err());
        let mut short_bits = hex(TEST_N);
        short_bits[0] = 0x40;
        assert!(friend_key(&short_bits, RSA_E).is_err());
        assert!(friend_key(&[0u8; 255], RSA_E).is_err());
    }

    #[test]
    fn a_message_must_be_below_n_and_at_least_two() {
        let key = test_key();
        assert!(check_message(&key, &[0xff; RSA_BYTES]).is_err());
        let mut two = [0u8; RSA_BYTES];
        two[RSA_BYTES - 1] = 2;
        assert!(check_message(&key, &two).is_ok());
        let mut one = [0u8; RSA_BYTES];
        one[RSA_BYTES - 1] = 1;
        assert!(check_message(&key, &one).is_err());
        assert!(check_message(&key, &[2u8; 255]).is_err());
    }

    #[test]
    fn a_key_with_another_exponent_is_refused() {
        assert!(friend_key(&hex(TEST_N), 3).is_err());
    }

    /// A pinned vector: every phone must compute the same point and mask.
    /// Cross-checked with an independent Python computation (the `blake3`
    /// package and integer arithmetic), which gave the same values.
    #[test]
    fn the_point_and_mask_are_pinned() {
        let key = test_key();
        let h = point(WORDS, &SALT, &key).to_be_bytes();
        let hex_h: String = h.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex_h, "0f43cd58e239cfb008d8232ffdcc2ab134b49735d68bff75b2a6af7203c634a0117b49be5f4e376e34ccb471fca8c213a02db0c436498a1b25b4180944493c0f35e7b459f91312231ddc6c43c41ee755b9b8ebb43d49e575785c14794394a99f7dbedff40d66f6474351ee44444223f2e0b2437e2508fa86fbfa9979a446ab56179326dc47233732e6b9a9fb0eaae1bf127237b087ca693ffc35afdbb07d1fcc7af1534cb0c0df093b40f1683966306074132a2a99090543c2117e172c79d4b4ddaef6607dc57900302c96594c46c19046d2e14ddc0ca170a76a2db56f4dc28e268ba60445d6495b71be77b4f65f1f750ab0270aafa5597adaa798701edc7613");
        let mut x = [0u8; RSA_BYTES];
        x.copy_from_slice(&h);
        let mask: String = mask_rsa(WORDS, &x, 1)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(
            mask,
            "939a4e7074a8a3f703713c03373cc2c1f98049c0d044796480c45c0b0332291f"
        );
    }
}

/// The label the friends' RSA keys are made under (ADR 0069).
pub const KEY_LABEL: &[u8] = b"firl/words-rsa-key/v1";

/// The attestation challenge for a friend's RSA key (ADR 0069): a hash of the
/// key's label, the friend's identity key, the owner's identity key and the
/// setup's salt, each with its length in front. The key can then only be used
/// for this friend, this owner and this setup.
pub fn key_challenge(friend: &[u8], owner: &[u8], salt: &[u8]) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new_derive_key("firl/words-rsa-key-challenge/v1");
    for part in [KEY_LABEL, friend, owner, salt] {
        hasher.update(&(part.len() as u64).to_be_bytes());
        hasher.update(part);
    }
    *hasher.finalize().as_bytes()
}

/// The opaque id of a friend's RSA key, made from its attestation challenge
/// with its own label (ADR 0069). The app names its Keystore key with it, so
/// one owner's old and new keys can both exist on a phone.
pub fn key_id(challenge: &[u8; 32]) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new_derive_key("firl/words-rsa-key-id/v1");
    hasher.update(challenge);
    *hasher.finalize().as_bytes()
}

#[cfg(test)]
mod challenge_tests {
    use super::key_challenge;

    #[test]
    fn the_challenge_names_the_friend_the_owner_and_the_salt() {
        let base = key_challenge(b"friend", b"owner", b"salt");
        assert_eq!(base, key_challenge(b"friend", b"owner", b"salt"));
        assert_ne!(base, key_challenge(b"other", b"owner", b"salt"));
        assert_ne!(base, key_challenge(b"friend", b"other", b"salt"));
        assert_ne!(base, key_challenge(b"friend", b"owner", b"other"));
        // Lengths are part of the hash: shifting bytes between fields changes it.
        assert_ne!(
            key_challenge(b"ab", b"c", b"d"),
            key_challenge(b"a", b"bc", b"d")
        );
    }
}
