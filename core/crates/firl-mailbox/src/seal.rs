//! The two seals on mail (ADR 0043 §8), both HPKE (RFC 9180, base mode,
//! X25519 + HKDF-SHA256 + ChaCha20-Poly1305, as in `firl-wake`):
//!
//! ```text
//! letter  = seal(receiver's mailbox key, length (4, big-endian) ‖ message ‖ zeros)
//! deposit = seal(holder's mailbox key, slot (33) ‖ receipt key (32) ‖ letter)
//! ```
//!
//! The **letter** is what the holder keeps: padded so its whole size is one
//! of [`crate::PADDING_BUCKETS`], and only the receiver opens it. The
//! **deposit** is what travels to the holder: it hides whose slot it is from
//! a go-between who passes it on. The **receipt key** is a random secret of
//! the sender's, new for every deposit: whoever can prove they know it opened
//! the deposit, so it is what a holder's receipt is made with. HPKE base mode doesn't say who sealed it:
//! the message inside is Olm encrypted, which does.

use crate::HELD_BUCKETS;
use hpke::aead::ChaCha20Poly1305;
use hpke::kdf::HkdfSha256;
use hpke::kem::X25519HkdfSha256;
use hpke::{Deserializable, Kem as _, OpModeR, OpModeS, Serializable};

type Kem = X25519HkdfSha256;

/// Bytes of a slot's name: the receiver's identity key.
pub const SLOT_LEN: usize = 33;
/// What HPKE adds: the encapsulated key and the tag.
const SEAL_LEN: usize = 32 + 16;
const LENGTH_LEN: usize = 4;
/// Bytes of a deposit's receipt key.
pub const RECEIPT_KEY_LEN: usize = 32;
/// The longest message a letter of `bucket` bytes holds.
pub const fn max_letter_in(bucket: usize) -> usize {
    bucket - SEAL_LEN - LENGTH_LEN
}
/// The longest message any letter holds (a 16 KiB letter).
pub const MAX_LETTER: usize = max_letter_in(HELD_BUCKETS[HELD_BUCKETS.len() - 1]);

/// HPKE `info`: binds each seal to its one use.
const LETTER_INFO: &[u8] = b"firl/mailbox-letter/1";
const DEPOSIT_INFO: &[u8] = b"firl/mailbox-deposit/1";

/// Why something can't be sealed or opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SealError {
    /// Not an X25519 key.
    BadKey,
    /// The message is longer than [`MAX_LETTER`].
    TooLong,
    /// Doesn't open: changed, made up, or sealed to another key.
    Forged,
}

/// A phone's public mailbox key: others seal mail for it, and deposits it
/// should hold, to this key.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct MailboxPublicKey([u8; 32]);

impl MailboxPublicKey {
    /// From its 32 bytes (refuses bytes that aren't an X25519 key).
    pub fn from_bytes(bytes: [u8; 32]) -> Result<Self, SealError> {
        <Kem as hpke::Kem>::PublicKey::from_bytes(&bytes).map_err(|_| SealError::BadKey)?;
        Ok(MailboxPublicKey(bytes))
    }

    /// Its 32 bytes.
    pub fn to_bytes(self) -> [u8; 32] {
        self.0
    }
}

/// A phone's secret mailbox key. Never printed.
#[derive(Clone)]
pub struct MailboxSecretKey {
    secret: <Kem as hpke::Kem>::PrivateKey,
    public: MailboxPublicKey,
}

impl MailboxSecretKey {
    /// A new random key (from the system's random source).
    pub fn generate() -> Self {
        let (secret, public) = Kem::gen_keypair();
        MailboxSecretKey {
            secret,
            public: MailboxPublicKey(public.to_bytes().into()),
        }
    }

    /// From its 32 bytes.
    pub fn from_bytes(bytes: &[u8; 32]) -> Result<Self, SealError> {
        let secret =
            <Kem as hpke::Kem>::PrivateKey::from_bytes(bytes).map_err(|_| SealError::BadKey)?;
        let public = Kem::sk_to_pk(&secret);
        Ok(MailboxSecretKey {
            secret,
            public: MailboxPublicKey(public.to_bytes().into()),
        })
    }

    /// Its 32 bytes, for the phone's encrypted database only.
    pub fn to_bytes(&self) -> [u8; 32] {
        self.secret.to_bytes().into()
    }

    /// The matching public key.
    pub fn public(&self) -> MailboxPublicKey {
        self.public
    }
}

impl std::fmt::Debug for MailboxSecretKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "MailboxSecretKey(for {:?})", self.public)
    }
}

