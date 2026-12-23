//! One phone's state and every command on it. No networking here: commands
//! return the packets to send, and [`crate::driver`] carries them over a
//! [`firl_ports::Transport`].
//!
//! Durability (fast track A.2): every change is written to the store in one
//! batch **before** anything it produced leaves the phone, so a crash can't
//! roll an Olm ratchet back under a sealed reply (K32) or reuse a message
//! number (K33). Only what changed is written (K25), and pairwise messages
//! wait in a saved outbox until delivered (K28).

use crate::identity::{random_bytes, Identity};
use crate::persist::{self, Changes, LoadError};
use crate::replica::{self, ComposeError};
use crate::unfriend::Removed;
use firl_engine::sessions::{Received, Sessions};
use firl_engine::sync::{
    admit, learn_exit, open_reply, respond, seal_reply, Fetch, Planner, Refused, Request, Response,
};
use firl_ports::Store;
use firl_protocol::records::{
    Body, CarriedMove, DeviceKeys, Direct, EndpointCert, Envelope, GroupId, KeyChange, MetCert,
    Packet, ProofSet, RecoveryCert, WordsPurpose, SOCIAL_RECOVERY_DELAY_SECS,
};
use firl_protocol::{decode_canonical, encode};
use firl_rules::Group;
use firl_types::PublicKey;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// Most mail bytes one pick-up answer carries: half a packet's 1 MiB limit,
/// leaving room for the rest of the frame.
pub const MAILBOX_ANSWER_BYTES: usize = 512 << 10;

/// After receiving a membership change, wait this long for a chat message
/// to carry the acknowledgement before posting a `Seen` (K9).
pub const ACK_DELAY_SECS: u64 = 60;

/// Someone this phone has met.
#[derive(Clone, Debug)]
pub struct Contact {
    /// What this phone calls them: the name they sent at the meeting, or
    /// one chosen here (ADR 0065). Never sent anywhere.
    pub name: String,
    /// The MetCert both signed.
    pub cert: MetCert,
    /// Their signed encryption keys.
    pub keys: DeviceKeys,
    /// Their certified network endpoint, if known.
    pub endpoint: Option<EndpointCert>,
}

impl Contact {
    /// Their identity key.
    pub fn id(&self) -> PublicKey {
        self.keys.key
    }
}

/// A chat line as this phone sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatLine {
    /// Who wrote it.
    pub author: PublicKey,
    /// Their message number.
    pub seq: u64,
    /// When they say they wrote it.
    pub sent_at: u64,
    /// The text, or `None` if this phone has no key for it (yet).
    pub text: Option<String>,
}

/// Why a command failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeError {
    /// The store failed; nothing was sent.
    Store(String),
    /// The rules refuse it, or the key refused to sign.
    Compose(ComposeError),
    /// No such group on this phone.
    UnknownGroup,
    /// This contact's phone didn't answer, and what it alone can show (whom
    /// they met) is needed.
    OutOfReach(PublicKey),
    /// Not someone this phone has met.
    NotAContact,
    /// A meeting step failed (see the message).
    Meet(&'static str),
    /// This phone has posted messages in the group that its copy no
    /// longer holds (lost data, an old backup): it must fetch them from
    /// the other members before posting again (K33).
    Behind,
    /// Not a push address, or not a wake-up token (ADR 0046).
    BadToken,
    /// A recovery step failed (see the message; ADR 0047).
    Recovery(&'static str),
    /// The device key needs the person (an unlock, or they cancelled). The
    /// app turns this into an unlock prompt and asks again.
    Sign(firl_ports::SignError),
    /// The message has more than [`MAX_MESSAGE_WORDS`] words or
    /// [`MAX_MESSAGE_CHARS`] characters (K63).
    TooLong,
}

/// The most words in a chat message (the user, 2026-12-18): messages are
/// short text, so a friend's mailbox only needs a few MB (ADR 0043 §8).
/// Words are separated by Unicode white space.
pub const MAX_MESSAGE_WORDS: usize = 150;

/// The most characters in a chat message (K63), so very long words can't
/// get round [`MAX_MESSAGE_WORDS`]: 150 words average well under 10
/// characters each. Even at 4 bytes each it fits a 16 KB mailbox slot.
pub const MAX_MESSAGE_CHARS: usize = 1_500;

/// Refuses a message with more than [`MAX_MESSAGE_WORDS`] words or
/// [`MAX_MESSAGE_CHARS`] characters.
pub(crate) fn check_length(text: &str) -> Result<(), NodeError> {
    if text.chars().nth(MAX_MESSAGE_CHARS).is_some()
        || text.split_whitespace().nth(MAX_MESSAGE_WORDS).is_some()
    {
        return Err(NodeError::TooLong);
    }
    Ok(())
}

impl From<firl_ports::StoreError> for NodeError {
    fn from(e: firl_ports::StoreError) -> Self {
        NodeError::Store(e.to_string())
    }
}

impl From<ComposeError> for NodeError {
    fn from(e: ComposeError) -> Self {
        NodeError::Compose(e)
    }
}

impl std::fmt::Display for NodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NodeError::Store(e) => write!(f, "storage failed: {e}"),
            NodeError::Compose(ComposeError::Rules(r)) => write!(f, "the rules refuse it: {r:?}"),
            NodeError::Compose(ComposeError::Signing) => f.write_str("the device key didn't sign"),
            NodeError::Sign(e) => write!(f, "the device key needs you: {e}"),
            NodeError::UnknownGroup => f.write_str("no such group"),
            NodeError::OutOfReach(_) => f.write_str("their phone can't be reached"),
            NodeError::NotAContact => f.write_str("not a contact"),
            NodeError::Meet(why) => write!(f, "meeting failed: {why}"),
            NodeError::Behind => f.write_str("catching up with your own earlier messages first"),
            NodeError::BadToken => f.write_str("not a push address or wake-up token"),
            NodeError::Recovery(why) => write!(f, "recovery: {why}"),
            NodeError::TooLong => write!(
                f,
                "too long: at most {MAX_MESSAGE_WORDS} words and {MAX_MESSAGE_CHARS} characters"
            ),
        }
    }
}

impl std::error::Error for NodeError {}

/// What a finished sync did, for display and tests.
#[derive(Debug, Default, Clone)]
pub struct SyncReport {
    /// Peers that answered with a summary.
    pub responders: Vec<PublicKey>,
    /// Messages stored.
    pub received: usize,
    /// Messages refused by the rules or malformed.
    pub rejected: usize,
    /// Messages left for later: dated too far ahead (K29).
    pub too_early: usize,
    /// Messages left for later: too many waiting (K4).
    pub turned_away: usize,
    /// Peers that refused, failed or couldn't be reached.
    pub failed: Vec<PublicKey>,
    /// Of those, the ones that gave no answer at all: worth another try.
    pub unreachable: Vec<PublicKey>,
    /// A refusal's proof showed this phone it's no longer a member (K5).
    pub out: bool,
}

/// One sync of one group in progress. Either one request at a time: ask
/// [`SyncRun::next_request`] what to send, send it, hand the answer to
/// [`Node::on_sync_reply`]; or side by side (K38): take every request
/// [`SyncRun::start`] gives, send them all, and hand each answer to
/// [`Node::on_answer`] as it comes, until `start` gives none and
/// [`SyncRun::waiting`] is 0.
pub struct SyncRun {
    group: GroupId,
    planner: Planner,
    to_ask: VecDeque<PublicKey>,
    queue: VecDeque<Fetch>,
    /// Requests sent and not answered yet, by ticket.
    in_flight: BTreeMap<u64, (PublicKey, Option<Fetch>)>,
    next_ticket: u64,
    /// What happened so far.
    pub report: SyncReport,
}

