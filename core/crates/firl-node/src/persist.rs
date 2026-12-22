//! The node's tables in its [`Store`] (fast track A.2).
//!
//! | table | key | value |
//! |---|---|---|
//! | `me` | `device` / `sessions` / `endpoint` / `next_out` | frames, the sessions' encrypted pickle, a number |
//! | `contacts` | identity key | [`SavedContact`] |
//! | `photos` | identity key | a contact's photo (a JPEG) from their last meeting (ADR 0065) |
//! | `removed` | identity key | [`SavedRemoved`]: a former contact |
//! | `farewells` | group ‖ peer | nothing: the peer must hear this phone left |
//! | `read` | group ‖ author | the last of their messages the owner has read |
//! | `holds` | group ‖ member | the last of this phone's messages they said they hold |
//! | `messages` | group ‖ author ‖ seq (big-endian) | the envelope's frame |
//! | `own_seq` | group | this phone's last number there (K33) |
//! | `outbox` | peer ‖ number | an undelivered `Direct` (K28) |
//! | `unsent` | group ‖ number | an [`Unsent`] chat message, not sent yet |
//! | `me` | `push` | this phone's push address and the wake-up server's key (ADR 0046) |
//! | `wake` | identity key | the sealed token a contact gave to wake them |
//! | `me` | `recovery` / `moves` / `recovering` | own recovery cert (frame), own moves, when a recovery began (ADR 0047) |
//! | `contact_recovery` | identity key | a contact's recovery cert (frame) |
//! | `contact_recovery_next` | identity key | a contact's newer recovery cert (frame) and when it arrived: counts 48 h later (ADR 0063) |
//! | `me` | `words` | Words-and-friends recovery (ADR 0069): the owner's sealed setup and the share this phone holds for others |
//! | `me` | `own_move`, `own_move_kept`, `own_cancel` | The old phone's kept move, the move kept last, and its cancel (K153) |
//! | `me` | `amigos` | Three Amigos recovery: rotations signed and to publish, a recovery under way, when contacts were last heard from and looked up (ADR 0063) |
//! | `me` | `cert_owed` | contacts not yet handed this phone's latest recovery cert (ADR 0063) |
//! | `contact_moves` | identity key | a contact's moves from old keys |
//! | `waiting` | identity key | someone who handed over this phone's old key, until their card is found |
//! | `waiting_chats` | number (big-endian) | a [`WaitingChat`]: a chat to make once a member's phone answers (ADR 0064) |
//! | `me` | `next_waiting_chat` | the last waiting chat's number |
//! | `me` | `relay` | who holds mail for whom, this phone's mailbox key, contacts' holders (ADR 0043) |
//! | `mail` | number (big-endian) | slot ‖ sender ‖ time ‖ sealed letter held for a friend |
//! | `letters` | number (big-endian) | a [`Letter`]: what waits, sealed, for a contact out of reach |
//!
//! Only what a command changed is written (K25), in one batch, before the
//! command's output leaves the phone (K32).

