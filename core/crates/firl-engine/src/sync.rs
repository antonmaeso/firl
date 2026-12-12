//! Catching up after being offline.
//!
//! 1. Ping every reachable member with `Request::Summary`.
//! 2. Replies arrive in order of speed. Each one is a [`Summary`]: the
//!    highest message number that phone has from each author (a
//!    [`VersionVector`]), and the number of each author's latest message
//!    that changes membership or keys.
//! 3. As each reply arrives, [`Planner::on_summary`] works out which missing
//!    messages that phone can provide that haven't been asked for yet, and
//!    returns fetch requests for them, membership changes first (ADR 0028).
//!    Since replies are handled in arrival order, **when several phones
//!    have the same messages, the first one to respond is asked**. There's no waiting for slower phones.
//! 4. If a phone stops answering mid-transfer, [`Planner::on_peer_failed`]
//!    hands its unfinished part to the next-fastest phone that has it.
//!
//! This module does no networking itself ("sans-IO"). The simulator drives it
//! in tests, and a real transport (iroh, Bluetooth) can drive it the same way
//! (ADR 0018; moved here from `firl-prototype` in roadmap 1.8).

use crate::sessions::{Received, SessionError, Sessions};
use firl_protocol::records::{Direct, Envelope, GroupId};
use firl_protocol::{decode_canonical, encode};
use firl_rules::Group;
use firl_types::PublicKey as PublicId;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Highest message number held from each author.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionVector(pub BTreeMap<PublicId, u64>);

impl VersionVector {
    /// The highest number held from `author` (0 if none).
    pub fn get(&self, author: PublicId) -> u64 {
        self.0.get(&author).copied().unwrap_or(0)
    }
}

/// A phone's answer to "what do you have?" (ADR 0028).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Summary {
    /// The highest message number held from each author.
    pub have: VersionVector,
    /// For each author, the number of their latest held message that can
    /// change membership or keys (not `Chat` or `Seen`). The asking phone
    /// fetches up to these first, so a removal reaches it before chat does.
    pub membership: VersionVector,
}

impl Summary {
    /// What `group` holds.
    pub fn of(group: &Group) -> Self {
        Summary {
            have: VersionVector(group.version_vector()),
            membership: VersionVector(group.membership_heads()),
        }
    }
}

/// A sync request from one phone to another, about one group.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Request {
    /// "What do you have?"
    Summary,
    /// "Send me `author`'s messages `from..=to`."
    Fetch {
        /// Whose messages.
        author: PublicId,
        /// First number wanted.
        from: u64,
        /// Last number wanted (inclusive).
        to: u64,
    },
}

/// The answer to a [`Request`].
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Response {
    /// What the responder has.
    Summary(Summary),
    /// The messages asked for that the responder holds.
    Messages(Vec<Envelope>),
    /// The requester isn't a current member of this group. If they ever
    /// were named in it, `proof` holds the signed messages that show they
    /// are out (their removal, their leaving, the add that lost a race…),
    /// so their phone can find it for itself with [`learn_exit`] (K5,
    /// ADR 0029). Empty for strangers.
    Denied {
        /// Messages to insert into the requester's copy of the group.
        proof: Vec<Envelope>,
    },
}

/// How a phone answers sync requests. Only current members get answers.
/// (A real transport such as iroh authenticates `requester` by its key.)
pub fn respond(replica: &Group, requester: PublicId, req: &Request) -> Response {
    if !replica.is_active(requester) {
        let proof = replica
            .exit_proof(requester)
            .iter()
            .flat_map(|(a, n)| replica.range(*a, 1, *n))
            .collect();
        return Response::Denied { proof };
    }
    match req {
        Request::Summary => Response::Summary(Summary::of(replica)),
        Request::Fetch { author, from, to } => {
            Response::Messages(replica.range(*author, *from, *to))
        }
    }
}

/// At most this many messages by one author may wait for what they depend
/// on in one group (K4). A catch-up fetches whole ranges, so an honest
/// author rarely has more than a few hundred waiting at once.
pub const PENDING_PER_AUTHOR: usize = 1_000;

/// At most this many messages may wait in one group, whoever wrote them.
pub const PENDING_PER_GROUP: usize = 5_000;