/// A request of a [`SyncRun`], to send to `peer`; its answer goes to
/// [`Node::on_answer`] with `ticket`.
#[derive(Debug)]
pub struct Asked {
    /// Which request this is, within its run.
    pub ticket: u64,
    /// Who to ask.
    pub peer: PublicKey,
    /// What to send.
    pub packet: Packet,
}

impl SyncRun {
    /// The group being synced.
    pub fn group(&self) -> GroupId {
        self.group
    }

    /// The next request to send, and to whom; `None` when the sync is done.
    /// One at a time: answer it ([`Node::on_sync_reply`]) before asking again.
    pub fn next_request(&mut self) -> Option<(PublicKey, Packet)> {
        assert!(self.in_flight.is_empty(), "answer the last request first");
        self.start().map(|a| (a.peer, a.packet))
    }

    /// A request that can go now, side by side with those already sent
    /// (K38): every member's summary at once, and fetches from members
    /// that have nothing on the way (one request per member at a time).
    /// `None`: nothing can go until an answer comes; once nothing is
    /// [`waiting`](Self::waiting) either, the sync is done.
    pub fn start(&mut self) -> Option<Asked> {
        if self.in_flight.is_empty() && self.queue.is_empty() && self.to_ask.is_empty() {
            // Everyone was asked and every fetch answered: plan what the
            // summaries claimed beyond the last window (K47, ADR 0052).
            self.queue.extend(self.planner.next_window());
        }
        let busy = |p: &PublicKey| self.in_flight.values().any(|(q, _)| q == p);
        let (peer, req, fetch) = if let Some(i) = self.queue.iter().position(|f| !busy(&f.peer)) {
            let f = self.queue.remove(i).expect("found");
            let req = Request::Fetch {
                author: f.author,
                from: f.from,
                to: f.to,
            };
            (f.peer, req, Some(f))
        } else {
            let i = self.to_ask.iter().position(|p| !busy(p))?;
            let peer = self.to_ask.remove(i).expect("found");
            (peer, Request::Summary, None)
        };
        let ticket = self.next_ticket;
        self.next_ticket += 1;
        self.in_flight.insert(ticket, (peer, fetch));
        Some(Asked {
            ticket,
            peer,
            packet: Packet::Ask {
                group: self.group,
                request: encode(&req),
            },
        })
    }

    /// How many requests were sent and not answered yet.
    pub fn waiting(&self) -> usize {
        self.in_flight.len()
    }
}

/// What became of a message someone sent ([`Node::take_message`]).
pub(crate) enum Taken {
    /// In the group, or waiting there for the ones before it.
    Stored,
    /// Dated too far in the future (K29).
    TooEarly,
    /// Too many wait already.
    TurnedAway,
    /// It can't be part of the group.
    Rejected,
}

/// What a command produced that must leave the phone. The node has already
/// saved everything (including these, in its outbox) before returning.
#[derive(Debug, Default)]
pub struct Outgoing {
    /// Contacts with pairwise messages waiting in the outbox.
    pub directs_for: BTreeSet<PublicKey>,
    /// Contacts to poke about a group.
    pub pokes: Vec<(PublicKey, GroupId)>,
    /// Contacts to ask what they hold of a group, and only them: they're
    /// fetching this phone's messages right now.
    pub checks: Vec<(PublicKey, GroupId)>,
}

/// One phone.
pub struct Node {
    pub(crate) identity: Identity,
    pub(crate) store: Box<dyn Store>,
    pub(crate) pickle_key: [u8; 32],
    pub(crate) crypto: Sessions,
    pub(crate) device_keys: DeviceKeys,
    pub(crate) endpoint: Option<EndpointCert>,
    pub(crate) contacts: BTreeMap<PublicKey, Contact>,
    /// Former contacts: no longer contacts, but they may still ask about
    /// the groups they were left in.
    pub(crate) removed: BTreeMap<PublicKey, Removed>,
    /// Members who still have to hear that this phone left their group.
    pub(crate) farewells: BTreeSet<(GroupId, PublicKey)>,
    /// Up to which of an author's messages in a group the owner has read.
    pub(crate) read: BTreeMap<(GroupId, PublicKey), u64>,
    /// Up to which of this phone's messages in a group a member said they hold.
    pub(crate) holds: BTreeMap<(GroupId, PublicKey), u64>,
    /// Of the farewells, the ones the driver wasn't told about yet. Not saved.
    pub(crate) new_farewells: Vec<(GroupId, PublicKey)>,
    pub(crate) groups: BTreeMap<GroupId, Group>,
    /// This phone's own last message number in each group, kept durably
    /// and never lowered (K33).
    pub(crate) own_seq: BTreeMap<GroupId, u64>,
    /// Pairwise messages not yet delivered, per contact, by number (K28).
    pub(crate) outbox: BTreeMap<PublicKey, BTreeMap<u64, Direct>>,
    pub(crate) next_out: u64,
    /// Chat messages written but not sent yet, per group, by number.
    pub(crate) unsent: BTreeMap<GroupId, BTreeMap<u64, crate::unsent::Unsent>>,
    pub(crate) next_unsent: u64,
    /// Chats waiting for a member's phone to answer (ADR 0064).
    pub(crate) waiting_chats: BTreeMap<u64, crate::waiting_chat::WaitingChat>,
    pub(crate) next_waiting_chat: u64,
    /// Waiting chats made since this phone started, and their groups. Not saved.
    pub(crate) made_chats: BTreeMap<u64, GroupId>,
    /// Per author, the latest date of a message of theirs held back as from
    /// the future (K29, K120). Not saved.
    pub(crate) held_ahead: BTreeMap<PublicKey, u64>,
    /// Groups where an acknowledgement is owed, since when (K9). Not saved.
    pub(crate) ack_owed: BTreeMap<GroupId, u64>,
    /// Chat texts already decrypted (K39). Not saved.
    pub(crate) opened: crate::opened::Opened,
    /// Mail this phone holds for friends (ADR 0043 §8).
    pub(crate) mail: firl_mailbox::Holder<PublicKey, PublicKey>,
    /// Whether the held mail changed since it was last written.
    pub(crate) mail_dirty: bool,
    /// Who holds mail for whom, as agreed (ADR 0043 §1).
    pub(crate) relay: crate::relay::Relay,
    /// What waits, sealed, for contacts out of reach, by number.
    pub(crate) letters: BTreeMap<u64, crate::mailbox::Letter>,
    /// Deposits friends asked this phone to pass on. Not saved: the sender
    /// tries another way.
    pub(crate) passes: Vec<crate::mailbox::Pass>,
    /// This phone's deposits with a go-between, by hash. Not saved.
    pub(crate) passing: BTreeMap<[u8; 32], crate::mailbox::Passing>,
    /// Which go-between couldn't reach which holder, and when. Not saved.
    pub(crate) no_way: BTreeMap<(PublicKey, PublicKey), u64>,
    /// When a contact's holders were last tried. Not saved.
    pub(crate) mail_tried: BTreeMap<PublicKey, u64>,
    /// Dev builds only: what happened to mail here lately. Not saved.
    #[cfg(feature = "dev")]
    pub(crate) mail_log: crate::mail_log::MailLog,
    /// Counts the changes saved since this phone opened (K39). Not saved.
    pub(crate) revision: u64,
    /// Where this phone is woken, and the wake-up server's key (ADR 0046).
    pub(crate) push: Option<(firl_wake::PushAddress, firl_wake::ServerPublicKey)>,
    /// The sealed tokens contacts gave to wake their phones.
    pub(crate) wake_tokens: BTreeMap<PublicKey, Vec<u8>>,
    /// This phone's recovery cert (ADR 0023), once set up or recovered.
    pub(crate) my_recovery: Option<RecoveryCert>,
    /// The moves this phone made from old keys (ADR 0031, ADR 0047).
    pub(crate) my_moves: Vec<CarriedMove>,
    /// When a recovery with the words began on this phone.
    pub(crate) recovering_since: Option<u64>,
    /// The recovery secret during a recovery: in memory only, never saved.
    pub(crate) recovery_secret: Option<firl_crypto::recovery::RecoverySecret>,
    /// Contacts' recovery certs (from meetings and proofs).
    pub(crate) contact_recovery: BTreeMap<PublicKey, RecoveryCert>,
    /// A contact's newer recovery cert and when it arrived: it replaces the
    /// one above 48 hours later (ADR 0063).
    pub(crate) contact_recovery_next: BTreeMap<PublicKey, (RecoveryCert, u64)>,
    /// Contacts not yet handed this phone's latest recovery cert (ADR 0063).
    pub(crate) cert_owed: BTreeSet<PublicKey>,
    /// Three Amigos recovery, saved (ADR 0063).
    pub(crate) amigos: crate::vouch::Amigos,
    /// Words-and-friends recovery (ADR 0069): the owner's setup and the
    /// share this phone holds for others.
    pub(crate) words: crate::words::WordsState,
    /// Words-and-friends operations in progress (not saved).
    pub(crate) words_rt: crate::words::WordsRuntime,
    /// A friends-signed move away from this key, kept for the person to
    /// decide (K153, `own_move`); saved in the `me` table.
    pub(crate) own_move: Option<firl_protocol::records::KeyRotation>,
    /// The move the person kept: not asked about again, while it stays the
    /// same move (saved with `own_move`). A different move asks again.
    pub(crate) own_move_kept: Option<firl_protocol::records::KeyRotation>,
    /// The cancel this phone posted for its move, to publish in the vouched
    /// slots (K153); saved in the `me` table.
    pub(crate) own_cancel: Option<firl_protocol::records::KeyChangeCancel>,
    /// As a friend: new phones met whose owner said whose they are (new →
    /// lost key). In memory: a restart needs another word from the owner.
    pub(crate) vouch_open: BTreeMap<PublicKey, PublicKey>,
    /// As a contact: a vouched move found (lost key → its rotation), until
    /// the new phone answers.
    pub(crate) vouch_found: BTreeMap<PublicKey, firl_protocol::records::KeyRotation>,
    /// Contacts' moves from old keys, to carry into new groups.
    pub(crate) contact_moves: BTreeMap<PublicKey, Vec<CarriedMove>>,
    /// People who handed this recovered phone its old key, until their
    /// card is found.
    pub(crate) waiting: BTreeMap<PublicKey, crate::recovery::Waiting>,
    /// Moved cards found for contacts, until the hand-over is answered.
    /// Not saved.
    pub(crate) found: BTreeMap<PublicKey, crate::directory::Card>,
    #[cfg(feature = "dev")]
    pub(crate) meeting: Option<crate::meet::Pending>,
    /// The meeting by touch under way (ADR 0045). Not saved.
    pub(crate) touch_meeting: Option<crate::meeting::Meeting>,
    /// Handshakes finished since the phone was opened (ids for screens).
    pub(crate) meetings: u64,
    /// How the other phone's key attestation is checked at a meeting
    /// (ADR 0060). Not saved: set each time the phone opens.
    pub(crate) attestation: firl_meet::Attestation,
    /// The owner's name and photo, sent at meetings (ADR 0065). Not saved:
    /// the app keeps them and sets them each time the phone opens.
    pub(crate) profile: firl_meet::Profile,
    /// Contacts' photos, as they sent them at their last meeting (ADR 0065).
    pub(crate) photos: BTreeMap<PublicKey, Vec<u8>>,
}