use crate::identity::Identity;
use crate::mailbox::Letter;
use crate::node::{Contact, Node};
use crate::recovery::Waiting;
use crate::relay::Relay;
use crate::unfriend::Removed;
use crate::unsent::Unsent;
use crate::waiting_chat::WaitingChat;
use firl_engine::sessions::Sessions;
use firl_ports::{Batch, Store, StoreError};
use firl_protocol::records::{
    CarriedMove, ContactRevocation, DeviceKeys, Direct, EndpointCert, Envelope, GroupId, MetCert,
    RecoveryCert,
};
use firl_protocol::{decode_canonical, encode, from_frame, to_frame};
use firl_rules::Group;
use firl_types::PublicKey;
use firl_wake::{PushAddress, ServerPublicKey};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// What changed since the last write.
#[derive(Default)]
pub(crate) struct Changes {
    pub device: bool,
    pub sessions: bool,
    pub endpoint: bool,
    /// Added, changed or removed contacts.
    pub contacts: BTreeSet<PublicKey>,
    /// Contacts whose photo came, changed or went.
    pub photos: BTreeSet<PublicKey>,
    /// Farewells that came up or were heard.
    pub farewells: BTreeSet<(GroupId, PublicKey)>,
    /// Members who said they hold more.
    pub holds: BTreeSet<(GroupId, PublicKey)>,
    /// Read marks that moved.
    pub read: BTreeSet<(GroupId, PublicKey)>,
    pub messages: Vec<Envelope>,
    pub own_seq: BTreeSet<GroupId>,
    pub outbox_put: Vec<(PublicKey, u64)>,
    pub outbox_delete: Vec<(PublicKey, u64)>,
    /// Unsent messages added, changed or sent.
    pub unsent: BTreeSet<(GroupId, u64)>,
    pub next_unsent: bool,
    /// This phone's push address changed.
    pub push: bool,
    /// Contacts whose wake-up token came, changed or went.
    pub wake_tokens: BTreeSet<PublicKey>,
    /// Own recovery cert, moves or recovery start.
    pub recovery: bool,
    /// Contacts whose recovery cert or moves changed.
    pub contact_recovery: BTreeSet<PublicKey>,
    /// Contacts' newer recovery certs added or settled (ADR 0063).
    pub contact_recovery_next: BTreeSet<PublicKey>,
    /// The contacts still owed this phone's recovery cert changed.
    pub cert_owed: bool,
    /// Three Amigos recovery state changed (ADR 0063).
    pub amigos: bool,
    /// Words-and-friends recovery state (ADR 0069).
    pub words: bool,
    /// The old phone's kept move or its cancel changed (K153).
    pub own_move: bool,
    /// Hand-overs added or completed.
    pub waiting: BTreeSet<PublicKey>,
    /// Waiting chats added, changed or gone (ADR 0064).
    pub waiting_chats: BTreeSet<u64>,
    pub next_waiting_chat: bool,
    /// Who holds mail for whom (ADR 0043).
    pub relay: bool,
    /// Letters written, left with someone or done with.
    pub letters: BTreeSet<u64>,
}

/// A contact as saved.
#[derive(Serialize, Deserialize)]
struct SavedContact {
    name: String,
    cert: MetCert,
    keys: DeviceKeys,
    endpoint: Option<EndpointCert>,
}

impl SavedContact {
    fn of(c: &Contact) -> Self {
        SavedContact {
            name: c.name.clone(),
            cert: c.cert.clone(),
            keys: c.keys.clone(),
            endpoint: c.endpoint.clone(),
        }
    }

    fn into_contact(self) -> Contact {
        Contact {
            name: self.name,
            cert: self.cert,
            keys: self.keys,
            endpoint: self.endpoint,
        }
    }
}

/// A former contact as saved.
#[derive(Serialize, Deserialize)]
struct SavedRemoved {
    contact: SavedContact,
    unfriend: ContactRevocation,
}

/// This phone's push address and the wake-up server's key, as saved.
#[derive(Serialize, Deserialize)]
struct SavedPush {
    /// 1: UnifiedPush, 2: FCM.
    kind: u8,
    address: String,
    server: [u8; 32],
}

impl SavedPush {
    fn of(address: &PushAddress, server: ServerPublicKey) -> Self {
        let (kind, address) = match address {
            PushAddress::UnifiedPush(a) => (1, a.clone()),
            PushAddress::Fcm(a) => (2, a.clone()),
        };
        SavedPush {
            kind,
            address,
            server: server.to_bytes(),
        }
    }

    fn load(self) -> Option<(PushAddress, ServerPublicKey)> {
        let address = match self.kind {
            1 => PushAddress::UnifiedPush(self.address),
            2 => PushAddress::Fcm(self.address),
            _ => return None,
        };
        Some((address, ServerPublicKey::from_bytes(self.server).ok()?))
    }
}

/// Why a saved phone couldn't be loaded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadError {
    /// The store failed (e.g. wrong database key).
    Store(StoreError),
    /// Something saved doesn't decode, or belongs to another identity.
    Damaged(&'static str),
    /// Nothing saved yet.
    Empty,
}

