//! The recovery key (PLAN.md §3.5, ADR 0008, ADR 0023).
//!
//! A recovery key is **not** kept on the phone. It is 32 random bytes,
//! shown once at setup as 24 words (BIP39 English) and a QR code, to print
//! or write down. From those bytes everyone derives the same P-256 key pair,
//! so the words alone restore it on a new phone, on any platform.
//!
//! - Words: standard BIP39 for 256 bits (24 words, 8-bit SHA-256 checksum).
//! - Key: scalar = BLAKE3("firl/recovery-key/v1" ‖ entropy ‖ counter) read as
//!   a big-endian number, with the smallest counter (0, 1, …) giving a valid
//!   non-zero scalar below the curve order.
//! - QR payload: `"FIRLRK" ‖ 0x01 ‖ entropy (32) ‖ first 4 bytes of
//!   SHA-256(entropy)`.
//!
//! Sans-IO: the caller supplies the random bytes. The secret is wiped from
//! memory when dropped.

use crate::{signature_from_raw, PublicKey, Signature};
use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature as EcdsaSignature, SigningKey};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

const WORDLIST: &str = include_str!("bip39_english.txt");
const QR_MAGIC: &[u8; 6] = b"FIRLRK";
const QR_VERSION: u8 = 1;
/// Number of recovery words.
pub const WORD_COUNT: usize = 24;

/// Why recovery words or a recovery QR were refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecoveryError {
    /// Not exactly 24 words.
    WordCount(usize),
    /// Word number `.0` (from 1) isn't in the BIP39 English list.
    UnknownWord(usize),
    /// The words don't add up (a typo or a swapped word).
    Checksum,
    /// The QR payload isn't a firl recovery code (or is damaged).
    BadQr,
}

impl std::fmt::Display for RecoveryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RecoveryError::WordCount(n) => write!(f, "expected 24 words, got {n}"),
            RecoveryError::UnknownWord(i) => write!(f, "word {i} is not a recovery word"),
            RecoveryError::Checksum => write!(f, "the words don't match (check for a typo)"),
            RecoveryError::BadQr => write!(f, "not a firl recovery code"),
        }
    }
}

impl std::error::Error for RecoveryError {}

fn words() -> impl Iterator<Item = &'static str> {
    WORDLIST.lines()
}

fn word_index(w: &str) -> Option<usize> {
    words().position(|x| x == w)
}

/// The word at `index` (0 to 2047) of the BIP39 English list, for the
/// words-and-friends recovery (ADR 0069).
pub(crate) fn wordlist_word(index: usize) -> Option<&'static str> {
    words().nth(index)
}

/// The index (0 to 2047) of `word` in the BIP39 English list, for the
/// words-and-friends recovery (ADR 0069). Case-sensitive: lower case only.
pub(crate) fn wordlist_index(word: &str) -> Option<usize> {
    word_index(word)
}

/// A recovery secret: 32 bytes of entropy and the key derived from them.
/// Never printed in `Debug`, wiped on drop.
pub struct RecoverySecret {
    entropy: Zeroizing<[u8; 32]>,
    key: SigningKey,
}

impl std::fmt::Debug for RecoverySecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "RecoverySecret(public {:?})", self.public_key())
    }
}

impl RecoverySecret {
    /// The recovery secret for `entropy`: 32 bytes from a secure random
    /// source (the caller's; this crate has no randomness).
    pub fn from_entropy(entropy: [u8; 32]) -> Self {
        let entropy = Zeroizing::new(entropy);
        let key = derive(&entropy);
        RecoverySecret { entropy, key }
    }