/// A received message dated more than this far ahead of the receiving
/// phone's clock is held back until that time (K29): 5 minutes, enough
/// for honest phones whose clocks differ a little.
pub const MAX_AHEAD_SECS: u64 = 5 * 60;

/// Why a received message was turned away before reaching the group log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// It would wait for something it depends on, and its author (or the
    /// whole group) already has the most messages allowed waiting. Nothing
    /// is lost: it stays missing and is fetched again by a later sync,
    /// once what it depends on has arrived.
    PendingFull,
    /// It is dated more than [`MAX_AHEAD_SECS`] ahead of this phone's
    /// clock. It isn't stored, so it doesn't spread and can't drag this
    /// phone's later times forward (ADR 0027: times never go back along
    /// causality); a sync after its date fetches it again.
    FromTheFuture,
}

/// Checks a message received by sync before it is given to the group's
/// [`insert`](Group::insert). `now` is this phone's clock.
///
/// - A message dated more than [`MAX_AHEAD_SECS`] after `now` is held back
///   until then (K29), so one member can't push everyone's clocks forward.
/// - Limits how many correctly signed messages may wait for their
///   dependencies, so a member (or a stranger's messages passed on by one)
///   can't fill a phone's memory and storage (K4).
///
/// Local checks only: they delay a message, never refuse it for good, and
/// messages already held always pass, so every phone ends with the same
/// log and state once the time has come.
pub fn admit(group: &Group, env: &Envelope, now: u64) -> Result<(), Refused> {
    if group.has(env.author, env.seq) || group.is_pending(env.author, env.seq) {
        return Ok(());
    }
    if env.sent_at > now.saturating_add(MAX_AHEAD_SECS) {
        return Err(Refused::FromTheFuture);
    }
    if !group.would_wait(env) {
        return Ok(());
    }
    if group.pending_by(env.author) >= PENDING_PER_AUTHOR
        || group.pending_count() >= PENDING_PER_GROUP
    {
        return Err(Refused::PendingFull);
    }
    Ok(())
}

/// Handles a refusal's proof (see [`Response::Denied`]): each message
/// goes through [`admit`] and into `group` (this phone's copy), so the
/// rules decide, from signed records only, whether `me` is still active.
/// Returns `true` if `me` is out: the app can then say so. A refusal from
/// one dishonest member can't make that happen, since its proof is
/// checked like any message.
pub fn learn_exit(group: &mut Group, me: PublicId, proof: Vec<Envelope>, now: u64) -> bool {
    for env in proof {
        if admit(group, &env, now).is_ok() {
            let _ = group.insert(env);
        }
    }
    group.was_named(me) && !group.is_active(me)
}

/// Why a sealed sync reply couldn't be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplyError {
    /// No pairwise session with the other phone, or the message doesn't
    /// decrypt: ask someone else.
    Session(SessionError),
    /// From someone other than the phone asked, about another group, not a
    /// sync reply, or not a valid reply inside.
    Unexpected,
}

/// Seals `reply` (about `group`) to `requester` over the pairwise Olm
/// session, so the group's log never crosses the network in the clear,
/// membership messages included (K23, ADR 0030).
pub fn seal_reply(
    sessions: &mut Sessions,
    requester: PublicId,
    group: GroupId,
    reply: &Response,
) -> Result<Direct, ReplyError> {
    sessions
        .seal_sync(requester, group, encode(reply))
        .map_err(ReplyError::Session)
}

/// Opens a reply sealed by [`seal_reply`], checking it comes from `peer`
/// (the phone asked) and is about `group`.
pub fn open_reply(
    sessions: &mut Sessions,
    peer: PublicId,
    group: GroupId,
    sealed: &Direct,
) -> Result<Response, ReplyError> {
    if sealed.from != peer {
        return Err(ReplyError::Unexpected);
    }
    match sessions.receive(sealed).map_err(ReplyError::Session)? {
        Received::Sync { group: g, payload } if g == group => {
            decode_canonical(&payload.0).map_err(|_| ReplyError::Unexpected)
        }
        _ => Err(ReplyError::Unexpected),
    }
}