impl From<StoreError> for LoadError {
    fn from(e: StoreError) -> Self {
        LoadError::Store(e)
    }
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LoadError::Store(e) => write!(f, "{e}"),
            LoadError::Damaged(what) => write!(f, "saved data damaged: {what}"),
            LoadError::Empty => f.write_str("nothing saved yet"),
        }
    }
}

impl std::error::Error for LoadError {}

fn message_key(env: &Envelope) -> Vec<u8> {
    let mut k = env.group.0.to_vec();
    k.extend(env.author.as_bytes());
    k.extend(env.seq.to_be_bytes());
    k
}

fn unsent_key(group: GroupId, n: u64) -> Vec<u8> {
    let mut k = group.0.to_vec();
    k.extend(n.to_be_bytes());
    k
}

fn outbox_key(peer: PublicKey, n: u64) -> Vec<u8> {
    let mut k = peer.as_bytes().to_vec();
    k.extend(n.to_be_bytes());
    k
}

/// Bytes before a blob in a saved mail entry: slot, sender, time.
const MAIL_HEAD: usize = 2 * firl_types::PUBLIC_KEY_LEN + 8;

/// The held mail, written in full: the table is cleared and every blob put
/// again, so a removed blob can't come back. Each blob is keyed by its id
/// and holds its slot, sender, time and bytes.
pub(crate) fn with_mail(node: &Node, mut b: Batch) -> Batch {
    b = b.clear("mail");
    for item in node.mail.stored() {
        let mut value = Vec::with_capacity(MAIL_HEAD + item.sealed.len());
        value.extend_from_slice(item.slot.as_bytes());
        value.extend_from_slice(item.sender.as_bytes());
        value.extend_from_slice(&item.deposited_at.to_be_bytes());
        value.extend_from_slice(&item.sealed);
        b = b.put("mail", item.id.to_be_bytes(), value);
    }
    b
}

