//! # firl-wake
//!
//! Sealed wake-up tokens (ADR 0046). A phone's push address (a UnifiedPush
//! endpoint or an FCM registration token) is sealed to the wake-up server's
//! public key with HPKE (RFC 9180, base mode, X25519 + HKDF-SHA256 +
//! ChaCha20-Poly1305). Contacts carry the sealed token and hand it to the
//! server when the phone can't be reached; only the server can open it,
//! and only in memory.
//!
//! Layout of a token (always [`TOKEN_LEN`] bytes, whatever it holds):
//!
//! ```text
//! "FW" ‖ version (1) ‖ key id (4) ‖ HPKE encapsulated key (32) ‖ ciphertext (512 + 16)
//! ```
//!
//! The header (magic, version, key id) is the HPKE associated data, so it
//! can't be changed without the server noticing. The plaintext is
//! `kind (1) ‖ length (2, big-endian) ‖ address ‖ zeros`, padded to
//! [`PLAIN_LEN`] so every token has the same size: the server's operator and
//! the network can't tell a UnifiedPush token from an FCM one by its length.
//!
//! Not consensus-critical: only phones and the wake-up server read it, and
//! nothing in a group depends on it.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use hpke::aead::ChaCha20Poly1305;
use hpke::kdf::HkdfSha256;
use hpke::kem::X25519HkdfSha256;
use hpke::{Deserializable, Kem as _, OpModeR, OpModeS, Serializable};

type Kem = X25519HkdfSha256;

/// The first bytes of every token.
pub const MAGIC: [u8; 2] = *b"FW";
/// Version of the token format.
pub const VERSION: u8 = 1;
/// Size of the sealed plaintext (the address and its padding).
pub const PLAIN_LEN: usize = 512;
/// The longest address a token can hold.
pub const MAX_ADDRESS: usize = PLAIN_LEN - 3;
const HEADER_LEN: usize = 2 + 1 + 4;
const ENC_LEN: usize = 32;
const TAG_LEN: usize = 16;
/// Size of every sealed token.
pub const TOKEN_LEN: usize = HEADER_LEN + ENC_LEN + PLAIN_LEN + TAG_LEN;
/// HPKE `info`: binds the key to this use only.
const INFO: &[u8] = b"firl/wake-token/1";

const KIND_UNIFIED_PUSH: u8 = 1;
const KIND_FCM: u8 = 2;
// 3 is kept for APNs (iPhone, Phase 9).

/// Where a phone can be woken. Never printed: `Debug` shows only the kind.
#[derive(Clone, PartialEq, Eq)]
pub enum PushAddress {
    /// A UnifiedPush endpoint (an `https://` URL; `http://` only for a
    /// local test server, which the wake-up server refuses unless told).
    UnifiedPush(String),
    /// A Firebase Cloud Messaging registration token.
    Fcm(String),
}

impl std::fmt::Debug for PushAddress {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PushAddress::UnifiedPush(_) => f.write_str("UnifiedPush(..)"),
            PushAddress::Fcm(_) => f.write_str("Fcm(..)"),
        }
    }
}

/// Why an address can't be sealed, or a token can't be opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenError {
    /// Not a token: wrong size, magic or version.
    Malformed,
    /// Sealed to a key this server doesn't have (an old, retired one).
    UnknownKey,
    /// Doesn't decrypt: changed, made up, or sealed to another key.
    Forged,
    /// The address isn't acceptable (empty, too long, bad characters).
    BadAddress,
}

impl std::fmt::Display for TokenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            TokenError::Malformed => "not a wake-up token",
            TokenError::UnknownKey => "sealed to an unknown server key",
            TokenError::Forged => "the token doesn't open",
            TokenError::BadAddress => "not an acceptable push address",
        })
    }
}

impl std::error::Error for TokenError {}

