//! End-to-end encryption sessions (PLAN.md §5, ADR 0004, ADR 0024).
//!
//! **Who reads what is decided by the rules, not here.** The caller passes
//! the set of people who should be able to read (the group's other active
//! members, from `firl-rules`); this module makes sure only they get keys.
//!
//! - **Pairwise (Olm).** Each phone publishes signed [`DeviceKeys`]. A
//!   session starts with a [`DirectBody::Hello`] pre-key message and is
//!   confirmed by a Hello back. A pre-key message is accepted only if its
//!   sender's Curve25519 key is the one in the sender's signed
//!   `DeviceKeys`, so a session is always tied to the identity key.
//! - **Groups (Megolm).** Each member encrypts their chat with their own
//!   sending session for the group and shares its key over Olm with the
//!   readers. A new session starts when the readers change (anyone added,
//!   removed, left, moved or revoked), after [`ROTATE_AFTER_MESSAGES`]
//!   messages, or after [`ROTATE_AFTER_SECS`]. Shared keys start at the
//!   session's current message, so a newcomer can't read anything sent
//!   before they got the key, and someone who has left gets nothing new.
//! - A received session key is bound to the group and to the Olm sender;
//!   a message decrypts only with a key its own author shared.
//!
//! Randomness: vodozemac draws keys from the operating system itself; it
//! can't be given the engine's `Rng` (ADR 0024; `docs/known-issues.md`).

use firl_protocol::records::{
    DeviceKeys, Direct, DirectBody, DirectPlain, GroupId, RelayNote, Sealed,
};
use firl_protocol::{decode_canonical, encode, ProtocolVersion};
use firl_types::{PublicKey, Signature};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use vodozemac::megolm::{
    GroupSession, InboundGroupSession, MegolmMessage, SessionConfig as MegolmConfig, SessionKey,
};
use vodozemac::megolm::{GroupSessionPickle, InboundGroupSessionPickle};
use vodozemac::olm::{
    Account, AccountPickle, OlmMessage, Session, SessionConfig as OlmConfig, SessionPickle,
};
use vodozemac::Curve25519PublicKey;

/// A group sending session is replaced after this many messages.
pub const ROTATE_AFTER_MESSAGES: u32 = 100;
/// ...or after this long (7 days, in seconds).
pub const ROTATE_AFTER_SECS: u64 = 7 * 24 * 60 * 60;

/// One phone's encryption state.
pub struct Sessions {
    me: PublicKey,
    account: Account,
    peers: HashMap<PublicKey, Peer>,
    outbound: HashMap<GroupId, Outbound>,
    inbound: HashMap<(GroupId, PublicKey, [u8; 32]), InboundGroupSession>,
}

struct Peer {
    keys: DeviceKeys,
    session: Option<Session>,
    /// Pairwise sessions already set up with this peer (by Olm session id),
    /// so a replayed pre-key message can't replace a working session.
    seen: BTreeSet<String>,
}

struct Outbound {
    session: GroupSession,
    id: [u8; 32],
    readers: BTreeSet<PublicKey>,
    started_at: u64,
    sent: u32,
    /// Readers who had no pairwise session when this session started, so
    /// haven't got its key yet; [`Sessions::reshare`] sends it once they do.
    unshared: BTreeSet<PublicKey>,
}

/// The result of sealing a chat message.
#[derive(Debug)]
pub struct Sealing {
    /// The encrypted message, to put in `Body::Chat`.
    pub sealed: Sealed,
    /// A new session was started for this message.
    pub rotated: bool,
    /// New session keys to deliver, one per reader (empty unless `rotated`).
    pub shares: Vec<Direct>,
    /// Readers with no pairwise session yet: they can't read this session
    /// until they get its key, which [`Sessions::reshare`] sends once a
    /// pairwise session with them is set up (K22).
    pub missing: Vec<PublicKey>,
}

/// What a received pairwise message was.
#[derive(Debug, PartialEq, Eq)]
pub enum Received {
    /// A session was set up or confirmed. `reply` (if any) must be sent back
    /// to confirm it.
    Hello {
        /// A Hello to send back.
        reply: Option<Direct>,
    },
    /// `from` shared a session key for `group`; their messages in it can be
    /// read now.
    GroupKey {
        /// The group.
        group: GroupId,
    },
    /// A sync reply for `group`, sealed to this phone (ADR 0030); see
    /// `firl_engine::sync::open_reply`.
    Sync {
        /// The group.
        group: GroupId,
        /// The encoded reply.
        payload: Payload,
    },
    /// A note about holding mail (ADR 0043), for `firl-node` to act on.
    Relay(RelayNote),
}

