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
    respond_with_have(replica, requester, req, &Default::default())
}

/// PROBE G2 (not for main): as [`respond`], but a refusal only carries records
/// the requester doesn't already have (`have` is its version vector).
pub fn respond_with_have(
    replica: &Group,
    requester: PublicId,
    req: &Request,
    have: &BTreeMap<PublicId, u64>,
) -> Response {
    if !replica.is_active(requester) {
        // PROBE F (not for main): the exit entries and their causal past, reading
        // pending records too, and nothing newer.
        let all: BTreeMap<(PublicId, u64), Envelope> = replica
            .envelopes()
            .map(|e| ((e.author, e.seq), e.clone()))
            .collect();
        let mut set: BTreeMap<(PublicId, u64), Envelope> = BTreeMap::new();
        let mut queue: Vec<Envelope> = Vec::new();
        let mut want: Vec<((PublicId, u64), u64)> = replica
            .exit_proof(requester)
            .into_iter()
            .map(|(a, n)| ((a, n), n))
            .collect();
        while let Some(((a, n), _)) = want.pop() {
            for s in 1..=n {
                if let Some(e) = all.get(&(a, s)) {
                    if set.insert((a, s), e.clone()).is_none() {
                        queue.push(e.clone());
                    }
                }
            }
        }
        while let Some(e) = queue.pop() {
            for (da, dn) in e.deps.iter() {
                for s in 1..=*dn {
                    if let Some(d) = all.get(&(*da, s)) {
                        if set.insert((*da, s), d.clone()).is_none() {
                            queue.push(d.clone());
                        }
                    }
                }
            }
        }
        // PROBE G (not for main): plus everything sent before the requester's exit.
        let cut = replica
            .exit_proof(requester)
            .into_iter()
            .filter_map(|(a, n)| all.get(&(a, n)).map(|e| e.sent_at))
            .max()
            .unwrap_or(0);
        for (k, e) in all.iter() {
            if e.sent_at <= cut && !set.contains_key(k) {
                set.insert(*k, e.clone());
            }
        }
        // PROBE H (not for main): drop anything that causally follows the exit, even when dated before it.
        let exit = replica.exit_proof(requester);
        let by_key: BTreeMap<(PublicId, u64), Envelope> = replica.envelopes().map(|e| ((e.author, e.seq), e.clone())).collect();
        let follows_exit = |e: &Envelope| {
            let mut seen: BTreeSet<(PublicId, u64)> = BTreeSet::new();
            let mut stack: Vec<(PublicId, u64)> = e.deps.iter().map(|(a, n)| (*a, *n)).collect();
            while let Some((a, n)) = stack.pop() {
                for s in 1..=n {
                    if !seen.insert((a, s)) { continue; }
                    if let Some(d) = by_key.get(&(a, s)) {
                        stack.extend(d.deps.iter().map(|(x, m)| (*x, *m)));
                    }
                }
            }
            exit.iter().any(|(a, n)| (1..=*n).any(|s| seen.contains(&(*a, s))))
        };
        let proof: Vec<Envelope> = set
            .into_values()
            .filter(|e| e.seq > have.get(&e.author).copied().unwrap_or(0))
            .filter(|e| std::env::var("NOFILTER").is_ok() || !follows_exit(e))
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
    // PROBE E2: insert in passes until nothing more goes in, so a record
    // comes after the records it depends on whatever order the proof lists them.
    let mut todo = proof;
    loop {
        let before = todo.len();
        let mut later = Vec::new();
        for env in todo {
            if admit(group, &env, now).is_ok() && group.insert(env.clone()).is_ok() {
                continue;
            }
            later.push(env);
        }
        if later.is_empty() || later.len() == before {
            if std::env::var("DBGL").is_ok() && !later.is_empty() {
                for e in &later {
                    eprintln!("DBGL stuck author {:?} seq {} deps {:?} admit {:?} insert-ok {}", e.author.0.get(0..2), e.seq, e.deps.iter().map(|(a,n)| (a.0.get(0..2).map(|x| x.to_vec()), *n)).collect::<Vec<_>>(), admit(group, e, now).err(), group.insert(e.clone()).is_ok());
                }
            }
            break;
        }
        todo = later;
    }
    if std::env::var("DBGL").is_ok() { eprintln!("DBGL after learn: pending {} vv {:?}", group.pending_count(), group.version_vector()); }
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

/// One summary plans at most this many of an author's messages beyond what
/// the phone holds (and has received meanwhile); the rest is planned by
/// [`Planner::next_window`] once those arrived (K47, ADR 0052). A summary
/// claiming 2^60 messages costs no more than one claiming this many.
pub const PLAN_AHEAD_PER_AUTHOR: u64 = 2_000;

/// One summary (or one [`Planner::next_window`]) assigns at most this many
/// messages in all, however many authors it names (K47, ADR 0052).
pub const PLAN_PER_SUMMARY: usize = 20_000;

/// Decides which phone to ask for which missing messages.
///
/// Planning is bounded (K47, ADR 0052): each summary assigns at most
/// [`PLAN_AHEAD_PER_AUTHOR`] messages per author beyond what is held, and
/// [`PLAN_PER_SUMMARY`] in all. Claims beyond that are kept as numbers only
/// and planned a window at a time by [`Planner::next_window`], so time and
/// memory grow with the messages that really arrive, never with a claim.
pub struct Planner {
    /// What the phone holds, moved forward as messages arrive in order.
    mine: VersionVector,
    /// Summaries in the order they arrived (= fastest first).
    replies: Vec<(PublicId, Summary)>,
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
    ///
    /// At most [`PLAN_AHEAD_PER_AUTHOR`] per author and [`PLAN_PER_SUMMARY`]
    /// in all; call [`next_window`](Self::next_window) when the fetches are
    /// done to plan more.
    pub fn on_summary(&mut self, peer: PublicId, theirs: Summary) -> Vec<Fetch> {
        self.replies.push((peer, theirs));
        if self.failed.contains(&peer) {
            return Vec::new();
        }
        let last = self.replies.len() - 1;
        self.plan_from(last)
    }

    /// Plans the next window from every summary still usable, fastest first:
    /// the messages they claim beyond what was planned so far, within the
    /// same limits as [`on_summary`](Self::on_summary). Call it when every
    /// fetch was answered (nothing [`outstanding`](Self::outstanding)); empty
    /// when nothing more can be planned. A claim that nobody delivers ends
    /// the windows: the peer that made it fails, and failed peers' summaries
    /// are skipped.
    pub fn next_window(&mut self) -> Vec<Fetch> {
        let mut out = Vec::new();
        for i in 0..self.replies.len() {
            if !self.failed.contains(&self.replies[i].0) {
                out.extend(self.plan_from(i));
            }
        }
        out
    }

    /// Assigns to reply `i`'s peer the messages it claims that nobody was
    /// asked for yet, within the limits.
    fn plan_from(&mut self, i: usize) -> Vec<Fetch> {
        let (peer, theirs) = &self.replies[i];
        let peer = *peer;
        let (mut first, mut rest) = (Vec::new(), Vec::new());
        let mut budget = PLAN_PER_SUMMARY;
        for (&author, &their_max) in &theirs.have.0 {
            if budget == 0 {
                break;
            }
            let head = theirs.membership.get(author).min(their_max);
            let held = self.mine.get(author);
            let Some(from) = held.checked_add(1) else {
                continue; // holds the largest number there is
            };
            let to = their_max.min(held.saturating_add(PLAN_AHEAD_PER_AUTHOR));
            if from > to {
                continue;
            }
            for seq in from..=to {
                let key = (author, seq);
                if !self.assigned.contains_key(&key) && !self.received.contains(&key) {
                    self.assigned.insert(key, peer);
                    if seq <= head {
                        first.push(key);
                    } else {
                        rest.push(key);
                    }
                    budget -= 1;
                    if budget == 0 {
                        break;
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
        self.assigned.remove(&(author, seq));
        self.received.insert((author, seq));
        // Move "what I hold" forward over messages now held in order, so the
        // next window starts after them and `received` stays small.
        let mut held = self.mine.get(author);
        while let Some(next) = held.checked_add(1) {
            if !self.received.remove(&(author, next)) {
                break;
            }
            held = next;
        }
        if held > self.mine.get(author) {
            self.mine.0.insert(author, held);
        }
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
                .find(|(_, (p, s))| !self.failed.contains(p) && s.have.get(key.0) >= key.1);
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
