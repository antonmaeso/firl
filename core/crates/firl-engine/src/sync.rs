//! Catching up after being offline.
//!
//! 1. Ping every reachable member with `Request::Summary`.
//! 2. Replies arrive in order of speed. Each one is a [`VersionVector`]:
//!    the highest message number that phone has from each author.
//! 3. As each reply arrives, [`Planner::on_summary`] works out which missing
//!    messages that phone can provide that haven't been asked for yet, and
//!    returns fetch requests for them. Since replies are handled in arrival
//!    order, **when several phones have the same messages, the first one to
//!    respond is asked**. There's no waiting for slower phones.
//! 4. If a phone stops answering mid-transfer, [`Planner::on_peer_failed`]
//!    hands its unfinished part to the next-fastest phone that has it.
//!
//! This module does no networking itself ("sans-IO"). The simulator drives it
//! in tests, and a real transport (iroh, Bluetooth) can drive it the same way
//! (ADR 0018; moved here from `firl-prototype` in roadmap 1.8).

use firl_protocol::records::Envelope;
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
    Summary(VersionVector),
    /// The messages asked for that the responder holds.
    Messages(Vec<Envelope>),
    /// The requester isn't a current member of this group.
    Denied,
}

/// How a phone answers sync requests. Only current members get answers.
/// (A real transport such as iroh authenticates `requester` by its key.)
pub fn respond(replica: &Group, requester: PublicId, req: &Request) -> Response {
    if !replica.is_active(requester) {
        return Response::Denied;
    }
    match req {
        Request::Summary => Response::Summary(VersionVector(replica.version_vector())),
        Request::Fetch { author, from, to } => {
            Response::Messages(replica.range(*author, *from, *to))
        }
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
    /// Returns fetches for anything missing that only now has a source.
    pub fn on_summary(&mut self, peer: PublicId, theirs: VersionVector) -> Vec<Fetch> {
        self.replies.push((peer, theirs.clone()));
        if self.failed.contains(&peer) {
            return Vec::new();
        }
        let mut wanted = Vec::new();
        for (&author, &their_max) in &theirs.0 {
            for seq in self.mine.get(author) + 1..=their_max {
                let key = (author, seq);
                if !self.assigned.contains_key(&key) && !self.received.contains(&key) {
                    self.assigned.insert(key, peer);
                    wanted.push(key);
                }
            }
        }
        to_ranges(peer, wanted)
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