impl PushAddress {
    fn kind(&self) -> u8 {
        match self {
            PushAddress::UnifiedPush(_) => KIND_UNIFIED_PUSH,
            PushAddress::Fcm(_) => KIND_FCM,
        }
    }

    fn text(&self) -> &str {
        match self {
            PushAddress::UnifiedPush(s) | PushAddress::Fcm(s) => s,
        }
    }

    /// Checks the address: not empty, at most [`MAX_ADDRESS`] bytes, and
    /// only characters it can hold (a URL starting with `https://` or
    /// `http://` for UnifiedPush; letters, digits, `-`, `_`, `:` for FCM).
    pub fn check(&self) -> Result<(), TokenError> {
        let text = self.text();
        if text.is_empty() || text.len() > MAX_ADDRESS {
            return Err(TokenError::BadAddress);
        }
        let ok = match self {
            PushAddress::UnifiedPush(url) => {
                (url.starts_with("https://") || url.starts_with("http://"))
                    && url.bytes().all(|b| b.is_ascii_graphic())
            }
            PushAddress::Fcm(token) => token
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b':')),
        };
        if ok {
            Ok(())
        } else {
            Err(TokenError::BadAddress)
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex32(text: &str) -> Option<[u8; 32]> {
    let text = text.trim();
    if text.len() != 64 || !text.is_ascii() {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(&text[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(out)
}

/// The wake-up server's public key, which phones seal their address to.
/// Written as 64 hex digits.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ServerPublicKey([u8; 32]);

impl ServerPublicKey {
    /// From its 32 bytes (refuses bytes that aren't an X25519 key).
    pub fn from_bytes(bytes: [u8; 32]) -> Result<Self, TokenError> {
        <Kem as hpke::Kem>::PublicKey::from_bytes(&bytes).map_err(|_| TokenError::Malformed)?;
        Ok(ServerPublicKey(bytes))
    }

    /// From 64 hex digits (surrounding white space ignored).
    pub fn from_hex(text: &str) -> Result<Self, TokenError> {
        Self::from_bytes(unhex32(text).ok_or(TokenError::Malformed)?)
    }

    /// Its 32 bytes.
    pub fn to_bytes(self) -> [u8; 32] {
        self.0
    }

    /// As 64 hex digits.
    pub fn to_hex(self) -> String {
        hex(&self.0)
    }

    /// The key id in a token's header: the key's first 4 bytes. It only
    /// picks which key to try; the HPKE open decides.
    pub fn id(self) -> [u8; 4] {
        [self.0[0], self.0[1], self.0[2], self.0[3]]
    }
}

impl std::fmt::Debug for ServerPublicKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ServerPublicKey({})", self.to_hex())
    }
}

/// The wake-up server's secret key. Never printed.
#[derive(Clone)]
pub struct ServerSecretKey {
    secret: <Kem as hpke::Kem>::PrivateKey,
    public: ServerPublicKey,
}

impl ServerSecretKey {
    /// A new random key (from the system's random source).
    pub fn generate() -> Self {
        let (secret, public) = Kem::gen_keypair();
        let public = ServerPublicKey(public.to_bytes().into());
        ServerSecretKey { secret, public }
    }

    /// From its 32 bytes.
    pub fn from_bytes(bytes: &[u8; 32]) -> Result<Self, TokenError> {
        let secret =
            <Kem as hpke::Kem>::PrivateKey::from_bytes(bytes).map_err(|_| TokenError::Malformed)?;
        let public = Kem::sk_to_pk(&secret);
        Ok(ServerSecretKey {
            secret,
            public: ServerPublicKey(public.to_bytes().into()),
        })
    }

    /// From 64 hex digits (the key file's content).
    pub fn from_hex(text: &str) -> Result<Self, TokenError> {
        Self::from_bytes(&unhex32(text).ok_or(TokenError::Malformed)?)
    }

    /// As 64 hex digits, for the key file. Never print or log it.
    pub fn to_hex(&self) -> String {
        hex(&self.secret.to_bytes())
    }

    /// The matching public key.
    pub fn public(&self) -> ServerPublicKey {
        self.public
    }
}

impl std::fmt::Debug for ServerSecretKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ServerSecretKey(for {:?})", self.public)
    }
}

