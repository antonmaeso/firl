//! The two sides of the handshake, as state machines.
//!
//! ```text
//! initiator                                   responder
//!   Hello { its touch, to: responder's commitment } →
//!                                   ← Commit { responder's commitment }
//!   Noise 1: e                      →          (e must match its touch)
//!                    ← Noise 2: e, ee, s, es, [card]  (e must match the commitment)
//!   Noise 3: s, se, [card]          →
//!                                   ← Shown
//! ```

use crate::card::{Attestation, Card};
use crate::channel::Channel;
use crate::emoji;
use crate::touch::{commit, Offer, Touch};
use crate::wire::Msg;
use crate::{fresh_mine, fresh_theirs, MeetError};
use firl_protocol::records::CertBody;
use firl_protocol::{decode_canonical, encode, ProtocolVersion};
use firl_types::PublicKey;
use snow::params::{CipherChoice, DHChoice, HashChoice, NoiseParams};
use snow::resolvers::{CryptoResolver, DefaultResolver};
use snow::types::{Cipher, Dh, Hash, Random};
use snow::{Builder, HandshakeState};
use zeroize::Zeroizing;

/// The Noise protocol: XX, X25519, ChaCha20-Poly1305, SHA-256.
pub const NOISE_PARAMS: &str = "Noise_XX_25519_ChaChaPoly_SHA256";

/// Largest Noise message.
const NOISE_MAX: usize = 65535;

/// Hands Noise the one-time key drawn for the touch, instead of letting it
/// draw one: that key is what the touch committed to. It gives out those
/// 32 bytes once, and nothing else.
struct Committed(Zeroizing<[u8; 32]>);

struct Once(Option<Zeroizing<[u8; 32]>>);

impl Random for Once {
    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), snow::Error> {
        match self.0.take() {
            Some(e) if dest.len() == 32 => {
                dest.copy_from_slice(&e[..]);
                Ok(())
            }
            _ => Err(snow::Error::Rng),
        }
    }
}

impl CryptoResolver for Committed {
    fn resolve_rng(&self) -> Option<Box<dyn Random>> {
        Some(Box::new(Once(Some(self.0.clone()))))
    }
    fn resolve_dh(&self, choice: &DHChoice) -> Option<Box<dyn Dh>> {
        DefaultResolver.resolve_dh(choice)
    }
    fn resolve_hash(&self, choice: &HashChoice) -> Option<Box<dyn Hash>> {
        DefaultResolver.resolve_hash(choice)
    }
    fn resolve_cipher(&self, choice: &CipherChoice) -> Option<Box<dyn Cipher>> {
        DefaultResolver.resolve_cipher(choice)
    }
}

/// Hash of both touches, the initiator's first: in the prologue and the emoji.
fn touches_hash(initiator: &Touch, responder: &Touch) -> [u8; 32] {
    let a = encode(initiator);
    let len = (a.len() as u32).to_be_bytes();
    firl_crypto::hash(&[b"firl/meet/touches/1", &len, &a, &encode(responder)])
}

fn noise(offer: &Offer, touches: &[u8; 32], initiator: bool) -> Result<HandshakeState, MeetError> {
    let params: NoiseParams = NOISE_PARAMS.parse().map_err(|_| MeetError::Broken)?;
    let mut prologue = b"firl/meet/1".to_vec();
    prologue.extend_from_slice(touches);
    let b = Builder::with_resolver(params, Box::new(Committed(offer.e_secret.clone())))
        .local_private_key(&offer.s_secret[..])
        .and_then(|b| b.prologue(&prologue))
        .map_err(|_| MeetError::Broken)?;
    if initiator {
        b.build_initiator()
    } else {
        b.build_responder()
    }
    .map_err(|_| MeetError::Broken)
}

fn write(hs: &mut HandshakeState, payload: &[u8]) -> Result<Vec<u8>, MeetError> {
    let mut buf = vec![0u8; NOISE_MAX];
    let n = hs
        .write_message(payload, &mut buf)
        .map_err(|_| MeetError::Broken)?;
    buf.truncate(n);
    Ok(buf)
}

fn read(hs: &mut HandshakeState, msg: &[u8]) -> Result<Vec<u8>, MeetError> {
    let mut buf = vec![0u8; NOISE_MAX];
    let n = hs
        .read_message(msg, &mut buf)
        .map_err(|_| MeetError::Broken)?;
    buf.truncate(n);
    Ok(buf)
}