impl Node {
    /// A new phone identity on an empty store.
    pub fn create(
        identity: Identity,
        store: Box<dyn Store>,
        pickle_key: [u8; 32],
        now: u64,
    ) -> Result<Node, NodeError> {
        let crypto = Sessions::new(identity.id());
        let device_keys = crypto
            .device_keys(now, |b| identity.sign(b))
            .map_err(|_| NodeError::Compose(ComposeError::Signing))?;
        let mut node = Node {
            identity,
            store,
            pickle_key,
            crypto,
            device_keys,
            endpoint: None,
            contacts: BTreeMap::new(),
            removed: BTreeMap::new(),
            farewells: BTreeSet::new(),
            new_farewells: Vec::new(),
            read: BTreeMap::new(),
            holds: BTreeMap::new(),
            groups: BTreeMap::new(),
            own_seq: BTreeMap::new(),
            outbox: BTreeMap::new(),
            next_out: 0,
            unsent: BTreeMap::new(),
            next_unsent: 0,
            waiting_chats: BTreeMap::new(),
            next_waiting_chat: 0,
            made_chats: BTreeMap::new(),
            ack_owed: BTreeMap::new(),
            opened: Default::default(),
            mail: firl_mailbox::Holder::new(firl_mailbox::Limits::default()),
            mail_dirty: false,
            relay: crate::relay::Relay::default(),
            letters: BTreeMap::new(),
            passes: Vec::new(),
            passing: BTreeMap::new(),
            no_way: BTreeMap::new(),
            mail_tried: BTreeMap::new(),
            #[cfg(feature = "dev")]
            mail_log: Default::default(),
            revision: 0,
            held_ahead: BTreeMap::new(),
            push: None,
            wake_tokens: BTreeMap::new(),
            my_recovery: None,
            my_moves: Vec::new(),
            recovering_since: None,
            recovery_secret: None,
            contact_recovery: BTreeMap::new(),
            contact_recovery_next: BTreeMap::new(),
            cert_owed: BTreeSet::new(),
            amigos: crate::vouch::Amigos::default(),
            words: crate::words::WordsState::default(),
            words_rt: crate::words::WordsRuntime::default(),
            own_move: None,
            own_move_kept: None,
            own_cancel: None,
            vouch_open: BTreeMap::new(),
            vouch_found: BTreeMap::new(),
            contact_moves: BTreeMap::new(),
            waiting: BTreeMap::new(),
            found: BTreeMap::new(),
            #[cfg(feature = "dev")]
            meeting: None,
            touch_meeting: None,
            meetings: 0,
            attestation: crate::meeting::default_attestation(),
            profile: firl_meet::Profile::default(),
            photos: BTreeMap::new(),
        };
        let c = Changes {
            device: true,
            sessions: true,
            ..Changes::default()
        };
        node.commit(c)?;
        Ok(node)
    }

    /// Loads a phone from its store (after the app restarts).
    pub fn open(
        identity: Identity,
        store: Box<dyn Store>,
        pickle_key: [u8; 32],
    ) -> Result<Node, LoadError> {
        persist::load(identity, store, pickle_key)
    }

    /// Writes `changes` in one batch.
    pub(crate) fn commit(&mut self, changes: Changes) -> Result<(), NodeError> {
        let mut batch = persist::batch(self, &changes);
        if self.mail_dirty {
            batch = persist::with_mail(self, batch);
        }
        self.store.write(batch)?;
        self.mail_dirty = false;
        self.revision += 1;
        Ok(())
    }

    /// Saves the held mail after it changed (ADR 0043 §8, K212).
    pub(crate) fn save_mail(&mut self) -> Result<(), NodeError> {
        self.mail_dirty = true;
        self.commit(Changes::default())
    }

    // ---------- queries ----------

