//! # firl-types
//!
//! Basic types shared by every firl crate. This crate only holds bytes; it
//! does no cryptography. Checking that a key is a real curve point or that a
//! signature verifies is done by `firl-crypto` (ADR 0019).
//!
//! - [`PublicKey`]: a P-256 identity public key, SEC1 compressed (33 bytes).
//! - [`Signature`]: a P-256 ECDSA signature, raw `r ‖ s` (64 bytes).

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use serde::de::Visitor;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;

/// Length of a [`PublicKey`] in bytes (SEC1 compressed P-256 point).
pub const PUBLIC_KEY_LEN: usize = 33;
/// Length of a [`Signature`] in bytes (raw `r ‖ s`, 32 bytes each).
pub const SIGNATURE_LEN: usize = 64;

/// A P-256 public key in SEC1 compressed form: `0x02` or `0x03`, then the
/// 32-byte big-endian x coordinate.
///
/// Holding a `PublicKey` does **not** mean it is a valid curve point; build
/// one with `firl_crypto::parse_public_key` when the bytes come from outside.
/// Equality and ordering are on the raw bytes, so every phone sorts keys the
/// same way.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PublicKey(pub [u8; PUBLIC_KEY_LEN]);

impl PublicKey {
    /// The raw 33 bytes.
    pub fn as_bytes(&self) -> &[u8; PUBLIC_KEY_LEN] {
        &self.0
    }

    /// Four bytes of the x coordinate as hex, for display. Skips the first
    /// byte, which is only the `02`/`03` sign prefix.
    pub fn short(&self) -> String {
        hex(&self.0[1..5])
    }
}

impl fmt::Debug for PublicKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PublicKey({})", self.short())
    }
}

impl fmt::Display for PublicKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.short())
    }
}

/// A P-256 ECDSA signature over SHA-256 of the message, as raw `r ‖ s`
/// (each 32 bytes, big-endian).
///
/// Verifiers only accept the low-S form (ADR 0019), so every valid signature
/// has exactly one encoding. Holding a `Signature` says nothing about whether
/// it verifies.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Signature(pub [u8; SIGNATURE_LEN]);

impl Signature {
    /// The raw 64 bytes.
    pub fn as_bytes(&self) -> &[u8; SIGNATURE_LEN] {
        &self.0
    }
}

impl fmt::Debug for Signature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Signature({}…)", hex(&self.0[..4]))
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Both types are encoded as a byte string, and decoding refuses any other
/// length. Serde's derive can't handle arrays longer than 32.
macro_rules! bytes_serde {
    ($ty:ident, $len:expr, $what:literal) => {
        impl Serialize for $ty {
            fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.serialize_bytes(&self.0)
            }
        }

        impl<'de> Deserialize<'de> for $ty {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                struct V;
                impl<'de> Visitor<'de> for V {
                    type Value = $ty;
                    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                        write!(f, "{} bytes ({})", $len, $what)
                    }
                    fn visit_bytes<E: serde::de::Error>(self, v: &[u8]) -> Result<$ty, E> {
                        let arr: [u8; $len] = v
                            .try_into()
                            .map_err(|_| E::invalid_length(v.len(), &self))?;
                        Ok($ty(arr))
                    }
                }
                d.deserialize_bytes(V)
            }
        }
    };
}

bytes_serde!(PublicKey, PUBLIC_KEY_LEN, "P-256 compressed public key");
bytes_serde!(Signature, SIGNATURE_LEN, "P-256 r||s signature");

#[cfg(test)]
mod tests {
    use super::*;

    fn key(first: u8) -> PublicKey {
        let mut k = [7u8; PUBLIC_KEY_LEN];
        k[0] = first;
        PublicKey(k)
    }

    #[test]
    fn public_key_round_trips_through_postcard() {
        let k = key(2);
        let bytes = postcard::to_allocvec(&k).unwrap();
        assert_eq!(bytes.len(), 1 + PUBLIC_KEY_LEN, "length prefix + 33 bytes");
        assert_eq!(postcard::from_bytes::<PublicKey>(&bytes).unwrap(), k);
    }

    #[test]
    fn signature_round_trips_through_postcard() {
        let s = Signature([9u8; SIGNATURE_LEN]);
        let bytes = postcard::to_allocvec(&s).unwrap();
        assert_eq!(postcard::from_bytes::<Signature>(&bytes).unwrap(), s);
    }

    #[test]
    fn wrong_length_is_refused() {
        let short = postcard::to_allocvec(&serde_bytes_of(&[1u8; 32])).unwrap();
        assert!(postcard::from_bytes::<PublicKey>(&short).is_err());
        let long = postcard::to_allocvec(&serde_bytes_of(&[1u8; 65])).unwrap();
        assert!(postcard::from_bytes::<Signature>(&long).is_err());
        assert!(postcard::from_bytes::<PublicKey>(&long).is_err());
    }

    #[test]
    fn short_skips_the_sign_prefix() {
        let mut k = [0u8; PUBLIC_KEY_LEN];
        k[0] = 3;
        k[1..5].copy_from_slice(&[0xde, 0xad, 0xbe, 0xef]);
        let k = PublicKey(k);
        assert_eq!(k.short(), "deadbeef");
        assert_eq!(format!("{k:?}"), "PublicKey(deadbeef)");
        assert_eq!(k.to_string(), "deadbeef");
        assert_eq!(k.as_bytes()[0], 3);
    }

    #[test]
    fn ordering_is_bytewise() {
        assert!(key(2) < key(3));
    }

    #[test]
    fn signature_debug_shows_only_a_prefix() {
        let s = Signature([0xab; SIGNATURE_LEN]);
        assert_eq!(format!("{s:?}"), "Signature(abababab…)");
        assert_eq!(s.as_bytes().len(), SIGNATURE_LEN);
    }

    /// A serde byte string of arbitrary length, for building bad inputs.
    fn serde_bytes_of(b: &[u8]) -> impl Serialize + '_ {
        struct B<'a>(&'a [u8]);
        impl Serialize for B<'_> {
            fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.serialize_bytes(self.0)
            }
        }
        B(b)
    }
}