fn seal(to: MailboxPublicKey, info: &[u8], plain: &[u8]) -> Result<Vec<u8>, SealError> {
    let pk = <Kem as hpke::Kem>::PublicKey::from_bytes(&to.0).map_err(|_| SealError::BadKey)?;
    let (enc, ciphertext) = hpke::single_shot_seal::<ChaCha20Poly1305, HkdfSha256, Kem>(
        &OpModeS::Base,
        &pk,
        info,
        plain,
        &[],
    )
    .map_err(|_| SealError::BadKey)?;
    let mut out = enc.to_bytes().to_vec();
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

fn open(key: &MailboxSecretKey, info: &[u8], sealed: &[u8]) -> Result<Vec<u8>, SealError> {
    let (enc, ciphertext) = sealed.split_first_chunk::<32>().ok_or(SealError::Forged)?;
    let enc = <Kem as hpke::Kem>::EncappedKey::from_bytes(enc).map_err(|_| SealError::Forged)?;
    hpke::single_shot_open::<ChaCha20Poly1305, HkdfSha256, Kem>(
        &OpModeR::Base,
        &key.secret,
        &enc,
        info,
        ciphertext,
        &[],
    )
    .map_err(|_| SealError::Forged)
}

/// Seals `message` for the receiver whose mailbox key is `to`, padded to
/// the smallest held size that fits.
pub fn seal_letter(to: MailboxPublicKey, message: &[u8]) -> Result<Vec<u8>, SealError> {
    let bucket = HELD_BUCKETS
        .into_iter()
        .find(|b| message.len() <= max_letter_in(*b))
        .ok_or(SealError::TooLong)?;
    let mut plain = vec![0u8; bucket - SEAL_LEN];
    plain[..LENGTH_LEN].copy_from_slice(&(message.len() as u32).to_be_bytes());
    plain[LENGTH_LEN..LENGTH_LEN + message.len()].copy_from_slice(message);
    seal(to, LETTER_INFO, &plain)
}

/// Opens a letter sealed to this phone. Padding that isn't all zeros is
/// refused, so a letter has one form.
pub fn open_letter(key: &MailboxSecretKey, letter: &[u8]) -> Result<Vec<u8>, SealError> {
    let plain = open(key, LETTER_INFO, letter)?;
    let (len, rest) = plain
        .split_first_chunk::<LENGTH_LEN>()
        .ok_or(SealError::Forged)?;
    let len = u32::from_be_bytes(*len) as usize;
    if len > rest.len() || rest[len..].iter().any(|b| *b != 0) {
        return Err(SealError::Forged);
    }
    Ok(rest[..len].to_vec())
}

/// What a deposit holds, as its holder sees it. Not printable: the receipt
/// key is a secret between the sender and the holder.
#[derive(Clone, PartialEq, Eq)]
pub struct Deposit {
    /// Whose mail it is.
    pub slot: [u8; SLOT_LEN],
    /// What the holder makes its receipt with.
    pub receipt_key: [u8; RECEIPT_KEY_LEN],
    /// The letter to keep.
    pub letter: Vec<u8>,
}

/// Wraps `letter` for `slot` so only the holder whose mailbox key is
/// `holder` sees whose it is. `receipt_key` must be random and new.
pub fn seal_deposit(
    holder: MailboxPublicKey,
    slot: &[u8; SLOT_LEN],
    receipt_key: &[u8; RECEIPT_KEY_LEN],
    letter: &[u8],
) -> Result<Vec<u8>, SealError> {
    let mut plain = slot.to_vec();
    plain.extend_from_slice(receipt_key);
    plain.extend_from_slice(letter);
    seal(holder, DEPOSIT_INFO, &plain)
}

/// Opens a deposit made to this phone.
pub fn open_deposit(key: &MailboxSecretKey, deposit: &[u8]) -> Result<Deposit, SealError> {
    let plain = open(key, DEPOSIT_INFO, deposit)?;
    let (slot, rest) = plain.split_first_chunk().ok_or(SealError::Forged)?;
    let (receipt_key, letter) = rest.split_first_chunk().ok_or(SealError::Forged)?;
    Ok(Deposit {
        slot: *slot,
        receipt_key: *receipt_key,
        letter: letter.to_vec(),
    })
}

/// The largest deposit a holder or go-between takes: a full letter, its
/// slot, the receipt key and the outer seal.
pub const MAX_DEPOSIT: usize =
    HELD_BUCKETS[HELD_BUCKETS.len() - 1] + SLOT_LEN + RECEIPT_KEY_LEN + SEAL_LEN;