/// Decrypted bytes that may hold group content: never printed.
#[derive(Clone, PartialEq, Eq)]
pub struct Payload(pub Vec<u8>);

impl std::fmt::Debug for Payload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Payload({} bytes)", self.0.len())
    }
}

/// Why a session operation failed. Every case means "drop the message".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionError {
    /// Signed device keys missing, forged or for another identity.
    BadDeviceKeys,
    /// No device keys for this person (never met, or keys not received).
    UnknownPeer,
    /// No pairwise session with this person yet.
    NoSession,
    /// Not addressed to this phone.
    NotForMe,
    /// A pre-key message from keys other than the sender's signed ones.
    WrongSender,
    /// Doesn't decrypt or doesn't parse.
    Undecryptable,
    /// Content from a protocol version this build doesn't read.
    Version,
}

/// Why saved sessions couldn't be restored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestoreError {
    /// Damaged bytes, the wrong key, or another phone's sessions.
    Damaged,
}

/// Saved form of [`Sessions`]. Every vodozemac state is an encrypted pickle
/// (vodozemac's own format, under the caller's pickle key), so the bytes
/// are safe to store even before the database's own encryption.
#[derive(Serialize, Deserialize)]
struct Saved {
    me: PublicKey,
    account: String,
    peers: Vec<SavedPeer>,
    outbound: Vec<SavedOutbound>,
    inbound: Vec<(GroupId, PublicKey, [u8; 32], String)>,
}

#[derive(Serialize, Deserialize)]
struct SavedPeer {
    keys: DeviceKeys,
    session: Option<String>,
    seen: BTreeSet<String>,
}

#[derive(Serialize, Deserialize)]
struct SavedOutbound {
    group: GroupId,
    session: String,
    id: [u8; 32],
    readers: BTreeSet<PublicKey>,
    started_at: u64,
    sent: u32,
    #[serde(default)]
    unshared: BTreeSet<PublicKey>,
}

/// Why a chat message couldn't be opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenError {
    /// No key for this author's session in this group: it was never shared
    /// with this phone (e.g. sent before it joined, or after it left).
    NoKey,
    /// The ciphertext is damaged or doesn't match the session.
    Undecryptable,
}

impl Sessions {
    /// New encryption keys for the phone with identity `me`.
    pub fn new(me: PublicKey) -> Self {
        let mut account = Account::new();
        account.generate_fallback_key();
        Sessions {
            me,
            account,
            peers: HashMap::new(),
            outbound: HashMap::new(),
            inbound: HashMap::new(),
        }
    }

    /// This phone's identity key.
    pub fn me(&self) -> PublicKey {
        self.me
    }

    /// This phone's encryption keys, signed by its identity key (through
    /// `sign`, e.g. the `DeviceSigner`).
    pub fn device_keys<E>(
        &self,
        created_at: u64,
        sign: impl FnOnce(&[u8]) -> Result<Signature, E>,
    ) -> Result<DeviceKeys, E> {
        let prekey = self
            .account
            .fallback_key()
            .values()
            .next()
            .copied()
            .expect("a fallback key is generated at creation");
        DeviceKeys::sign(
            self.me,
            self.account.curve25519_key().to_bytes(),
            prekey.to_bytes(),
            created_at,
            sign,
        )
    }

    /// Remembers someone's signed encryption keys (from a meeting, or from a
    /// contact's new phone after recovery). Newer keys replace older ones
    /// and drop the old pairwise session.
    pub fn add_peer(&mut self, keys: DeviceKeys) -> Result<(), SessionError> {
        if keys.verify().is_err() || keys.key == self.me {
            return Err(SessionError::BadDeviceKeys);
        }
        match self.peers.get_mut(&keys.key) {
            Some(p) if p.keys == keys => {}
            Some(p) if p.keys.created_at >= keys.created_at => {}
            Some(p) => {
                p.keys = keys;
                p.session = None;
            }
            None => {
                let who = keys.key;
                let peer = Peer {
                    keys,
                    session: None,
                    seen: BTreeSet::new(),
                };
                self.peers.insert(who, peer);
            }
        }
        Ok(())
    }