    /// This phone's identity key.
    pub fn id(&self) -> PublicKey {
        self.identity.id()
    }

    /// This phone's signed encryption keys.
    pub fn device_keys(&self) -> &DeviceKeys {
        &self.device_keys
    }

    /// This phone's endpoint cert, once set.
    pub fn endpoint(&self) -> Option<&EndpointCert> {
        self.endpoint.as_ref()
    }

    /// Everyone this phone has met.
    pub fn contacts(&self) -> impl Iterator<Item = &Contact> {
        self.contacts.values()
    }

    /// One contact.
    pub fn contact(&self, id: PublicKey) -> Option<&Contact> {
        self.contacts.get(&id)
    }

    /// The contact whose certified endpoint is `endpoint`.
    pub fn contact_by_endpoint(&self, endpoint: &[u8; 32]) -> Option<&Contact> {
        self.contacts
            .values()
            .find(|c| c.endpoint.as_ref().is_some_and(|e| &e.endpoint == endpoint))
    }

    /// The groups on this phone.
    pub fn groups(&self) -> impl Iterator<Item = (&GroupId, &Group)> {
        self.groups.iter()
    }

    /// One group.
    pub fn group(&self, id: GroupId) -> Option<&Group> {
        self.groups.get(&id)
    }

    /// Contacts with undelivered pairwise messages.
    pub fn outbox_peers(&self) -> Vec<PublicKey> {
        self.outbox
            .iter()
            .filter(|(_, m)| !m.is_empty())
            .map(|(p, _)| *p)
            .collect()
    }

    /// The undelivered pairwise messages for `peer`, oldest first, with
    /// their outbox numbers (pass to [`Node::delivered`]).
    pub fn outbox_for(&self, peer: PublicKey) -> Vec<(u64, Direct)> {
        self.outbox
            .get(&peer)
            .map(|m| m.iter().map(|(n, d)| (*n, d.clone())).collect())
            .unwrap_or_default()
    }

    /// Goes up whenever a change is saved, never on reads. The driver tells
    /// listeners when it moved (K39); its value means nothing across
    /// restarts.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The chat lines of `group`, in the group's (causal) order, decrypted where
    /// this phone has the key. Each message is decrypted once and kept in
    /// memory (K39).
    pub fn messages(&mut self, group: GroupId) -> Result<Vec<ChatLine>, NodeError> {
        let g = self.groups.get(&group).ok_or(NodeError::UnknownGroup)?;
        // The group's deterministic order: causal, the same on every phone.
        let place: BTreeMap<(PublicKey, u64), usize> = g
            .order()
            .into_iter()
            .enumerate()
            .map(|(i, k)| (k, i))
            .collect();
        let mut lines = Vec::new();
        for (author, seq, sealed) in g.chats() {
            let sent_at = g.range(author, seq, seq).first().map_or(0, |e| e.sent_at);
            let text = self
                .opened
                .open(&mut self.crypto, group, author, seq, sealed);
            lines.push(ChatLine {
                author,
                seq,
                sent_at,
                text,
            });
        }
        lines.sort_by_key(|l| place.get(&(l.author, l.seq)).copied().unwrap_or(usize::MAX));
        Ok(lines)
    }

    // ---------- network identity ----------

    /// Sets (or replaces) this phone's certified network endpoint.
    pub fn set_endpoint(
        &mut self,
        endpoint: [u8; 32],
        relay: Option<String>,
        now: u64,
    ) -> Result<&EndpointCert, NodeError> {
        let id = self.identity.clone();
        let cert = EndpointCert::sign(id.id(), endpoint, relay, now, |b| id.sign(b))
            .map_err(|_| NodeError::Compose(ComposeError::Signing))?;
        self.endpoint = Some(cert);
        let c = Changes {
            endpoint: true,
            ..Changes::default()
        };
        self.commit(c)?;
        Ok(self.endpoint.as_ref().expect("just set"))
    }

    /// Checks the first packet of an incoming connection from `endpoint`:
    /// a valid cert from a contact (or from someone mid-meeting, dev only)
    /// whose certified endpoint is the one calling. Returns who it is.
    /// While a recovery is open, anyone may call, but only to hand over
    /// the old key (ADR 0047).
    pub fn accept_cert(&mut self, endpoint: &[u8; 32], cert: &EndpointCert) -> Option<PublicKey> {
        if cert.verify().is_err() || &cert.endpoint != endpoint {
            return None;
        }
        #[cfg(feature = "dev")]
        if self.meeting_with(cert) {
            return Some(cert.identity);
        }
        let known = self.knows(cert.identity);
        if !known && self.welcomes_handovers() {
            // Someone who may have met this phone's old key (ADR 0047):
            // they may only hand it over (see `handle`).
            return Some(cert.identity);
        }
        let contact = match self.contacts.get_mut(&cert.identity) {
            Some(c) => c,
            None => &mut self.removed.get_mut(&cert.identity)?.contact,
        };
        // A newer cert from a contact replaces the one they gave before.
        let newer = contact
            .endpoint
            .as_ref()
            .is_none_or(|old| cert.created_at > old.created_at);
        if newer {
            contact.endpoint = Some(cert.clone());
            let mut c = Changes::default();
            c.contacts.insert(cert.identity);
            if self.commit(c).is_err() {
                return None;
            }
        }
        self.reach(cert.identity)
            .is_some_and(|e| &e.endpoint == endpoint)
            .then_some(cert.identity)
    }

    // ---------- pairwise messages ----------

    /// Adds `d` to the outbox (saved by the caller's commit). Returns its number.
    pub(crate) fn queue(&mut self, d: Direct, c: &mut Changes, out: &mut Outgoing) -> u64 {
        let n = self.next_out;
        self.next_out += 1;
        out.directs_for.insert(d.to);
        c.outbox_put.push((d.to, n));
        self.outbox.entry(d.to).or_default().insert(n, d);
        n
    }

    /// Outbox messages `numbers` reached `peer`: drop them.
    pub fn delivered(&mut self, peer: PublicKey, numbers: &[u64]) -> Result<(), NodeError> {
        let mut c = Changes::default();
        if let Some(m) = self.outbox.get_mut(&peer) {
            for n in numbers {
                if m.remove(n).is_some() {
                    c.outbox_delete.push((peer, *n));
                }
            }
        }
        self.commit(c)
    }

    /// Sets up a pairwise session with a new contact (the side with the
    /// smaller key starts) and queues the Hello. Returns the Hello and its
    /// outbox number, if this phone started one.
    pub(crate) fn pair(
        &mut self,
        peer: PublicKey,
        c: &mut Changes,
        out: &mut Outgoing,
    ) -> Option<(u64, Direct)> {
        let mut started = None;
        if self.id() < peer && !self.crypto.has_session(peer) {
            if let Ok(hello) = self.crypto.start(peer) {
                let n = self.queue(hello.clone(), c, out);
                started = Some((n, hello));
                for share in self.crypto.reshare(peer) {
                    self.queue(share, c, out);
                }
            }
            c.sessions = true;
        }
        started
    }

    /// Takes a pairwise message from `from`: a Hello's reply and the keys
    /// owed to them are queued (K22). Saved by the caller's commit.
    pub(crate) fn take_direct(
        &mut self,
        from: PublicKey,
        d: &Direct,
        now: u64,
        c: &mut Changes,
        out: &mut Outgoing,
    ) {
        if d.from != from {
            return;
        }
        if let Ok(received) = self.crypto.receive(d) {
            self.take_received(from, received, now, c, out);
        }
        c.sessions = true;
    }