/// A request to send to one phone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fetch {
    /// The phone to ask.
    pub peer: PublicId,
    /// Whose messages.
    pub author: PublicId,
    /// First number wanted.
    pub from: u64,
    /// Last number wanted (inclusive).
    pub to: u64,
}

/// Decides which phone to ask for which missing messages.
pub struct Planner {
    mine: VersionVector,
    /// Summaries in the order they arrived (= fastest first).
    replies: Vec<(PublicId, VersionVector)>,
    /// Who each missing message has been requested from.
    assigned: BTreeMap<(PublicId, u64), PublicId>,
    received: BTreeSet<(PublicId, u64)>,
    failed: BTreeSet<PublicId>,
}

impl Planner {
    /// A planner for a phone that holds `mine`.
    pub fn new(mine: VersionVector) -> Self {
        Planner {
            mine,
            replies: Vec::new(),
            assigned: BTreeMap::new(),
            received: BTreeSet::new(),
            failed: BTreeSet::new(),
        }
    }

    /// A summary arrived from `peer`. Call this in arrival order.
    /// Returns fetches for anything missing that only now has a source:
    /// first each author's messages up to their latest membership change,
    /// then the rest (ADR 0028), so changes such as removals are applied
    /// before chat even if the sync is cut short.
    pub fn on_summary(&mut self, peer: PublicId, theirs: Summary) -> Vec<Fetch> {
        self.replies.push((peer, theirs.have.clone()));
        if self.failed.contains(&peer) {
            return Vec::new();
        }
        let (mut first, mut rest) = (Vec::new(), Vec::new());
        for (&author, &their_max) in &theirs.have.0 {
            let head = theirs.membership.get(author).min(their_max);
            for seq in self.mine.get(author) + 1..=their_max {
                let key = (author, seq);
                if !self.assigned.contains_key(&key) && !self.received.contains(&key) {
                    self.assigned.insert(key, peer);
                    if seq <= head {
                        first.push(key);
                    } else {
                        rest.push(key);
                    }
                }
            }
        }
        let mut fetches = to_ranges(peer, first);
        fetches.extend(to_ranges(peer, rest));
        fetches
    }

    /// A message arrived and was stored.
    pub fn on_received(&mut self, author: PublicId, seq: u64) {
        self.received.insert((author, seq));
        self.assigned.remove(&(author, seq));
    }

    /// `peer` stopped answering (or sent less than asked). Moves its
    /// unfinished messages to the next phone, in response order, that has them.
    pub fn on_peer_failed(&mut self, peer: PublicId) -> Vec<Fetch> {
        self.failed.insert(peer);
        let orphaned: Vec<(PublicId, u64)> = self
            .assigned
            .iter()
            .filter(|(_, p)| **p == peer)
            .map(|(k, _)| *k)
            .collect();
        let mut by_peer: BTreeMap<usize, Vec<(PublicId, u64)>> = BTreeMap::new();
        for key in orphaned {
            self.assigned.remove(&key);
            let next = self
                .replies
                .iter()
                .enumerate()
                .find(|(_, (p, vv))| !self.failed.contains(p) && vv.get(key.0) >= key.1);
            if let Some((order, (p, _))) = next {
                self.assigned.insert(key, *p);
                by_peer.entry(order).or_default().push(key);
            }
            // No one else has it: it stays missing until a later sync.
        }
        by_peer
            .into_iter()
            .flat_map(|(order, keys)| to_ranges(self.replies[order].0, keys))
            .collect()
    }

    /// Messages requested but not yet received.
    pub fn outstanding(&self) -> usize {
        self.assigned.len()
    }
}

/// Groups single messages into ranges: (Alice,13),(Alice,14) -> Alice 13..=14.
fn to_ranges(peer: PublicId, mut keys: Vec<(PublicId, u64)>) -> Vec<Fetch> {
    keys.sort();
    let mut out: Vec<Fetch> = Vec::new();
    for (author, seq) in keys {
        match out.last_mut() {
            Some(f) if f.author == author && f.to + 1 == seq => f.to = seq,
            _ => out.push(Fetch {
                peer,
                author,
                from: seq,
                to: seq,
            }),
        }
    }
    out
}
