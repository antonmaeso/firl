//! Meeting with pasted codes (dev builds only; ADR 0033). Stands in for the
//! QR + Bluetooth + Noise handshake of roadmap 2.3.
//!
//! 1. Each phone shows a code ([`Node::meet_code`]): its key, a fresh
//!    nonce, the time, its encryption keys and its endpoint cert.
//! 2. Each pastes the other's ([`Node::scan`]), which returns a
//!    `Packet::Meet` (its MetCert signature) to send to the other's
//!    endpoint.
//! 3. A phone that has scanned the sender's code answers a `Meet` with its
//!    own (see [`Node::handle`]); one that hasn't refuses it. Either way,
//!    whoever scans second completes both sides. Codes expire after
//!    [`QR_LIFETIME_SECS`].
//!
//! With the feature `test-codes` (ADR 0034, never in a release build) a
//! phone can also show a code that lasts an hour. It is labelled, and any
//! other build refuses it.

use crate::names::first_name;
pub use crate::names::short;
use crate::node::{Contact, Node, NodeError, Outgoing};
use crate::persist::Changes;
use firl_protocol::records::{CertBody, DeviceKeys, EndpointCert, MetCert, Packet, RecoveryCert};
use firl_protocol::{decode_canonical, encode, ProtocolVersion};
use firl_types::{PublicKey, Signature};
use serde::{Deserialize, Serialize};

/// How long a code stays valid, in seconds (as for a scanned QR code).
pub const QR_LIFETIME_SECS: u64 = 120;

/// How long a test code stays valid, in seconds (ADR 0034).
#[cfg(feature = "test-codes")]
pub const TEST_CODE_LIFETIME_SECS: u64 = 60 * 60;

/// Marks a test code. It isn't hex, so other builds can't read the code.
#[cfg(feature = "test-codes")]
const TEST_LABEL: &str = "test-";

/// What a meeting code holds.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MeetCode {
    /// Format version of the code.
    pub version: ProtocolVersion,
    /// The shower's identity key.
    pub key: PublicKey,
    /// A one-time nonce.
    pub nonce: [u8; 16],
    /// When the code was made.
    pub created_at: u64,
    /// The shower's encryption keys.
    pub device_keys: DeviceKeys,
    /// The shower's endpoint cert.
    pub cert: EndpointCert,
    /// The shower's recovery cert, if set up: how to find them if they
    /// lose their phone (ADR 0047).
    pub recovery: Option<RecoveryCert>,
}

impl MeetCode {
    /// The code as text to paste (hex).
    pub fn to_text(&self) -> String {
        encode(self).iter().map(|b| format!("{b:02x}")).collect()
    }

    /// Reads a pasted code.
    pub fn from_text(text: &str) -> Option<MeetCode> {
        let t = text.trim();
        if !t.len().is_multiple_of(2) || t.len() > 8192 {
            return None;
        }
        let bytes: Option<Vec<u8>> = (0..t.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(t.get(i..i + 2)?, 16).ok())
            .collect();
        decode_canonical(&bytes?).ok()
    }

    fn valid(&self) -> bool {
        self.version.check().is_ok()
            && self.device_keys.key == self.key
            && self.cert.identity == self.key
            && self.device_keys.verify().is_ok()
            && self.cert.verify().is_ok()
            && self.recovery.as_ref().is_none_or(|r| {
                r.body.key == self.key && r.body.recovery.is_some() && r.verify().is_ok()
            })
    }
}

/// A meeting in progress on this phone.
pub(crate) struct Pending {
    mine: MeetCode,
    /// How long `mine` lasts.
    lifetime: u64,
    /// Their code, and how long it lasts.
    theirs: Option<(MeetCode, u64)>,
}

fn fresh(code: &MeetCode, lifetime: u64, now: u64) -> bool {
    now >= code.created_at && now - code.created_at <= lifetime
}

/// A pasted code without its label, and how long it lasts.
fn read_label(text: &str) -> (&str, u64) {
    #[cfg(feature = "test-codes")]
    if let Some(code) = text.trim().strip_prefix(TEST_LABEL) {
        return (code, TEST_CODE_LIFETIME_SECS);
    }
    (text, QR_LIFETIME_SECS)
}