    /// Acts on what a pairwise message from `from` said.
    pub(crate) fn take_received(
        &mut self,
        from: PublicKey,
        received: Received,
        now: u64,
        c: &mut Changes,
        out: &mut Outgoing,
    ) {
        match received {
            Received::Hello { reply } => {
                if let Some(r) = reply {
                    self.queue(r, c, out);
                }
                // A new session: keys owed to them go out now (K22).
                for share in self.crypto.reshare(from) {
                    self.queue(share, c, out);
                }
                self.greet(from, c, out);
            }
            Received::Relay(note) => self.take_note(from, note, now, c, out),
            // Kept by the sessions; a sync reply counts only as an answer.
            Received::GroupKey { .. } | Received::Sync { .. } => {}
        }
    }

    // ---------- answering other phones ----------

    /// Answers a packet from contact `from` (already authenticated by
    /// [`Node::accept_cert`]). Saves before answering. Groups this phone
    /// should sync now (it was poked) are added to `to_sync`.
    pub fn handle(
        &mut self,
        from: PublicKey,
        packet: Packet,
        now: u64,
        to_sync: &mut Vec<(GroupId, PublicKey)>,
    ) -> Result<(Packet, Outgoing), NodeError> {
        let mut out = Outgoing::default();
        // A hand-over of this recovered phone's old key (ADR 0047), from
        // anyone who can prove they met it.
        if let Packet::Proofs(p) = &packet {
            // A contact's newer recovery cert (ADR 0063), outside a recovery.
            if !self.welcomes_handovers() && self.contacts.contains_key(&from) {
                self.learn_recovery(from, &p.recovery, now);
                return Ok((Packet::Ack, out));
            }
            return Ok((self.on_handover(from, p, now)?, out));
        }
        #[cfg(feature = "dev")]
        if let Packet::Meet {
            sig,
            device_keys,
            cert,
        } = packet
        {
            let (answer, _) = self.on_meet(sig, device_keys, cert, now, &mut out)?;
            return Ok((answer, out));
        }
        // Words-and-friends recovery (ADR 0069): a recovering phone is not a
        // contact, so these asks are judged inside (contact, help screen).
        // Recovery asks are only answered inside a confirmed meeting (ADR 0069):
        // handle() refuses them, and the hold step, always.
        if let Packet::WordsAsk {
            purpose: WordsPurpose::Recover,
            ..
        }
        | Packet::WordsKeyAsk {
            purpose: WordsPurpose::Recover,
            ..
        }
        | Packet::WordsHoldAsk { .. } = packet
        {
            return Ok((Packet::Refused, out));
        }
        if let Packet::WordsKeyAsk {
            purpose,
            owner,
            salt,
        } = packet
        {
            return Ok((self.words_on_key_ask(from, purpose, owner, &salt, now), out));
        }
        if let Packet::WordsAsk {
            purpose,
            owner,
            kind,
            point,
            salt,
        } = packet
        {
            let answer = self.words_on_ask(from, purpose, owner, kind, point, salt, now)?;
            return Ok((answer, out));
        }
        // A removed contact gets what's needed to hear that this phone left
        // (a session, the groups they're still in) and nothing else.
        let contact = self.contacts.contains_key(&from);
        if !contact && (!self.knows(from) || matches!(packet, Packet::ProofsAsk { .. })) {
            return Ok((Packet::Refused, out));
        }
        self.heard_from(from, now);
        let answer = match packet {
            Packet::Direct(d) if d.from == from => {
                let mut c = Changes::default();
                self.take_direct(from, &d, now, &mut c, &mut out);
                self.commit(c)?;
                Packet::Ack
            }
            Packet::Ask { group, request } => {
                let Some(g) = self.groups.get(&group) else {
                    return Ok((Packet::Refused, out));
                };
                let Ok(req) = decode_canonical::<Request>(&request) else {
                    return Ok((Packet::Refused, out));
                };
                let reply = respond(g, from, &req);
                let check = contact && self.may_hold_more(group, from, &req, &reply);
                match seal_reply(&mut self.crypto, from, group, &reply) {
                    Ok(sealed) => {
                        // Sealing moved the ratchet: saved before the
                        // reply leaves (K32).
                        let mut c = Changes {
                            sessions: true,
                            ..Changes::default()
                        };
                        // They're fetching this phone's leaving.
                        if self.owes_farewell(group, from) {
                            self.farewells.remove(&(group, from));
                            c.farewells.insert((group, from));
                        }
                        self.commit(c)?;
                        if check {
                            out.checks.push((from, group));
                        }
                        Packet::Reply { group, sealed }
                    }
                    Err(_) => Packet::Refused,
                }
            }
            Packet::Poke { group } => {
                let me = self.id();
                let g = self.groups.get(&group);
                // Only contacts can bring news of a group this phone isn't
                // in (an invitation).
                if contact || g.is_some_and(|g| g.is_active(me)) {
                    to_sync.push((group, from));
                }
                // They count this phone in, though it left: tell them.
                if g.is_some_and(|g| g.was_named(me) && !g.is_active(me) && g.is_active(from)) {
                    self.owe_farewell(group, from);
                }
                Packet::Ack
            }
            Packet::ProofsAsk { members } => Packet::Proofs(self.proofs_for(&members)),
            // Three Amigos recovery (ADR 0063), between people who met.
            Packet::LostCert(cert) if contact => self.on_lost_cert(from, cert),
            Packet::VouchAsk(body) if contact => self.on_vouch_ask(from, body, now)?,
            Packet::MoveHint { old } => self.on_move_hint(from, old),
            Packet::WordsStore(copy) if contact => self.words_on_store(from, copy, now)?,
            Packet::Vouched(rotation) if contact => self.on_vouched(from, rotation, now),
            // Friend mailboxes (ADR 0043 §8), between people who met.
            p @ (Packet::MailboxDeposit { .. }
            | Packet::MailboxPass { .. }
            | Packet::MailboxPassed { .. }
            | Packet::MailboxFetch { .. }
            | Packet::MailboxAck { .. })
                if contact =>
            {
                self.on_mail_packet(from, p, now)
            }
            _ => Packet::Refused,
        };
        Ok((answer, out))
    }

    /// The mail kept for `slot`, oldest first, up to [`MAILBOX_ANSWER_BYTES`]
    /// so the answer fits one packet. The rest waits for the next pick-up.
    pub(crate) fn mail_for_pickup(
        &mut self,
        now: u64,
        slot: &PublicKey,
    ) -> Vec<firl_protocol::records::MailboxBlob> {
        let mut total = 0;
        let mut out = Vec::new();
        self.expire_mail(now);
        for (id, sealed) in self.mail.fetch(now, slot) {
            if total + sealed.len() > MAILBOX_ANSWER_BYTES {
                break;
            }
            total += sealed.len();
            out.push(firl_protocol::records::MailboxBlob { id, sealed });
        }
        out
    }

    /// The MetCerts between this phone and `members` (only those), this
    /// phone's recovery cert and its moves from old keys (so MetCerts made
    /// with an old key count, ADR 0031).
    pub fn proofs_for(&self, members: &[PublicKey]) -> ProofSet {
        ProofSet {
            certs: self
                .contacts
                .values()
                .filter(|c| members.contains(&c.id()))
                .map(|c| c.cert.clone())
                .collect(),
            recovery: self.my_recovery.iter().cloned().collect(),
            moves: self.my_moves.clone(),
            ..ProofSet::default()
        }
    }

    /// [`Node::proofs_for`], plus what this phone knows of `members` (their
    /// recovery certs and moves), for a group it starts itself.
    fn own_proofs(&self, members: &[PublicKey]) -> ProofSet {
        let mut p = self.proofs_for(members);
        for m in members {
            p.recovery.extend(self.contact_recovery.get(m).cloned());
            p.moves
                .extend(self.contact_moves.get(m).into_iter().flatten().cloned());
        }
        p
    }