    /// Restores from the 24 words (case and extra spaces ignored).
    pub fn from_words(phrase: &str) -> Result<Self, RecoveryError> {
        let list: Vec<String> = phrase.split_whitespace().map(str::to_lowercase).collect();
        if list.len() != WORD_COUNT {
            return Err(RecoveryError::WordCount(list.len()));
        }
        // 24 × 11 bits = 256 bits of entropy + 8 bits of checksum.
        let mut bits = Zeroizing::new([false; 264]);
        for (i, w) in list.iter().enumerate() {
            let idx = word_index(w).ok_or(RecoveryError::UnknownWord(i + 1))?;
            for b in 0..11 {
                bits[i * 11 + b] = (idx >> (10 - b)) & 1 == 1;
            }
        }
        let mut entropy = Zeroizing::new([0u8; 32]);
        for (i, byte) in entropy.iter_mut().enumerate() {
            for b in 0..8 {
                *byte |= u8::from(bits[i * 8 + b]) << (7 - b);
            }
        }
        let mut check = 0u8;
        for b in 0..8 {
            check |= u8::from(bits[256 + b]) << (7 - b);
        }
        if check != Sha256::digest(*entropy)[0] {
            return Err(RecoveryError::Checksum);
        }
        Ok(Self::from_entropy(*entropy))
    }

    /// The 24 words to write down (BIP39 English).
    pub fn words(&self) -> Zeroizing<String> {
        let check = Sha256::digest(*self.entropy)[0];
        let mut bytes = Zeroizing::new([0u8; 33]);
        bytes[..32].copy_from_slice(&*self.entropy);
        bytes[32] = check;
        let list: Vec<&str> = words().collect();
        let mut out = Zeroizing::new(String::new());
        for i in 0..WORD_COUNT {
            let mut idx = 0usize;
            for b in 0..11 {
                let bit = i * 11 + b;
                let set = (bytes[bit / 8] >> (7 - bit % 8)) & 1;
                idx = (idx << 1) | usize::from(set);
            }
            if i > 0 {
                out.push(' ');
            }
            out.push_str(list[idx]);
        }
        out
    }

    /// The bytes to show as a QR code.
    pub fn qr_payload(&self) -> Zeroizing<Vec<u8>> {
        let mut out = Zeroizing::new(Vec::with_capacity(43));
        out.extend_from_slice(QR_MAGIC);
        out.push(QR_VERSION);
        out.extend_from_slice(&*self.entropy);
        out.extend_from_slice(&Sha256::digest(*self.entropy)[..4]);
        out
    }

    /// Restores from a scanned QR payload.
    pub fn from_qr_payload(bytes: &[u8]) -> Result<Self, RecoveryError> {
        if bytes.len() != 43 || &bytes[..6] != QR_MAGIC || bytes[6] != QR_VERSION {
            return Err(RecoveryError::BadQr);
        }
        let mut entropy = Zeroizing::new([0u8; 32]);
        entropy.copy_from_slice(&bytes[7..39]);
        if bytes[39..] != Sha256::digest(*entropy)[..4] {
            return Err(RecoveryError::BadQr);
        }
        Ok(Self::from_entropy(*entropy))
    }

    /// The recovery public key, shared with contacts at meetings.
    pub fn public_key(&self) -> PublicKey {
        let point = self.key.verifying_key().to_sec1_point(true);
        crate::parse_public_key(point.as_bytes()).expect("a valid key")
    }

    /// Signs `msg` (deterministic RFC 6979 ECDSA over SHA-256, low S), as
    /// every firl signature. Never fails; the `Result` matches signing
    /// closures elsewhere.
    pub fn sign(&self, msg: &[u8]) -> Result<Signature, std::convert::Infallible> {
        let sig: EcdsaSignature = self.key.sign(msg);
        Ok(signature_from_raw(&sig.to_bytes()).expect("a valid signature"))
    }
}

fn derive(entropy: &[u8; 32]) -> SigningKey {
    for counter in 0u32.. {
        let candidate = Zeroizing::new(crate::hash(&[
            b"firl/recovery-key/v1",
            entropy,
            &counter.to_be_bytes(),
        ]));
        if let Ok(k) = SigningKey::from_slice(&*candidate) {
            return k;
        }
    }
    unreachable!("a valid scalar is found with overwhelming probability")
}