/// The batch that writes `changes`.
pub(crate) fn batch(node: &Node, changes: &Changes) -> Batch {
    let mut b = Batch::new();
    if changes.device {
        b = b.put("me", *b"device", to_frame(&node.device_keys));
    }
    if changes.sessions {
        b = b.put("me", *b"sessions", node.crypto.save(&node.pickle_key));
    }
    if changes.endpoint {
        if let Some(e) = &node.endpoint {
            b = b.put("me", *b"endpoint", to_frame(e));
        }
    }
    for id in &changes.contacts {
        let key = id.as_bytes().to_vec();
        b = match node.contacts.get(id) {
            Some(c) => b.put("contacts", key.clone(), encode(&SavedContact::of(c))),
            None => b.delete("contacts", key.clone()),
        };
        b = match node.removed.get(id) {
            Some(r) => {
                let saved = SavedRemoved {
                    contact: SavedContact::of(&r.contact),
                    unfriend: r.unfriend.clone(),
                };
                b.put("removed", key, encode(&saved))
            }
            None => b.delete("removed", key),
        };
    }
    for (group, peer) in &changes.farewells {
        let mut key = group.0.to_vec();
        key.extend(peer.as_bytes());
        b = if node.farewells.contains(&(*group, *peer)) {
            b.put("farewells", key, Vec::new())
        } else {
            b.delete("farewells", key)
        };
    }
    let marks = [
        ("read", &changes.read, &node.read),
        ("holds", &changes.holds, &node.holds),
    ];
    for (table, changed, now) in marks {
        for (group, who) in changed {
            if let Some(n) = now.get(&(*group, *who)) {
                let mut key = group.0.to_vec();
                key.extend(who.as_bytes());
                b = b.put(table, key, n.to_be_bytes().to_vec());
            }
        }
    }
    for env in &changes.messages {
        b = b.put("messages", message_key(env), to_frame(env));
    }
    for g in &changes.own_seq {
        if let Some(n) = node.own_seq.get(g) {
            b = b.put("own_seq", g.0.to_vec(), n.to_be_bytes().to_vec());
        }
    }
    for (peer, n) in &changes.outbox_put {
        if let Some(d) = node.outbox.get(peer).and_then(|m| m.get(n)) {
            b = b.put("outbox", outbox_key(*peer, *n), to_frame(d));
        }
    }
    for (peer, n) in &changes.outbox_delete {
        b = b.delete("outbox", outbox_key(*peer, *n));
    }
    if !changes.outbox_put.is_empty() {
        b = b.put("me", *b"next_out", node.next_out.to_be_bytes().to_vec());
    }
    for (group, n) in &changes.unsent {
        let key = unsent_key(*group, *n);
        b = match node.unsent.get(group).and_then(|m| m.get(n)) {
            Some(u) => b.put("unsent", key, encode(u)),
            None => b.delete("unsent", key),
        };
    }
    if changes.push {
        b = match &node.push {
            Some((address, server)) => {
                b.put("me", *b"push", encode(&SavedPush::of(address, *server)))
            }
            None => b.delete("me", *b"push"),
        };
    }
    for id in &changes.photos {
        let key = id.as_bytes().to_vec();
        b = match node.photos.get(id) {
            Some(p) => b.put("photos", key, p.clone()),
            None => b.delete("photos", key),
        };
    }
    for id in &changes.wake_tokens {
        let key = id.as_bytes().to_vec();
        b = match node.wake_tokens.get(id) {
            Some(t) => b.put("wake", key, t.clone()),
            None => b.delete("wake", key),
        };
    }
    for n in &changes.waiting_chats {
        let key = n.to_be_bytes().to_vec();
        b = match node.waiting_chats.get(n) {
            Some(w) => b.put("waiting_chats", key, encode(w)),
            None => b.delete("waiting_chats", key),
        };
    }
    if changes.relay {
        b = b.put("me", *b"relay", encode(&node.relay));
    }
    for n in &changes.letters {
        let key = n.to_be_bytes().to_vec();
        b = match node.letters.get(n) {
            Some(l) => b.put("letters", key, encode(l)),
            None => b.delete("letters", key),
        };
    }
    if changes.next_waiting_chat {
        let n = node.next_waiting_chat.to_be_bytes().to_vec();
        b = b.put("me", *b"next_waiting_chat", n);
    }
    if changes.next_unsent {
        let n = node.next_unsent.to_be_bytes().to_vec();
        b = b.put("me", *b"next_unsent", n);
    }
    if changes.recovery {
        if let Some(c) = &node.my_recovery {
            b = b.put("me", *b"recovery", to_frame(c));
        }
        b = b.put("me", *b"moves", encode(&node.my_moves));
        if let Some(t) = node.recovering_since {
            b = b.put("me", *b"recovering", t.to_be_bytes().to_vec());
        }
    }
    for id in &changes.contact_recovery_next {
        let key = id.as_bytes().to_vec();
        b = match node.contact_recovery_next.get(id) {
            Some((c, seen)) => b.put("contact_recovery_next", key, encode(&(to_frame(c), *seen))),
            None => b.delete("contact_recovery_next", key),
        };
    }
    if changes.amigos {
        b = b.put("me", *b"amigos", encode(&node.amigos));
    }
    if changes.words {
        b = b.put("me", *b"words", encode(&node.words));
    }
    if changes.own_move {
        b = b.put("me", *b"own_move", encode(&node.own_move));
        b = b.put("me", *b"own_move_kept", encode(&node.own_move_kept));
        b = b.put("me", *b"own_cancel", encode(&node.own_cancel));
    }
    if changes.cert_owed {
        b = b.put("me", *b"cert_owed", encode(&node.cert_owed));
    }
    for id in &changes.contact_recovery {
        let key = id.as_bytes().to_vec();
        b = match node.contact_recovery.get(id) {
            Some(c) => b.put("contact_recovery", key.clone(), to_frame(c)),
            None => b.delete("contact_recovery", key.clone()),
        };
        b = match node.contact_moves.get(id) {
            Some(m) => b.put("contact_moves", key, encode(m)),
            None => b.delete("contact_moves", key),
        };
    }
    for id in &changes.waiting {
        let key = id.as_bytes().to_vec();
        b = match node.waiting.get(id) {
            Some(w) => b.put("waiting", key, encode(w)),
            None => b.delete("waiting", key),
        };
    }
    b
}

fn u64_of(v: &[u8]) -> Result<u64, LoadError> {
    Ok(u64::from_be_bytes(
        v.try_into().map_err(|_| LoadError::Damaged("number"))?,
    ))
}