/// A pasted code that holds together, and how long it lasts.
fn read_code(text: &str) -> Result<(MeetCode, u64), NodeError> {
    let (text, lifetime) = read_label(text);
    let code = MeetCode::from_text(text).ok_or(NodeError::Meet("not a meeting code"))?;
    if !code.valid() {
        return Err(NodeError::Meet("code doesn't check out"));
    }
    Ok((code, lifetime))
}

impl Pending {
    fn body(&self) -> Option<CertBody> {
        let (theirs, _) = self.theirs.as_ref()?;
        let mine = &self.mine;
        let (first, second) = if mine.key < theirs.key {
            (mine, theirs)
        } else {
            (theirs, mine)
        };
        Some(CertBody {
            version: ProtocolVersion::CURRENT,
            a: first.key,
            b: second.key,
            nonce_a: first.nonce,
            nonce_b: second.nonce,
            met_at: mine.created_at.max(theirs.created_at),
        })
    }
}

impl Node {
    /// Starts a meeting: the code to show (set an endpoint first).
    pub fn meet_code(&mut self, now: u64) -> Result<String, NodeError> {
        self.start_meeting(now, QR_LIFETIME_SECS)
    }

    /// Like [`Node::meet_code`], but the code lasts
    /// [`TEST_CODE_LIFETIME_SECS`]. Only builds with `test-codes` accept it.
    #[cfg(feature = "test-codes")]
    pub fn test_meet_code(&mut self, now: u64) -> Result<String, NodeError> {
        let code = self.start_meeting(now, TEST_CODE_LIFETIME_SECS)?;
        Ok(format!("{TEST_LABEL}{code}"))
    }

    fn start_meeting(&mut self, now: u64, lifetime: u64) -> Result<String, NodeError> {
        let cert = self
            .endpoint
            .clone()
            .ok_or(NodeError::Meet("no endpoint yet"))?;
        let mine = MeetCode {
            version: ProtocolVersion::CURRENT,
            key: self.id(),
            nonce: crate::identity::random_bytes(),
            created_at: now,
            device_keys: self.device_keys.clone(),
            cert,
            recovery: self.my_recovery.clone(),
        };
        let text = mine.to_text();
        self.meeting = Some(Pending {
            mine,
            lifetime,
            theirs: None,
        });
        Ok(text)
    }

    /// Whose code this is, to show before taking it (ADR 0037): their key
    /// and the name they'd get. Signs, sends and keeps nothing.
    pub fn whose_code(&self, text: &str, now: u64) -> Result<(PublicKey, String), NodeError> {
        let (theirs, lifetime) = read_code(text)?;
        if theirs.key == self.id() {
            return Err(NodeError::Meet("that's your own code"));
        }
        if !fresh(&theirs, lifetime, now) {
            return Err(NodeError::Meet("code expired"));
        }
        let name = match self.name_of(theirs.key) {
            Some(known) => known.to_string(),
            None => first_name(&theirs.key),
        };
        Ok((theirs.key, name))
    }

    /// Pastes the other phone's code. Returns their endpoint and the packet
    /// to send there; hand the answer to [`Node::meet_answer`].
    pub fn scan(&mut self, text: &str, now: u64) -> Result<(EndpointCert, Packet), NodeError> {
        let (theirs, lifetime) = read_code(text)?;
        let me = self.id();
        let p = self
            .meeting
            .as_mut()
            .ok_or(NodeError::Meet("show your code first"))?;
        if theirs.key == me {
            return Err(NodeError::Meet("that's your own code"));
        }
        if !fresh(&theirs, lifetime, now) || !fresh(&p.mine, p.lifetime, now) {
            return Err(NodeError::Meet("code expired"));
        }
        let cert = theirs.cert.clone();
        p.theirs = Some((theirs, lifetime));
        Ok((cert, self.my_meet_packet()?))
    }

