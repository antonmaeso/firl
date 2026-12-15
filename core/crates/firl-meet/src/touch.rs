//! What a touch carries, and the one-time keys behind it.

use crate::{MeetError, MEET_VERSION};
use firl_protocol::{decode_canonical, encode};
use serde::{Deserialize, Serialize};
use snow::params::DHChoice;
use snow::resolvers::{CryptoResolver, DefaultResolver};
use zeroize::Zeroizing;

/// Longest relay URL a touch may name.
const MAX_RELAY: usize = 256;

/// Longest touch this build reads, in bytes.
pub const MAX_TOUCH: usize = 512;

/// What one phone gives the other in a touch (ADR 0045). Nothing in it is
/// signed or secret: a commitment to a one-time key, where to reach the
/// phone, and when it was made.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Touch {
    /// Format version ([`MEET_VERSION`]).
    pub version: u8,
    /// Hash of this phone's one-time Noise key ([`commit`]).
    pub commitment: [u8; 32],
    /// The phone's iroh endpoint id, to dial.
    pub endpoint: [u8; 32],
    /// The relay the endpoint is reachable through, if any.
    pub relay: Option<String>,
    /// When the touch was made (unix seconds, the maker's clock).
    pub created_at: u64,
}

// The commitment and endpoint stand for this phone at a meeting: kept out
// of logs.
impl std::fmt::Debug for Touch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Touch(made at {})", self.created_at)
    }
}

impl Touch {
    /// The bytes to give away.
    pub fn to_bytes(&self) -> Vec<u8> {
        encode(self)
    }

    /// Reads a touch from another phone (canonical bytes, known version).
    pub fn from_bytes(bytes: &[u8]) -> Result<Touch, MeetError> {
        if bytes.len() > MAX_TOUCH {
            return Err(MeetError::Malformed);
        }
        let touch: Touch = decode_canonical(bytes).map_err(|_| MeetError::Malformed)?;
        touch.check()?;
        Ok(touch)
    }

    pub(crate) fn check(&self) -> Result<(), MeetError> {
        if self.version != MEET_VERSION {
            return Err(MeetError::Version);
        }
        if self.relay.as_ref().is_some_and(|r| r.len() > MAX_RELAY) {
            return Err(MeetError::Malformed);
        }
        Ok(())
    }
}

/// The commitment to a one-time Noise key: what the touch carries.
pub fn commit(e_public: &[u8; 32]) -> [u8; 32] {
    firl_crypto::hash(&[b"firl/meet/commit/1", e_public])
}

/// This phone's side of one meeting: its touch and the one-time secrets
/// behind it. Used once; the secrets are wiped when it is dropped.
pub struct Offer {
    pub(crate) touch: Touch,
    pub(crate) e_secret: Zeroizing<[u8; 32]>,
    pub(crate) e_public: [u8; 32],
    pub(crate) s_secret: Zeroizing<[u8; 32]>,
}

impl std::fmt::Debug for Offer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Offer({:?})", self.touch)
    }
}

/// The X25519 public key of `secret`, as Noise computes it.
pub(crate) fn x25519_public(secret: &[u8; 32]) -> [u8; 32] {
    let mut dh = DefaultResolver
        .resolve_dh(&DHChoice::Curve25519)
        .expect("Curve25519 is built in");
    dh.set(secret);
    let mut out = [0u8; 32];
    out.copy_from_slice(dh.pubkey());
    out
}

impl Offer {
    /// A new offer. `random`: 64 fresh random bytes (the one-time Noise key,
    /// then the one-time static key). `endpoint`/`relay`: where to reach
    /// this phone.
    pub fn new(endpoint: [u8; 32], relay: Option<String>, now: u64, random: [u8; 64]) -> Offer {
        let random = Zeroizing::new(random);
        let mut e = Zeroizing::new([0u8; 32]);
        let mut s = Zeroizing::new([0u8; 32]);
        e.copy_from_slice(&random[..32]);
        s.copy_from_slice(&random[32..]);
        let e_public = x25519_public(&e);
        Offer {
            touch: Touch {
                version: MEET_VERSION,
                commitment: commit(&e_public),
                endpoint,
                relay,
                created_at: now,
            },
            e_secret: e,
            e_public,
            s_secret: s,
        }
    }

    /// The touch to give away.
    pub fn touch(&self) -> &Touch {
        &self.touch
    }
}

/// Which side a phone takes once both touches are known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Dials the other phone and starts the handshake.
    Initiator,
    /// Waits for the other phone's `Hello`.
    Responder,
}

/// Who dials, after a touch both ways: the phone with the smaller
/// commitment. Refuses this phone's own touch.
pub fn role(mine: &Touch, theirs: &Touch) -> Result<Role, MeetError> {
    match mine.commitment.cmp(&theirs.commitment) {
        std::cmp::Ordering::Less => Ok(Role::Initiator),
        std::cmp::Ordering::Greater => Ok(Role::Responder),
        std::cmp::Ordering::Equal => Err(MeetError::Own),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offer(seed: u8) -> Offer {
        Offer::new(
            [seed; 32],
            Some("https://relay.example/".into()),
            100,
            [seed; 64],
        )
    }

    #[test]
    fn a_touch_reads_back_and_is_small() {
        let o = offer(1);
        let bytes = o.touch().to_bytes();
        assert!(bytes.len() < 150, "{}", bytes.len());
        assert_eq!(Touch::from_bytes(&bytes).unwrap(), *o.touch());
    }

    #[test]
    fn a_touch_commits_to_the_one_time_key() {
        let mut random = [2u8; 64];
        random[40] = 3;
        let o = Offer::new([2; 32], None, 100, random);
        assert_eq!(o.touch().commitment, commit(&o.e_public));
        assert_ne!(o.e_public, x25519_public(&o.s_secret));
    }

    #[test]
    fn bad_touches_are_refused() {
        let o = offer(3);
        let mut bytes = o.touch().to_bytes();
        bytes.push(0);
        assert_eq!(Touch::from_bytes(&bytes), Err(MeetError::Malformed));
        let mut t = o.touch().clone();
        t.version = 2;
        assert_eq!(Touch::from_bytes(&t.to_bytes()), Err(MeetError::Version));
        t.version = MEET_VERSION;
        t.relay = Some("x".repeat(MAX_RELAY + 1));
        assert_eq!(Touch::from_bytes(&t.to_bytes()), Err(MeetError::Malformed));
        assert_eq!(Touch::from_bytes(&[0xff; 600]), Err(MeetError::Malformed));
        assert_eq!(Touch::from_bytes(&[]), Err(MeetError::Malformed));
    }

    #[test]
    fn the_smaller_commitment_dials() {
        let (a, b) = (offer(4), offer(5));
        let ra = role(a.touch(), b.touch()).unwrap();
        let rb = role(b.touch(), a.touch()).unwrap();
        assert_ne!(ra, rb);
        assert_eq!(role(a.touch(), a.touch()), Err(MeetError::Own));
    }

    /// 🔒 Debug output holds no commitment, endpoint or secret.
    #[test]
    fn debug_shows_no_keys() {
        let o = offer(6);
        let shown = format!("{o:?}");
        assert_eq!(shown, "Offer(Touch(made at 100))");
    }
}