/// The first 32 bytes of a Noise message: the sender's one-time key.
fn first_key(bytes: &[u8]) -> Result<[u8; 32], MeetError> {
    bytes
        .get(..32)
        .and_then(|k| k.try_into().ok())
        .ok_or(MeetError::Malformed)
}

fn noise_msg<'m>(msg: &'m Msg, session: &[u8; 32]) -> Result<&'m [u8], MeetError> {
    match msg {
        Msg::Noise { session: s, bytes } if s == session => Ok(bytes),
        Msg::Noise { .. } => Err(MeetError::NotThisMeeting),
        _ => Err(MeetError::OutOfTurn),
    }
}

fn their_card(
    payload: &[u8],
    endpoint: &[u8; 32],
    attestation: Attestation,
) -> Result<(Card, PublicKey), MeetError> {
    let card: Card = decode_canonical(payload).map_err(|_| MeetError::Malformed)?;
    let key = card.check(endpoint, attestation)?;
    Ok((card, key))
}

/// A finished handshake: who the other phone is, the emoji to show, and
/// the channel to confirm over.
pub struct Met {
    /// The other phone's identity key (its card checked out).
    pub their_key: PublicKey,
    /// The other phone's card.
    pub card: Card,
    /// The other phone's touch.
    pub their_touch: Touch,
    /// Indices into [`emoji::TABLE`]: the same on both phones unless
    /// someone is in the middle.
    pub emoji: [u8; emoji::COUNT],
    /// Encrypted channel to the other phone.
    pub channel: Channel,
    /// Did this phone dial?
    pub initiator: bool,
    /// The later of the two touches' times.
    pub met_at: u64,
    handshake_hash: [u8; 32],
}

impl std::fmt::Debug for Met {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Met(..)")
    }
}

impl Met {
    #[allow(clippy::too_many_arguments)]
    fn new(
        their_key: PublicKey,
        card: Card,
        mine: &Touch,
        their_touch: Touch,
        emoji: [u8; emoji::COUNT],
        hs: HandshakeState,
        session: [u8; 32],
        initiator: bool,
    ) -> Result<Met, MeetError> {
        let handshake_hash: [u8; 32] = hs
            .get_handshake_hash()
            .try_into()
            .map_err(|_| MeetError::Broken)?;
        let keys = hs
            .into_stateless_transport_mode()
            .map_err(|_| MeetError::Broken)?;
        Ok(Met {
            their_key,
            card,
            met_at: mine.created_at.max(their_touch.created_at),
            their_touch,
            emoji,
            channel: Channel::new(keys, session),
            initiator,
            handshake_hash,
        })
    }

    /// The MetCert body both sign (keys in order). Its nonces come from
    /// the handshake hash, so the signatures belong to this handshake.
    pub fn cert_body(&self, me: PublicKey) -> CertBody {
        let nonce = |k: &PublicKey| -> [u8; 16] {
            let h = firl_crypto::hash(&[b"firl/meet/nonce/1", &self.handshake_hash, k.as_bytes()]);
            h[..16].try_into().expect("16 of 32 bytes")
        };
        let (a, b) = if me < self.their_key {
            (me, self.their_key)
        } else {
            (self.their_key, me)
        };
        CertBody {
            version: ProtocolVersion::CURRENT,
            a,
            b,
            nonce_a: nonce(&a),
            nonce_b: nonce(&b),
            met_at: self.met_at,
        }
    }
}

enum IStage {
    Hello,
    Noise1(Box<HandshakeState>),
    Done,
}

/// The phone that dials.
pub struct Initiator {
    offer: Offer,
    theirs: Touch,
    touches: [u8; 32],
    stage: IStage,
}

impl Initiator {
    /// Starts dialing the phone whose touch is `theirs`: the `Hello` to
    /// send to its endpoint. Both touches must be fresh.
    pub fn start(offer: Offer, theirs: Touch, now: u64) -> Result<(Initiator, Msg), MeetError> {
        theirs.check()?;
        if theirs.commitment == offer.touch.commitment {
            return Err(MeetError::Own);
        }
        if !fresh_mine(offer.touch.created_at, now) || !fresh_theirs(theirs.created_at, now) {
            return Err(MeetError::Expired);
        }
        let hello = Msg::Hello {
            touch: offer.touch.clone(),
            to: Some(theirs.commitment),
        };
        let touches = touches_hash(&offer.touch, &theirs);
        let me = Initiator {
            offer,
            theirs,
            touches,
            stage: IStage::Hello,
        };
        Ok((me, hello))
    }