fn header(key: ServerPublicKey) -> [u8; HEADER_LEN] {
    let id = key.id();
    [MAGIC[0], MAGIC[1], VERSION, id[0], id[1], id[2], id[3]]
}

/// Seals `address` to the server's key. Each call gives a different token
/// (a fresh HPKE key), so a phone hands each contact its own: two contacts
/// can't tell from their tokens that they wake the same phone.
pub fn seal(address: &PushAddress, server: ServerPublicKey) -> Result<Vec<u8>, TokenError> {
    address.check()?;
    let text = address.text().as_bytes();
    let mut plain = vec![0u8; PLAIN_LEN];
    plain[0] = address.kind();
    plain[1..3].copy_from_slice(&(text.len() as u16).to_be_bytes());
    plain[3..3 + text.len()].copy_from_slice(text);
    let aad = header(server);
    let pk =
        <Kem as hpke::Kem>::PublicKey::from_bytes(&server.0).map_err(|_| TokenError::Malformed)?;
    let (enc, ciphertext) = hpke::single_shot_seal::<ChaCha20Poly1305, HkdfSha256, Kem>(
        &OpModeS::Base,
        &pk,
        INFO,
        &plain,
        &aad,
    )
    .map_err(|_| TokenError::Malformed)?;
    let mut token = Vec::with_capacity(TOKEN_LEN);
    token.extend_from_slice(&aad);
    token.extend_from_slice(&enc.to_bytes());
    token.extend_from_slice(&ciphertext);
    debug_assert_eq!(token.len(), TOKEN_LEN);
    Ok(token)
}

/// Checks that `token` has a token's shape (size, magic, version), without
/// opening it: what a phone checks before keeping a contact's token.
pub fn check_shape(token: &[u8]) -> Result<(), TokenError> {
    if token.len() != TOKEN_LEN || token[..2] != MAGIC || token[2] != VERSION {
        return Err(TokenError::Malformed);
    }
    Ok(())
}

/// Opens `token` with whichever of `keys` it names (the current key and,
/// while it is being retired, the previous one).
pub fn open(token: &[u8], keys: &[ServerSecretKey]) -> Result<PushAddress, TokenError> {
    check_shape(token)?;
    let (aad, rest) = token.split_at(HEADER_LEN);
    let (enc, ciphertext) = rest.split_at(ENC_LEN);
    let key = keys
        .iter()
        .find(|k| k.public.id() == aad[3..7])
        .ok_or(TokenError::UnknownKey)?;
    let enc = <Kem as hpke::Kem>::EncappedKey::from_bytes(enc).map_err(|_| TokenError::Forged)?;
    let plain = hpke::single_shot_open::<ChaCha20Poly1305, HkdfSha256, Kem>(
        &OpModeR::Base,
        &key.secret,
        &enc,
        INFO,
        ciphertext,
        aad,
    )
    .map_err(|_| TokenError::Forged)?;
    // Only one way to write each address: anything else was made by hand.
    let len = usize::from(u16::from_be_bytes([plain[1], plain[2]]));
    if len > MAX_ADDRESS || plain[3 + len..].iter().any(|b| *b != 0) {
        return Err(TokenError::BadAddress);
    }
    let text = std::str::from_utf8(&plain[3..3 + len])
        .map_err(|_| TokenError::BadAddress)?
        .to_owned();
    let address = match plain[0] {
        KIND_UNIFIED_PUSH => PushAddress::UnifiedPush(text),
        KIND_FCM => PushAddress::Fcm(text),
        _ => return Err(TokenError::BadAddress),
    };
    address.check()?;
    Ok(address)
}

#[cfg(test)]
mod tests;