    // ---------- groups ----------

    /// What to ask `newcomer` before adding them to `group`: their
    /// MetCerts with the current members (send it to the newcomer).
    pub fn add_proofs_ask(&self, group: GroupId) -> Option<Packet> {
        let members = self.groups.get(&group)?.active_members();
        Some(Packet::ProofsAsk { members })
    }

    /// Starts a group with `members` (contacts). `proofs`: what each member
    /// handed over (their MetCerts with the others), plus this phone's own.
    pub fn create_group(
        &mut self,
        name: &str,
        members: &[PublicKey],
        mut proofs: Vec<ProofSet>,
        now: u64,
    ) -> Result<(GroupId, Outgoing), NodeError> {
        if members.iter().any(|m| !self.contacts.contains_key(m)) {
            return Err(NodeError::NotAContact);
        }
        proofs.push(self.own_proofs(members));
        let all = merge(proofs);
        let name = crate::names::clean(name);
        let (group, env) = replica::create(&self.identity, &name, members.to_vec(), all, now)?;
        let id = group.id();
        self.groups.insert(id, group);
        self.own_seq.insert(id, 1);
        let mut c = Changes::default();
        c.messages.push(env);
        c.own_seq.insert(id);
        self.commit(c)?;
        let out = Outgoing {
            pokes: members.iter().map(|m| (*m, id)).collect(),
            ..Outgoing::default()
        };
        Ok((id, out))
    }

    /// Adds `newcomer` (a contact) to `group`, with the proofs they handed
    /// over. Everyone in the group is poked, the newcomer included.
    pub fn add_member(
        &mut self,
        group: GroupId,
        newcomer: PublicKey,
        proofs: ProofSet,
        now: u64,
    ) -> Result<Outgoing, NodeError> {
        if !self.contacts.contains_key(&newcomer) {
            return Err(NodeError::NotAContact);
        }
        let g = self.groups.get(&group).ok_or(NodeError::UnknownGroup)?;
        let body = replica::add_body(g, newcomer, proofs)
            .map_err(|r| NodeError::Compose(ComposeError::Rules(r)))?;
        self.post(group, body, now)?;
        Ok(self.poke_all(group))
    }

    /// Writes `body` into `group` as this phone's next message and saves it.
    pub(crate) fn post(
        &mut self,
        group: GroupId,
        body: Body,
        now: u64,
    ) -> Result<Envelope, NodeError> {
        self.post_with(group, body, now, Changes::default())
    }

    /// [`Node::post`], writing `c` in the same batch as the message.
    pub(crate) fn post_with(
        &mut self,
        group: GroupId,
        body: Body,
        now: u64,
        mut c: Changes,
    ) -> Result<Envelope, NodeError> {
        let own = self.own_seq.get(&group).copied().unwrap_or(0);
        let g = self.groups.get_mut(&group).ok_or(NodeError::UnknownGroup)?;
        if g.last_seq(self.identity.id()) < own {
            return Err(NodeError::Behind);
        }
        let before = g.clone();
        let env = replica::compose(g, &self.identity, own, now, body)?;
        self.own_seq.insert(group, env.seq);
        // It saw everything, so it acknowledges every change too (K9).
        let acked = self.ack_owed.remove(&group);
        c.messages.push(env.clone());
        c.own_seq.insert(group);
        if let Err(e) = self.commit(c) {
            // Not saved, and nobody was told: as if it was never written.
            // Otherwise the next try would send it a second time.
            self.groups.insert(group, before);
            self.own_seq.insert(group, own);
            self.ack_owed.extend(acked.map(|since| (group, since)));
            return Err(e);
        }
        Ok(env)
    }

    /// Are this phone and contact `peer` both active members of `group`?
    pub(crate) fn shares(&self, group: GroupId, peer: PublicKey) -> bool {
        self.knows(peer)
            && self
                .groups
                .get(&group)
                .is_some_and(|g| g.is_active(self.id()) && g.is_active(peer))
    }

    /// Pokes every other active member of `group` who is a contact; nobody
    /// if this phone isn't an active member (it has no news for them).
    pub(crate) fn poke_all(&self, group: GroupId) -> Outgoing {
        let me = self.id();
        let pokes = self
            .groups
            .get(&group)
            .filter(|g| g.is_active(me))
            .map(|g| g.active_members())
            .unwrap_or_default()
            .into_iter()
            .filter(|m| *m != me && self.contacts.contains_key(m))
            .map(|m| (m, group))
            .collect();
        Outgoing {
            pokes,
            ..Outgoing::default()
        }
    }

    /// Posts a chat message: encrypted for the group's active members, new
    /// session keys queued over Olm. Sync first (the driver does, K21).
    pub fn send(&mut self, group: GroupId, text: &str, now: u64) -> Result<Outgoing, NodeError> {
        check_length(text)?;
        self.send_with(group, text, now, Changes::default())
    }

    /// [`Node::send`], also writing `extra` with the message itself, so both
    /// are saved or neither is. The length is checked before, by whoever
    /// takes the text: a message queued under an older, longer limit must
    /// still go out, not hold up those after it.
    pub(crate) fn send_with(
        &mut self,
        group: GroupId,
        text: &str,
        now: u64,
        extra: Changes,
    ) -> Result<Outgoing, NodeError> {
        let g = self.groups.get(&group).ok_or(NodeError::UnknownGroup)?;
        if !g.is_active(self.id()) {
            return Err(NodeError::Compose(ComposeError::Rules(
                firl_rules::Reject::NotMember(self.id()),
            )));
        }
        if g.last_seq(self.id()) < self.own_seq.get(&group).copied().unwrap_or(0) {
            return Err(NodeError::Behind);
        }
        let readers = g.active_members().into_iter().collect();
        let sealing = self.crypto.seal(group, &readers, now, text.as_bytes());
        let mut out = self.poke_all(group);
        let mut c = Changes::default();
        for d in sealing.shares {
            self.queue(d, &mut c, &mut out);
        }
        c.sessions = true;
        // Keys and the outbox are saved before the message exists (K28/K32).
        self.commit(c)?;
        self.post_with(group, Body::Chat(sealing.sealed), now, extra)?;
        Ok(out)
    }

    /// When [`Node::tick`] has something to do next without news: the
    /// earliest owed acknowledgement (`now` for one not counted yet).
    /// `None`: nothing until something changes (K39).
    pub fn tick_due(&self, now: u64) -> Option<u64> {
        let me = self.id();
        let acks = self
            .groups
            .iter()
            .filter(|(_, g)| g.is_active(me) && g.needs_ack(me))
            .map(|(id, _)| {
                self.ack_owed
                    .get(id)
                    .map_or(now, |since| since.saturating_add(ACK_DELAY_SECS))
            });
        let words = self.groups.keys().filter_map(|id| self.words_due(*id, now));
        acks.chain(words).min()
    }

    /// The words moves this phone still owes in `group` (ADR 0069, K220),
    /// as `KeyChange`s to post now: its own sighting of each waiting move,
    /// and the apply 48 hours after that sighting, unless the old key
    /// cancelled.
    fn words_actions(&self, group: GroupId, now: u64) -> Vec<KeyChange> {
        let me = self.id();
        let Some(g) = self.groups.get(&group).filter(|g| g.is_active(me)) else {
            return Vec::new();
        };
        g.words_awaiting()
            .into_iter()
            .filter(|w| w.old != me && w.new != me)
            .filter(|w| g.is_active(w.old) && g.status(w.new).is_none())
            .filter_map(|w| match g.words_seen_by(me, w.of) {
                None => Some(KeyChange::WordsSeen(w.of)),
                Some(seen)
                    if now >= seen.saturating_add(SOCIAL_RECOVERY_DELAY_SECS)
                        && !g.cancelled_since(w.old, w.created_at) =>
                {
                    Some(KeyChange::WordsApply(w.of))
                }
                Some(_) => None,
            })
            .collect()
    }