    /// The responder's `Commit`: must be the commitment its touch carried.
    /// Returns Noise message 1 (this phone's one-time key).
    pub fn on_commit(&mut self, msg: &Msg, now: u64) -> Result<Msg, MeetError> {
        let IStage::Hello = self.stage else {
            return Err(MeetError::OutOfTurn);
        };
        self.stage = IStage::Done;
        let Msg::Commit { commitment } = msg else {
            return Err(MeetError::OutOfTurn);
        };
        if *commitment != self.theirs.commitment {
            return Err(MeetError::WrongCommitment);
        }
        if !fresh_mine(self.offer.touch.created_at, now) {
            return Err(MeetError::Expired);
        }
        let mut hs = noise(&self.offer, &self.touches, true)?;
        let bytes = write(&mut hs, &[])?;
        if first_key(&bytes)? != self.offer.e_public {
            return Err(MeetError::Broken);
        }
        self.stage = IStage::Noise1(Box::new(hs));
        Ok(Msg::Noise {
            session: self.theirs.commitment,
            bytes,
        })
    }

    /// Noise message 2: checks the responder's key against its commitment
    /// and its card, then returns Noise message 3 (with `card`) and the
    /// finished handshake.
    pub fn on_noise2(
        &mut self,
        msg: &Msg,
        card: &Card,
        attestation: Attestation,
    ) -> Result<(Msg, Met), MeetError> {
        // Out of turn changes nothing; any other failure ends the meeting.
        if !matches!(self.stage, IStage::Noise1(_)) {
            return Err(MeetError::OutOfTurn);
        }
        let IStage::Noise1(mut hs) = std::mem::replace(&mut self.stage, IStage::Done) else {
            return Err(MeetError::OutOfTurn);
        };
        let session = self.theirs.commitment;
        let bytes = noise_msg(msg, &session)?;
        let e_responder = first_key(bytes)?;
        if commit(&e_responder) != self.theirs.commitment {
            return Err(MeetError::GroundKey);
        }
        let payload = read(&mut hs, bytes)?;
        let (their_card, their_key) = their_card(&payload, &self.theirs.endpoint, attestation)?;
        let msg3 = write(&mut hs, &encode(card))?;
        let emoji = emoji::derive(&self.touches, &self.offer.e_public, &e_responder);
        let met = Met::new(
            their_key,
            their_card,
            &self.offer.touch,
            self.theirs.clone(),
            emoji,
            *hs,
            session,
            true,
        )?;
        Ok((
            Msg::Noise {
                session,
                bytes: msg3,
            },
            met,
        ))
    }
}

enum RStage {
    Waiting,
    Committed {
        theirs: Touch,
    },
    Noise2 {
        theirs: Touch,
        hs: Box<HandshakeState>,
        e_initiator: [u8; 32],
    },
    Done,
}

/// The phone that is dialed.
pub struct Responder {
    offer: Offer,
    expected: Option<Touch>,
    stage: RStage,
}

impl Responder {
    /// Waits with `offer` for a `Hello`. `expected`: the initiator's touch,
    /// if the touch already delivered it; then only that phone is answered.
    pub fn new(offer: Offer, expected: Option<Touch>) -> Responder {
        Responder {
            offer,
            expected,
            stage: RStage::Waiting,
        }
    }

    /// This phone's touch.
    pub fn touch(&self) -> &Touch {
        &self.offer.touch
    }

    /// Has a `Hello` been taken? Then no other is.
    pub fn taken(&self) -> bool {
        !matches!(self.stage, RStage::Waiting)
    }

    /// The endpoint of the phone whose `Hello` was taken.
    pub fn caller(&self) -> Option<[u8; 32]> {
        match &self.stage {
            RStage::Committed { theirs } | RStage::Noise2 { theirs, .. } => Some(theirs.endpoint),
            RStage::Waiting | RStage::Done => None,
        }
    }

    /// The offer back, while no `Hello` was taken.
    pub fn into_offer(self) -> Option<(Offer, Option<Touch>)> {
        match self.stage {
            RStage::Waiting => Some((self.offer, self.expected)),
            _ => None,
        }
    }