    /// Is there a pairwise session with `peer`?
    pub fn has_session(&self, peer: PublicKey) -> bool {
        self.peers.get(&peer).is_some_and(|p| p.session.is_some())
    }

    /// Starts a pairwise session with `peer` (whose keys were added): returns
    /// the Hello to deliver. The peer's reply confirms it.
    pub fn start(&mut self, peer: PublicKey) -> Result<Direct, SessionError> {
        let p = self.peers.get_mut(&peer).ok_or(SessionError::UnknownPeer)?;
        let session = self
            .account
            .create_outbound_session(
                OlmConfig::version_1(),
                Curve25519PublicKey::from_bytes(p.keys.curve25519),
                Curve25519PublicKey::from_bytes(p.keys.prekey),
            )
            .map_err(|_| SessionError::BadDeviceKeys)?;
        p.seen.insert(session.session_id());
        p.session = Some(session);
        self.direct(peer, DirectBody::Hello)
    }

    /// Encrypts `body` for `peer` over the pairwise session.
    fn direct(&mut self, peer: PublicKey, body: DirectBody) -> Result<Direct, SessionError> {
        let session = self
            .peers
            .get_mut(&peer)
            .and_then(|p| p.session.as_mut())
            .ok_or(SessionError::NoSession)?;
        let plain = encode(&DirectPlain {
            version: ProtocolVersion::CURRENT,
            body,
        });
        let msg = session
            .encrypt(&plain)
            .map_err(|_| SessionError::NoSession)?;
        let (kind, ciphertext) = msg.to_parts();
        Ok(Direct {
            version: ProtocolVersion::CURRENT,
            from: self.me,
            to: peer,
            prekey: kind == 0,
            ciphertext,
        })
    }

    /// Handles a pairwise message.
    pub fn receive(&mut self, d: &Direct) -> Result<Received, SessionError> {
        if d.to != self.me {
            return Err(SessionError::NotForMe);
        }
        d.version.check().map_err(|_| SessionError::Version)?;
        let msg = OlmMessage::from_parts(usize::from(!d.prekey), &d.ciphertext)
            .map_err(|_| SessionError::Undecryptable)?;
        let peer = self
            .peers
            .get_mut(&d.from)
            .ok_or(SessionError::UnknownPeer)?;
        // An existing session first; a pre-key message may start a new one.
        let existing = peer.session.as_mut().and_then(|s| s.decrypt(&msg).ok());
        let (plain, new_session) = match (existing, &msg) {
            (Some(p), _) => (p, false),
            (None, OlmMessage::PreKey(pre)) => {
                if pre.identity_key().to_bytes() != peer.keys.curve25519 {
                    return Err(SessionError::WrongSender);
                }
                if peer.seen.contains(&pre.session_id()) {
                    // A replay of a session already set up.
                    return Err(SessionError::Undecryptable);
                }
                let created = self
                    .account
                    .create_inbound_session(OlmConfig::version_1(), pre.identity_key(), pre)
                    .map_err(|_| SessionError::Undecryptable)?;
                peer.seen.insert(created.session.session_id());
                peer.session = Some(created.session);
                (created.plaintext, true)
            }
            (None, OlmMessage::Normal(_)) => return Err(SessionError::Undecryptable),
        };
        let plain: DirectPlain =
            decode_canonical(&plain).map_err(|_| SessionError::Undecryptable)?;
        plain.version.check().map_err(|_| SessionError::Version)?;
        match plain.body {
            DirectBody::Hello => {
                let reply = if new_session {
                    Some(self.direct(d.from, DirectBody::Hello)?)
                } else {
                    None
                };
                Ok(Received::Hello { reply })
            }
            DirectBody::GroupKey { group, session_key } => {
                let key = SessionKey::from_bytes(&session_key)
                    .map_err(|_| SessionError::Undecryptable)?;
                let session = InboundGroupSession::new(&key, MegolmConfig::version_1());
                let id = session_id(&session.session_id());
                // The first copy is kept: a later re-share can't narrow it.
                self.inbound.entry((group, d.from, id)).or_insert(session);
                Ok(Received::GroupKey { group })
            }
            DirectBody::Sync { group, payload } => Ok(Received::Sync {
                group,
                payload: Payload(payload),
            }),
            DirectBody::Relay(note) => Ok(Received::Relay(note)),
        }
    }