    fn my_meet_packet(&self) -> Result<Packet, NodeError> {
        let p = self.meeting.as_ref().ok_or(NodeError::Meet("no meeting"))?;
        let body = p.body().ok_or(NodeError::Meet("scan their code first"))?;
        let sig = self
            .identity
            .sign(&body.signing_bytes())
            .map_err(|_| NodeError::Meet("the device key didn't sign"))?;
        Ok(Packet::Meet {
            sig,
            device_keys: p.mine.device_keys.clone(),
            cert: p.mine.cert.clone(),
        })
    }

    /// Is `cert` the endpoint of the code being met (dev)?
    pub(crate) fn meeting_with(&self, cert: &EndpointCert) -> bool {
        self.meeting
            .as_ref()
            .and_then(|p| p.theirs.as_ref())
            .is_some_and(|(t, _)| t.cert == *cert)
    }

    /// The other phone's answer to the packet from [`Node::scan`]: a `Meet`
    /// completes the meeting here; `Refused` means they haven't pasted this
    /// phone's code yet (their own scan will complete it). Returns the new
    /// contact, and what to deliver (the pairwise Hello).
    pub fn meet_answer(
        &mut self,
        answer: Packet,
        now: u64,
    ) -> Result<Option<(Contact, Outgoing)>, NodeError> {
        let Packet::Meet {
            sig,
            device_keys,
            cert,
        } = answer
        else {
            return Ok(None);
        };
        let mut out = Outgoing::default();
        let (_, peer) = self.on_meet(sig, device_keys, cert, now, &mut out)?;
        Ok(peer
            .and_then(|p| self.contacts.get(&p).cloned())
            .map(|c| (c, out)))
    }

    /// Receives the other side's `Meet`; answers with this phone's.
    pub(crate) fn on_meet(
        &mut self,
        sig: Signature,
        device_keys: DeviceKeys,
        cert: EndpointCert,
        now: u64,
        out: &mut Outgoing,
    ) -> Result<(Packet, Option<PublicKey>), NodeError> {
        let refused = Ok((Packet::Refused, None));
        let Some(p) = self.meeting.as_ref() else {
            return refused;
        };
        let Some((theirs, lifetime)) = p.theirs.as_ref() else {
            return refused;
        };
        // Both codes: whoever scans last can't stretch this phone's own by
        // calling it a test code (ADR 0034).
        let fresh = fresh(theirs, *lifetime, now) && fresh(&p.mine, p.lifetime, now);
        if theirs.cert != cert || theirs.device_keys != device_keys || !fresh {
            return refused;
        }
        let body = p.body().expect("scanned");
        let mine = self.my_meet_packet()?;
        let Packet::Meet { sig: my_sig, .. } = mine.clone() else {
            unreachable!()
        };
        let (sig_a, sig_b) = if body.a == self.id() {
            (my_sig, sig)
        } else {
            (sig, my_sig)
        };
        let met = MetCert { body, sig_a, sig_b };
        if !met.verify() {
            return Err(NodeError::Meet("their signature doesn't match"));
        }
        let peer = theirs.key;
        // Codes from before they were removed don't count any more.
        let removed = self.removed.get(&peer);
        if removed.is_some_and(|r| r.unfriend.revokes(&met)) {
            return Err(NodeError::Meet("removed since: show new codes"));
        }
        let contact = Contact {
            name: self
                .name_of(peer)
                .map_or_else(|| first_name(&peer), str::to_string),
            cert: met,
            keys: theirs.device_keys.clone(),
            endpoint: Some(theirs.cert.clone()),
        };
        self.crypto
            .add_peer(contact.keys.clone())
            .map_err(|_| NodeError::Meet("their encryption keys don't check out"))?;
        self.contacts.insert(peer, contact);
        self.removed.remove(&peer);
        let mut c = Changes::default();
        // Their recovery key: how to find them if they lose their phone.
        if let Some(r) = theirs.recovery.clone() {
            self.contact_recovery.insert(peer, r);
            c.contact_recovery.insert(peer);
        }
        self.meeting = None;
        c.contacts.insert(peer);
        c.sessions = true;
        self.pair(peer, &mut c, out);
        self.commit(c)?;
        Ok((mine, Some(peer)))
    }
}