    /// A `Hello` from the endpoint `caller` (as the connection
    /// authenticated it). Returns this phone's `Commit`. A `Hello` that
    /// isn't for this touch changes nothing, so a stranger can't use the
    /// touch up.
    pub fn on_hello(&mut self, msg: &Msg, caller: &[u8; 32], now: u64) -> Result<Msg, MeetError> {
        let RStage::Waiting = self.stage else {
            return Err(MeetError::NotThisMeeting);
        };
        let Msg::Hello { touch, to } = msg else {
            return Err(MeetError::OutOfTurn);
        };
        touch.check()?;
        let mine = &self.offer.touch;
        // Only someone given this touch knows its commitment.
        if *to != Some(mine.commitment) {
            return Err(MeetError::NotThisMeeting);
        }
        if touch.commitment == mine.commitment {
            return Err(MeetError::Own);
        }
        if self.expected.as_ref().is_some_and(|e| e != touch) {
            return Err(MeetError::NotThisMeeting);
        }
        if &touch.endpoint != caller {
            return Err(MeetError::WrongEndpoint);
        }
        if !fresh_mine(mine.created_at, now) || !fresh_theirs(touch.created_at, now) {
            return Err(MeetError::Expired);
        }
        self.stage = RStage::Committed {
            theirs: touch.clone(),
        };
        Ok(Msg::Commit {
            commitment: mine.commitment,
        })
    }

    /// Noise message 1: the initiator's one-time key, which must be the one
    /// its touch committed to. Returns Noise message 2 (with `card`).
    pub fn on_noise1(&mut self, msg: &Msg, card: &Card, now: u64) -> Result<Msg, MeetError> {
        if !matches!(self.stage, RStage::Committed { .. }) {
            return Err(MeetError::OutOfTurn);
        }
        let RStage::Committed { theirs } = std::mem::replace(&mut self.stage, RStage::Done) else {
            return Err(MeetError::OutOfTurn);
        };
        let session = self.offer.touch.commitment;
        let bytes = noise_msg(msg, &session)?;
        let e_initiator = first_key(bytes)?;
        if bytes.len() != 32 {
            return Err(MeetError::Malformed);
        }
        if commit(&e_initiator) != theirs.commitment {
            return Err(MeetError::GroundKey);
        }
        if !fresh_mine(self.offer.touch.created_at, now) {
            return Err(MeetError::Expired);
        }
        let touches = touches_hash(&theirs, &self.offer.touch);
        let mut hs = noise(&self.offer, &touches, false)?;
        read(&mut hs, bytes)?;
        let msg2 = write(&mut hs, &encode(card))?;
        if first_key(&msg2)? != self.offer.e_public {
            return Err(MeetError::Broken);
        }
        self.stage = RStage::Noise2 {
            theirs,
            hs: Box::new(hs),
            e_initiator,
        };
        Ok(Msg::Noise {
            session,
            bytes: msg2,
        })
    }

    /// Noise message 3: the initiator's card. Returns `Shown` and the
    /// finished handshake.
    pub fn on_noise3(
        &mut self,
        msg: &Msg,
        attestation: Attestation,
    ) -> Result<(Msg, Met), MeetError> {
        if !matches!(self.stage, RStage::Noise2 { .. }) {
            return Err(MeetError::OutOfTurn);
        }
        let RStage::Noise2 {
            theirs,
            mut hs,
            e_initiator,
        } = std::mem::replace(&mut self.stage, RStage::Done)
        else {
            return Err(MeetError::OutOfTurn);
        };
        let session = self.offer.touch.commitment;
        let bytes = noise_msg(msg, &session)?;
        let payload = read(&mut hs, bytes)?;
        let (their_card, their_key) = their_card(&payload, &theirs.endpoint, attestation)?;
        let touches = touches_hash(&theirs, &self.offer.touch);
        let emoji = emoji::derive(&touches, &e_initiator, &self.offer.e_public);
        let met = Met::new(
            their_key,
            their_card,
            &self.offer.touch,
            theirs,
            emoji,
            *hs,
            session,
            false,
        )?;
        Ok((Msg::Shown, met))
    }
}

#[cfg(test)]
#[path = "handshake_tests.rs"]
mod tests;