    /// Encrypts a chat message for `group`, readable by `readers` (the other
    /// active members, as the rules see them now) and this phone. Starts a
    /// new session first if the readers changed or the current one is used
    /// up, and returns its key for each reader.
    pub fn seal(
        &mut self,
        group: GroupId,
        readers: &BTreeSet<PublicKey>,
        now: u64,
        plaintext: &[u8],
    ) -> Sealing {
        let mut readers = readers.clone();
        readers.remove(&self.me);
        let fresh = match self.outbound.get(&group) {
            Some(o) => {
                o.readers != readers
                    || o.sent >= ROTATE_AFTER_MESSAGES
                    || now >= o.started_at.saturating_add(ROTATE_AFTER_SECS)
            }
            None => true,
        };
        let (mut shares, mut missing) = (Vec::new(), Vec::new());
        if fresh {
            let session = GroupSession::new(MegolmConfig::version_1());
            let id = session_id(&session.session_id());
            let key = session.session_key();
            // This phone reads its own messages too.
            self.inbound.insert(
                (group, self.me, id),
                InboundGroupSession::new(&key, MegolmConfig::version_1()),
            );
            for r in &readers {
                let body = DirectBody::GroupKey {
                    group,
                    session_key: key.to_bytes(),
                };
                match self.direct(*r, body) {
                    Ok(d) => shares.push(d),
                    Err(_) => missing.push(*r),
                }
            }
            self.outbound.insert(
                group,
                Outbound {
                    session,
                    id,
                    readers,
                    started_at: now,
                    sent: 0,
                    unshared: missing.iter().copied().collect(),
                },
            );
        }
        let out = self.outbound.get_mut(&group).expect("just ensured");
        out.sent += 1;
        let sealed = Sealed {
            session: out.id,
            ciphertext: out.session.encrypt(plaintext).to_bytes(),
        };
        Sealing {
            sealed,
            rotated: fresh,
            shares,
            missing,
        }
    }

    /// Seals `payload` (a sync reply about `group`) to `peer` over the
    /// pairwise session (ADR 0030). Fails with `NoSession` if there is none.
    pub fn seal_sync(
        &mut self,
        peer: PublicKey,
        group: GroupId,
        payload: Vec<u8>,
    ) -> Result<Direct, SessionError> {
        self.direct(peer, DirectBody::Sync { group, payload })
    }

    /// Encrypts a note about holding mail (ADR 0043) for `peer`. Fails with
    /// `NoSession` if there is no pairwise session.
    pub fn seal_relay(&mut self, peer: PublicKey, note: RelayNote) -> Result<Direct, SessionError> {
        self.direct(peer, DirectBody::Relay(note))
    }

    /// Sends `peer` the current key of each of this phone's sending sessions
    /// that `peer` should read but never got, because there was no pairwise
    /// session with them when it started (K22). Call it when a pairwise
    /// session with `peer` appears (after [`start`](Self::start), or a
    /// [`Received::Hello`]); returns the key shares to deliver.
    ///
    /// The key is shared as it is now, so `peer` reads this session's
    /// messages from here on; the ones sent before stay locked, as for a
    /// newcomer. Each key is shared once.
    pub fn reshare(&mut self, peer: PublicKey) -> Vec<Direct> {
        if !self.has_session(peer) {
            return Vec::new();
        }
        let mut groups: Vec<GroupId> = self
            .outbound
            .iter()
            .filter(|(_, o)| o.unshared.contains(&peer))
            .map(|(g, _)| *g)
            .collect();
        groups.sort();
        let mut shares = Vec::new();
        for group in groups {
            let o = self.outbound.get_mut(&group).expect("listed above");
            let session_key = o.session.session_key().to_bytes();
            let body = DirectBody::GroupKey { group, session_key };
            if let Ok(d) = self.direct(peer, body) {
                self.outbound
                    .get_mut(&group)
                    .expect("listed above")
                    .unshared
                    .remove(&peer);
                shares.push(d);
            }
        }
        shares
    }