    /// What this phone can tell about a words move waiting in `group` (ADR
    /// 0069, K220). Read only: no record or rule changes. A phone that isn't
    /// back in the group yet knows nothing, and reports `NotInGroup`.
    pub fn group_words_wait(&self, group: GroupId) -> WordsWait {
        let me = self.id();
        let Some(g) = self.groups.get(&group).filter(|g| g.is_active(me)) else {
            return WordsWait::NotInGroup;
        };
        let mut earliest: Option<u64> = None;
        let mut waiting = false;
        for w in g.words_awaiting() {
            if w.old == me || w.new == me || !g.is_active(w.old) || g.status(w.new).is_some() {
                continue;
            }
            if g.cancelled_since(w.old, w.created_at) {
                continue;
            }
            waiting = true;
            for m in g.membership_heads().keys() {
                if let Some(seen) = g.words_seen_by(*m, w.of) {
                    earliest = Some(earliest.map_or(seen, |e| e.min(seen)));
                }
            }
        }
        match (waiting, earliest) {
            (false, _) => WordsWait::None,
            (true, None) => WordsWait::AwaitingSighting,
            (true, Some(seen)) => WordsWait::Until(seen.saturating_add(SOCIAL_RECOVERY_DELAY_SECS)),
        }
    }

    /// When [`Node::words_actions`] next has something to post in `group`:
    /// now for a new sighting, 48 hours after this phone's sighting for the
    /// apply, `None` when nothing is owed.
    fn words_due(&self, group: GroupId, now: u64) -> Option<u64> {
        let me = self.id();
        let g = self.groups.get(&group).filter(|g| g.is_active(me))?;
        g.words_awaiting()
            .into_iter()
            .filter(|w| w.old != me && w.new != me)
            .filter(|w| g.is_active(w.old) && g.status(w.new).is_none())
            .filter(|w| !g.cancelled_since(w.old, w.created_at))
            .map(|w| {
                g.words_seen_by(me, w.of)
                    .map_or(now, |seen| seen.saturating_add(SOCIAL_RECOVERY_DELAY_SECS))
            })
            .min()
    }

    /// Posts the `Seen`s that have come due (K9). Call now and then.
    pub fn tick(&mut self, now: u64) -> Result<Outgoing, NodeError> {
        let me = self.id();
        let mut out = Outgoing::default();
        self.post_unfriends(now);
        let groups: Vec<GroupId> = self.groups.keys().copied().collect();
        for group in groups {
            let owed = self.groups[&group].is_active(me) && self.groups[&group].needs_ack(me);
            if !owed {
                self.ack_owed.remove(&group);
                continue;
            }
            let since = *self.ack_owed.entry(group).or_insert(now);
            if now >= since.saturating_add(ACK_DELAY_SECS)
                && self.post(group, Body::Seen, now).is_ok()
            {
                out.pokes.extend(self.poke_all(group).pokes);
            }
        }
        // Words moves (ADR 0069, K220): sight each one, and apply it 48 hours
        // after this phone's own sighting.
        let groups: Vec<GroupId> = self.groups.keys().copied().collect();
        for group in groups {
            for change in self.words_actions(group, now) {
                if self.post(group, Body::KeyChange(change), now).is_ok() {
                    out.pokes.extend(self.poke_all(group).pokes);
                }
            }
        }
        Ok(out)
    }

    // ---------- sync ----------

    /// Starts syncing `group` with its members who are contacts; `via` is
    /// asked too (e.g. the contact who poked about a group this phone
    /// doesn't have yet).
    pub fn begin_sync(&mut self, group: GroupId, via: Option<PublicKey>) -> SyncRun {
        let me = self.id();
        let members = self
            .groups
            .entry(group)
            .or_insert_with(|| Group::new(group))
            .active_members();
        let mut peers: Vec<PublicKey> = members
            .into_iter()
            .filter(|m| *m != me && (self.contacts.contains_key(m) || self.shares(group, *m)))
            .collect();
        if let Some(v) = via.filter(|v| !peers.contains(v) && self.knows(*v)) {
            peers.insert(0, v);
        }
        self.sync_run(group, peers)
    }

    /// Starts syncing `group` with contact `peer` only.
    pub fn begin_sync_from(&mut self, group: GroupId, peer: PublicKey) -> SyncRun {
        let known = self.knows(peer);
        self.sync_run(group, known.then_some(peer).into_iter().collect())
    }

    fn sync_run(&mut self, group: GroupId, peers: Vec<PublicKey>) -> SyncRun {
        let g = self
            .groups
            .entry(group)
            .or_insert_with(|| Group::new(group));
        SyncRun {
            group,
            planner: Planner::new(firl_engine::sync::VersionVector(g.version_vector())),
            to_ask: peers.into(),
            queue: VecDeque::new(),
            in_flight: BTreeMap::new(),
            next_ticket: 0,
            report: SyncReport::default(),
        }
    }

    /// Handles the answer to the request [`SyncRun::next_request`] gave (`None`:
    /// the peer couldn't be reached). Saves what arrived before returning.
    pub fn on_sync_reply(
        &mut self,
        run: &mut SyncRun,
        answer: Option<Packet>,
        now: u64,
    ) -> Result<(), NodeError> {
        let ticket = *run.in_flight.keys().next().expect("a request was sent");
        self.on_answer(run, ticket, answer, now)
    }

    /// Handles the answer to request `ticket` of [`SyncRun::start`] (`None`:
    /// the peer couldn't be reached), in the order answers arrive. Saves
    /// what arrived before returning. An unknown ticket changes nothing.
    pub fn on_answer(
        &mut self,
        run: &mut SyncRun,
        ticket: u64,
        answer: Option<Packet>,
        now: u64,
    ) -> Result<(), NodeError> {
        let Some((peer, fetch)) = run.in_flight.remove(&ticket) else {
            return Ok(());
        };
        let group = run.group;
        let sealed = match answer {
            Some(Packet::Reply { group: g, sealed }) if g == group => sealed,
            other => {
                run.report.failed.push(peer);
                if other.is_none() {
                    run.report.unreachable.push(peer);
                }
                if fetch.is_some() {
                    run.queue.extend(run.planner.on_peer_failed(peer));
                }
                return Ok(());
            }
        };
        let opened = open_reply(&mut self.crypto, peer, group, &sealed);
        let mut c = Changes {
            sessions: true,
            ..Changes::default()
        };
        let Ok(resp) = opened else {
            run.report.failed.push(peer);
            if fetch.is_some() {
                run.queue.extend(run.planner.on_peer_failed(peer));
            }
            return self.commit(c);
        };
        let me = self.id();
        // A sync of the same group that ended meanwhile may have dropped the
        // empty copy (see `finish_sync`).
        let g = self
            .groups
            .entry(group)
            .or_insert_with(|| Group::new(group));
        match (resp, fetch) {
            (Response::Summary(summary), None) => {
                run.report.responders.push(peer);
                self.note_holds(group, peer, &summary, &mut c);
                run.queue.extend(run.planner.on_summary(peer, summary));
            }
            (Response::Denied { proof }, _) => {
                run.report.failed.push(peer);
                let before: BTreeSet<_> = g.envelopes().map(|e| (e.author, e.seq)).collect();
                if learn_exit(g, me, proof, now) {
                    run.report.out = true;
                }
                c.messages.extend(
                    g.envelopes()
                        .filter(|e| !before.contains(&(e.author, e.seq)))
                        .cloned(),
                );
            }
            (Response::Messages(msgs), Some(f)) => {
                let mut got_all = msgs.len() as u64 == f.to - f.from + 1;
                for m in msgs {
                    if m.author != f.author || m.seq < f.from || m.seq > f.to {
                        got_all = false;
                        continue;
                    }
                    let (author, seq) = (m.author, m.seq);
                    match self.take_message(m, now, &mut c) {
                        Taken::Stored => {
                            run.planner.on_received(author, seq);
                            run.report.received += 1;
                        }
                        Taken::TooEarly => run.report.too_early += 1,
                        Taken::TurnedAway => run.report.turned_away += 1,
                        Taken::Rejected => {
                            got_all = false;
                            run.report.rejected += 1;
                        }
                    }
                }
                if !got_all {
                    run.queue.extend(run.planner.on_peer_failed(peer));
                }
            }
            _ => run.report.failed.push(peer),
        }
        self.commit(c)
    }