fn key_of(b: &[u8]) -> Result<PublicKey, LoadError> {
    firl_crypto::parse_public_key(b).map_err(|_| LoadError::Damaged("key"))
}

/// A table of message numbers per group and person.
fn marks(
    store: &dyn Store,
    table: &'static str,
) -> Result<BTreeMap<(GroupId, PublicKey), u64>, LoadError> {
    let mut all = BTreeMap::new();
    for (k, v) in store.scan(table, b"")? {
        let (g, who) = k.split_first_chunk().ok_or(LoadError::Damaged("mark"))?;
        all.insert((GroupId(*g), key_of(who)?), u64_of(&v)?);
    }
    Ok(all)
}

/// Loads a saved phone.
pub(crate) fn load(
    identity: Identity,
    store: Box<dyn Store>,
    pickle_key: [u8; 32],
) -> Result<Node, LoadError> {
    let me = identity.id();
    let device: DeviceKeys = store
        .get("me", b"device")?
        .ok_or(LoadError::Empty)
        .and_then(|f| from_frame(&f).map_err(|_| LoadError::Damaged("device keys")))?;
    if device.key != me {
        return Err(LoadError::Damaged("another identity's data"));
    }
    let crypto_bytes = store
        .get("me", b"sessions")?
        .ok_or(LoadError::Damaged("no sessions"))?;
    let crypto = Sessions::restore(me, &crypto_bytes, &pickle_key)
        .map_err(|_| LoadError::Damaged("sessions"))?;
    let endpoint = match store.get("me", b"endpoint")? {
        Some(f) => Some(from_frame(&f).map_err(|_| LoadError::Damaged("endpoint"))?),
        None => None,
    };
    let next_out = match store.get("me", b"next_out")? {
        Some(v) => u64_of(&v)?,
        None => 0,
    };
    let mut contacts = BTreeMap::new();
    for (_, v) in store.scan("contacts", b"")? {
        let s: SavedContact = decode_canonical(&v).map_err(|_| LoadError::Damaged("contact"))?;
        contacts.insert(s.keys.key, s.into_contact());
    }
    let mut stored_mail = Vec::new();
    for (k, v) in store.scan("mail", b"")? {
        let id = u64::from_be_bytes(*k.first_chunk().ok_or(LoadError::Damaged("mail id"))?);
        if v.len() < MAIL_HEAD {
            return Err(LoadError::Damaged("mail"));
        }
        let key_len = firl_types::PUBLIC_KEY_LEN;
        let at = 2 * key_len;
        stored_mail.push(firl_mailbox::Stored {
            id,
            slot: key_of(&v[..key_len])?,
            sender: key_of(&v[key_len..at])?,
            deposited_at: u64::from_be_bytes(v[at..at + 8].try_into().unwrap()),
            sealed: v[at + 8..].to_vec(),
        });
    }
    let relay: Relay = match store.get("me", b"relay")? {
        Some(v) => decode_canonical(&v).map_err(|_| LoadError::Damaged("friend mailboxes"))?,
        None => Relay::default(),
    };
    let mut letters = BTreeMap::new();
    for (k, v) in store.scan("letters", b"")? {
        let l: Letter = decode_canonical(&v).map_err(|_| LoadError::Damaged("letter"))?;
        letters.insert(u64_of(&k)?, l);
    }
    let mut removed = BTreeMap::new();
    for (_, v) in store.scan("removed", b"")? {
        let s: SavedRemoved =
            decode_canonical(&v).map_err(|_| LoadError::Damaged("removed contact"))?;
        let r = Removed {
            contact: s.contact.into_contact(),
            unfriend: s.unfriend,
        };
        removed.insert(r.contact.id(), r);
    }
    let mut farewells = BTreeSet::new();
    for (k, _) in store.scan("farewells", b"")? {
        let (g, peer) = k
            .split_first_chunk()
            .ok_or(LoadError::Damaged("farewell"))?;
        farewells.insert((GroupId(*g), key_of(peer)?));
    }
    let read = marks(store.as_ref(), "read")?;
    let holds = marks(store.as_ref(), "holds")?;
    // Every group is rebuilt from its messages (the rules are
    // deterministic), inserting them one at a time in stored order; a
    // batch insert is still open (K3).
    let mut groups: BTreeMap<GroupId, Group> = BTreeMap::new();
    for (_, v) in store.scan("messages", b"")? {
        let env: Envelope = from_frame(&v).map_err(|_| LoadError::Damaged("message"))?;
        let g = groups
            .entry(env.group)
            .or_insert_with(|| Group::new(env.group));
        // Void messages were stored too; their `Err` only reports that.
        let _ = g.insert(env);
    }
    let mut own_seq = BTreeMap::new();
    for (k, v) in store.scan("own_seq", b"")? {
        let g = GroupId(
            k.as_slice()
                .try_into()
                .map_err(|_| LoadError::Damaged("group id"))?,
        );
        own_seq.insert(g, u64_of(&v)?);
    }
    let mut outbox: BTreeMap<PublicKey, BTreeMap<u64, Direct>> = BTreeMap::new();
    for (k, v) in store.scan("outbox", b"")? {
        if k.len() < 8 {
            return Err(LoadError::Damaged("outbox key"));
        }
        let (peer, n) = k.split_at(k.len() - 8);
        let d: Direct = from_frame(&v).map_err(|_| LoadError::Damaged("outbox"))?;
        outbox
            .entry(key_of(peer)?)
            .or_default()
            .insert(u64_of(n)?, d);
    }
    let next_unsent = match store.get("me", b"next_unsent")? {
        Some(v) => u64_of(&v)?,
        None => 0,
    };
    let my_recovery: Option<RecoveryCert> = match store.get("me", b"recovery")? {
        Some(f) => Some(from_frame(&f).map_err(|_| LoadError::Damaged("recovery cert"))?),
        None => None,
    };
    let my_moves: Vec<CarriedMove> = match store.get("me", b"moves")? {
        Some(v) => decode_canonical(&v).map_err(|_| LoadError::Damaged("moves"))?,
        None => Vec::new(),
    };
    let recovering_since = match store.get("me", b"recovering")? {
        Some(v) => Some(u64_of(&v)?),
        None => None,
    };
    let mut contact_recovery = BTreeMap::new();
    for (k, v) in store.scan("contact_recovery", b"")? {
        let c: RecoveryCert =
            from_frame(&v).map_err(|_| LoadError::Damaged("contact recovery cert"))?;
        contact_recovery.insert(key_of(&k)?, c);
    }
    let mut contact_recovery_next = BTreeMap::new();
    for (k, v) in store.scan("contact_recovery_next", b"")? {
        let (frame, seen): (Vec<u8>, u64) =
            decode_canonical(&v).map_err(|_| LoadError::Damaged("contact recovery cert"))?;
        let c: RecoveryCert =
            from_frame(&frame).map_err(|_| LoadError::Damaged("contact recovery cert"))?;
        contact_recovery_next.insert(key_of(&k)?, (c, seen));
    }
    let cert_owed: BTreeSet<PublicKey> = match store.get("me", b"cert_owed")? {
        Some(v) => decode_canonical(&v).map_err(|_| LoadError::Damaged("cert owed"))?,
        None => BTreeSet::new(),
    };
    let words: crate::words::WordsState = match store.get("me", b"words")? {
        Some(v) => decode_canonical(&v).map_err(|_| LoadError::Damaged("words"))?,
        None => crate::words::WordsState::default(),
    };
    let amigos: crate::vouch::Amigos = match store.get("me", b"amigos")? {
        Some(v) => decode_canonical(&v).map_err(|_| LoadError::Damaged("three amigos"))?,
        None => crate::vouch::Amigos::default(),
    };
    let own_move: Option<firl_protocol::records::KeyRotation> =
        match store.get("me", b"own_move")? {
            Some(v) => decode_canonical(&v).map_err(|_| LoadError::Damaged("own move"))?,
            None => None,
        };
    let own_move_kept: Option<firl_protocol::records::KeyRotation> =
        match store.get("me", b"own_move_kept")? {
            Some(v) => decode_canonical(&v).map_err(|_| LoadError::Damaged("kept move"))?,
            None => None,
        };
    let own_cancel: Option<firl_protocol::records::KeyChangeCancel> =
        match store.get("me", b"own_cancel")? {
            Some(v) => decode_canonical(&v).map_err(|_| LoadError::Damaged("own cancel"))?,
            None => None,
        };
    let mut contact_moves = BTreeMap::new();
    for (k, v) in store.scan("contact_moves", b"")? {
        let m: Vec<CarriedMove> =
            decode_canonical(&v).map_err(|_| LoadError::Damaged("contact moves"))?;
        contact_moves.insert(key_of(&k)?, m);
    }
    let mut waiting = BTreeMap::new();
    for (k, v) in store.scan("waiting", b"")? {
        let w: Waiting = decode_canonical(&v).map_err(|_| LoadError::Damaged("hand-over"))?;
        waiting.insert(key_of(&k)?, w);
    }
    let mut unsent: BTreeMap<GroupId, BTreeMap<u64, Unsent>> = BTreeMap::new();
    for (k, v) in store.scan("unsent", b"")? {
        let (g, _) = k
            .split_first_chunk()
            .ok_or(LoadError::Damaged("unsent key"))?;
        let u: Unsent = decode_canonical(&v).map_err(|_| LoadError::Damaged("unsent"))?;
        unsent.entry(GroupId(*g)).or_default().insert(u.n, u);
    }
    let push = match store.get("me", b"push")? {
        Some(v) => Some(
            decode_canonical::<SavedPush>(&v)
                .ok()
                .and_then(SavedPush::load)
                .ok_or(LoadError::Damaged("push address"))?,
        ),
        None => None,
    };
    let mut waiting_chats = BTreeMap::new();
    for (_, v) in store.scan("waiting_chats", b"")? {
        let w: WaitingChat =
            decode_canonical(&v).map_err(|_| LoadError::Damaged("waiting chat"))?;
        waiting_chats.insert(w.n, w);
    }
    let next_waiting_chat = match store.get("me", b"next_waiting_chat")? {
        Some(v) => u64_of(&v)?,
        None => 0,
    };
    let mut wake_tokens = BTreeMap::new();
    for (k, v) in store.scan("wake", b"")? {
        wake_tokens.insert(key_of(&k)?, v);
    }
    let mut photos = BTreeMap::new();
    for (k, v) in store.scan("photos", b"")? {
        photos.insert(key_of(&k)?, v);
    }
    Ok(Node {
        identity,
        store,
        pickle_key,
        crypto,
        device_keys: device,
        endpoint,
        contacts,
        removed,
        new_farewells: farewells.iter().copied().collect(),
        farewells,
        read,
        holds,
        groups,
        own_seq,
        outbox,
        next_out,
        unsent,
        next_unsent,
        waiting_chats,
        next_waiting_chat,
        made_chats: BTreeMap::new(),
        ack_owed: BTreeMap::new(),
        opened: Default::default(),
        mail: firl_mailbox::Holder::restore(relay.limits(), stored_mail),
        mail_dirty: false,
        relay,
        letters,
        passes: Vec::new(),
        passing: BTreeMap::new(),
        no_way: BTreeMap::new(),
        mail_tried: BTreeMap::new(),
        #[cfg(feature = "dev")]
        mail_log: Default::default(),
        revision: 0,
        held_ahead: BTreeMap::new(),
        push,
        wake_tokens,
        my_recovery,
        my_moves,
        recovering_since,
        recovery_secret: None,
        contact_recovery,
        contact_recovery_next,
        cert_owed,
        amigos,
        words,
        words_rt: crate::words::WordsRuntime::default(),
        own_move,
        own_move_kept,
        own_cancel,
        vouch_open: BTreeMap::new(),
        vouch_found: BTreeMap::new(),
        contact_moves,
        waiting,
        found: BTreeMap::new(),
        #[cfg(feature = "dev")]
        meeting: None,
        touch_meeting: None,
        meetings: 0,
        attestation: crate::meeting::default_attestation(),
        profile: firl_meet::Profile::default(),
        photos,
    })
}