    /// Decrypts `author`'s chat message in `group`.
    pub fn open(
        &mut self,
        group: GroupId,
        author: PublicKey,
        sealed: &Sealed,
    ) -> Result<Vec<u8>, OpenError> {
        let session = self
            .inbound
            .get_mut(&(group, author, sealed.session))
            .ok_or(OpenError::NoKey)?;
        let msg =
            MegolmMessage::from_bytes(&sealed.ciphertext).map_err(|_| OpenError::Undecryptable)?;
        session
            .decrypt(&msg)
            .map(|d| d.plaintext)
            .map_err(|_| OpenError::Undecryptable)
    }

    /// Everything needed to carry on after a restart (roadmap 1.7). Each
    /// vodozemac state is encrypted with `pickle_key`; store the result in
    /// the phone's `Store`. Contains secrets: never log it.
    pub fn save(&self, pickle_key: &[u8; 32]) -> Vec<u8> {
        let mut peers: Vec<SavedPeer> = self
            .peers
            .values()
            .map(|p| SavedPeer {
                keys: p.keys.clone(),
                session: p.session.as_ref().map(|s| s.pickle().encrypt(pickle_key)),
                seen: p.seen.clone(),
            })
            .collect();
        peers.sort_by_key(|p| p.keys.key);
        let mut outbound: Vec<SavedOutbound> = self
            .outbound
            .iter()
            .map(|(g, o)| SavedOutbound {
                group: *g,
                session: o.session.pickle().encrypt(pickle_key),
                id: o.id,
                readers: o.readers.clone(),
                started_at: o.started_at,
                sent: o.sent,
                unshared: o.unshared.clone(),
            })
            .collect();
        outbound.sort_by_key(|o| o.group);
        let mut inbound: Vec<_> = self
            .inbound
            .iter()
            .map(|((g, a, id), s)| (*g, *a, *id, s.pickle().encrypt(pickle_key)))
            .collect();
        inbound.sort_by_key(|(g, a, id, _)| (*g, *a, *id));
        encode(&Saved {
            me: self.me,
            account: self.account.pickle().encrypt(pickle_key),
            peers,
            outbound,
            inbound,
        })
    }

    /// Restores what [`save`](Sessions::save) wrote for identity `me`.
    pub fn restore(
        me: PublicKey,
        bytes: &[u8],
        pickle_key: &[u8; 32],
    ) -> Result<Self, RestoreError> {
        let saved: Saved = decode_canonical(bytes).map_err(|_| RestoreError::Damaged)?;
        if saved.me != me {
            return Err(RestoreError::Damaged);
        }
        let account = AccountPickle::from_encrypted(&saved.account, pickle_key)
            .map(Account::from_pickle)
            .map_err(|_| RestoreError::Damaged)?;
        let mut peers = HashMap::new();
        for p in saved.peers {
            let session = match p.session {
                Some(s) => Some(
                    SessionPickle::from_encrypted(&s, pickle_key)
                        .map(Session::from_pickle)
                        .map_err(|_| RestoreError::Damaged)?,
                ),
                None => None,
            };
            peers.insert(
                p.keys.key,
                Peer {
                    keys: p.keys,
                    session,
                    seen: p.seen,
                },
            );
        }
        let mut outbound = HashMap::new();
        for o in saved.outbound {
            let session = GroupSessionPickle::from_encrypted(&o.session, pickle_key)
                .map(GroupSession::from_pickle)
                .map_err(|_| RestoreError::Damaged)?;
            outbound.insert(
                o.group,
                Outbound {
                    session,
                    id: o.id,
                    readers: o.readers,
                    started_at: o.started_at,
                    sent: o.sent,
                    unshared: o.unshared,
                },
            );
        }
        let mut inbound = HashMap::new();
        for (g, a, id, s) in saved.inbound {
            let session = InboundGroupSessionPickle::from_encrypted(&s, pickle_key)
                .map(InboundGroupSession::from_pickle)
                .map_err(|_| RestoreError::Damaged)?;
            inbound.insert((g, a, id), session);
        }
        Ok(Sessions {
            me,
            account,
            peers,
            outbound,
            inbound,
        })
    }

    /// Stops sending in `group` (e.g. this phone left): the next message
    /// there would start a new session.
    pub fn end_group(&mut self, group: GroupId) {
        self.outbound.remove(&group);
    }
}

/// vodozemac names a Megolm session by its Ed25519 key in unpadded base64.
fn session_id(b64: &str) -> [u8; 32] {
    let bytes = vodozemac::base64_decode(b64).expect("vodozemac session ids are base64");
    bytes.try_into().expect("Ed25519 keys are 32 bytes")
}