    /// Puts one message someone sent into its group, if it may go in. Saved
    /// by the caller's commit; the rules decide if it counts.
    pub(crate) fn take_message(&mut self, m: Envelope, now: u64, c: &mut Changes) -> Taken {
        let g = self
            .groups
            .entry(m.group)
            .or_insert_with(|| Group::new(m.group));
        match admit(g, &m, now) {
            Ok(()) => {}
            Err(Refused::FromTheFuture) => {
                let latest = self.held_ahead.entry(m.author).or_default();
                *latest = (*latest).max(m.sent_at);
                return Taken::TooEarly;
            }
            Err(Refused::PendingFull) => return Taken::TurnedAway,
        }
        let (author, seq) = (m.author, m.seq);
        let result = g.insert(m.clone());
        if result.is_ok() || g.has(author, seq) || g.is_pending(author, seq) {
            c.messages.push(m);
            Taken::Stored
        } else {
            Taken::Rejected
        }
    }

    /// How far this phone's clock seems behind, in seconds (K120): messages
    /// from at least two people are held back as dated after `now` plus
    /// the allowed lead (K29). One person's clock alone proves nothing.
    /// `None` once the clock caught up (or was put right).
    pub fn clock_behind(&self, now: u64) -> Option<u64> {
        let limit = now.saturating_add(firl_engine::sync::MAX_AHEAD_SECS);
        let mut leads: Vec<u64> = self
            .held_ahead
            .values()
            .filter(|at| **at > limit)
            .map(|at| at - now)
            .collect();
        leads.sort_unstable();
        (leads.len() >= 2).then(|| leads[0])
    }

    /// Ends a sync: a group this phone turned out not to be in (an empty
    /// copy made for a poke) is dropped; an owed acknowledgement starts its
    /// wait (K9).
    pub fn finish_sync(&mut self, run: SyncRun, now: u64) -> SyncReport {
        self.after_messages(run.group, now);
        run.report
    }

    /// What follows once messages of `group` arrived ([`Node::finish_sync`]).
    pub(crate) fn after_messages(&mut self, group: GroupId, now: u64) {
        let me = self.id();
        if let Some(g) = self.groups.get(&group) {
            if g.envelopes().next().is_none() {
                self.groups.remove(&group);
            } else if g.is_active(me) && g.needs_ack(me) {
                self.ack_owed.entry(group).or_insert(now);
            }
        }
        self.learn_unfriends(group);
        // Someone may have put this phone in a group with a removed person.
        self.post_unfriends(now);
    }

    /// A fresh random pickle key (the app keeps it with the database key).
    pub fn new_pickle_key() -> [u8; 32] {
        random_bytes()
    }
}

/// All proofs in one set (duplicates are filtered by the rules' helpers).
fn merge(sets: Vec<ProofSet>) -> ProofSet {
    let mut all = ProofSet::default();
    for s in sets {
        all.certs.extend(s.certs);
        all.guardians.extend(s.guardians);
        all.approvals.extend(s.approvals);
        all.recovery.extend(s.recovery);
        all.moves.extend(s.moves);
    }
    all
}

#[cfg(all(test, feature = "dev"))]
pub(crate) mod tests {
    use super::*;
    use firl_ports::{MemoryStore, SoftwareSigner};
    use std::sync::Arc;

    const NOW: u64 = 1_800_000_000;

    pub(crate) fn phone(i: u8) -> Node {
        let identity = Identity::new(Arc::new(SoftwareSigner::generate()));
        let store = Box::new(MemoryStore::new());
        let mut n = Node::create(identity, store, Node::new_pickle_key(), NOW).unwrap();
        n.set_endpoint([i; 32], None, NOW).unwrap();
        n
    }

    /// A phone in a group with one contact, and who that is.
    pub(crate) fn node_in_a_group() -> (Node, GroupId, PublicKey) {
        let (mut a, mut b) = (phone(1), phone(2));
        let (code_a, code_b) = (a.meet_code(NOW).unwrap(), b.meet_code(NOW).unwrap());
        b.scan(&code_a, NOW).unwrap();
        let (_, meet) = a.scan(&code_b, NOW).unwrap();
        let (answer, _) = b.handle(a.id(), meet, NOW, &mut Vec::new()).unwrap();
        a.meet_answer(answer, NOW).unwrap().expect("met");
        let (g, _) = a.create_group("pals", &[b.id()], Vec::new(), NOW).unwrap();
        (a, g, b.id())
    }

    /// K39: a chat is decrypted once, then read from memory; reading it
    /// saves nothing, so it doesn't wake the app's background work.
    #[test]
    fn chat_texts_are_decrypted_once_k39() {
        let (mut a, g, _) = node_in_a_group();
        a.send(g, "one", NOW + 1).unwrap();
        a.send(g, "two", NOW + 2).unwrap();
        assert_eq!(a.opened.len(), 0);
        let first = a.messages(g).unwrap();
        assert_eq!(a.opened.len(), 2);
        let texts: Vec<_> = first.iter().map(|l| l.text.clone()).collect();
        assert_eq!(texts, [Some("one".into()), Some("two".into())]);
        let revision = a.revision();
        assert_eq!(a.messages(g).unwrap(), first);
        a.summary(g).unwrap();
        assert_eq!(a.opened.len(), 2);
        assert_eq!(a.revision(), revision, "reading saves nothing");
        a.send(g, "three", NOW + 3).unwrap();
        assert!(a.revision() > revision, "a change is counted");
    }

    /// Review of K36, 4: someone who left a group has no news for it.
    #[test]
    fn a_phone_that_left_a_group_pokes_nobody_about_it() {
        let (mut a, g, b) = node_in_a_group();
        assert_eq!(a.poke_all(g).pokes, vec![(b, g)]);
        a.post(g, Body::Leave, NOW + 1).unwrap();
        assert!(!a.group(g).unwrap().is_active(a.id()));
        assert!(a.poke_all(g).pokes.is_empty());
    }
}

/// A group's words-move wait, as this phone can tell it (ADR 0069, K220).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WordsWait {
    /// This phone isn't an active member of the group, so it knows nothing.
    NotInGroup,
    /// No words move is waiting in the group.
    None,
    /// A move waits, and no member's sighting of it is known on this phone:
    /// it waits for someone in the group to come online.
    AwaitingSighting,
    /// A move waits; the earliest known sighting lets it apply at this time
    /// (unix seconds, as the sent times in the group read).
    Until(u64),
}
