//! Carries a [`Node`]'s packets over a [`Transport`] (fast track A.3).
//!
//! The node sits behind a mutex that is never held across a network wait,
//! so two phones asking each other at once can't deadlock. Every command
//! saves before its packets leave (see [`crate::node`]).

use crate::node::{Contact, Node, NodeError, Outgoing, SyncReport};
use firl_ports::{Address, Inbound, Transport};
use firl_protocol::records::{EndpointCert, GroupId, Packet, PacketFrame};
use firl_protocol::{from_frame, to_frame};
use firl_types::PublicKey;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard};

/// The time now, in unix seconds (a port: tests pass a fake clock).
pub type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;

/// The system clock.
pub fn system_clock() -> Clock {
    Arc::new(|| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    })
}

/// Shortest and longest wait between two tries to reach a phone.
const RETRY_MIN_SECS: u64 = 2;
const RETRY_MAX_SECS: u64 = 30;

/// When to try something again: each failure doubles the wait.
#[derive(Debug, Default, Clone, Copy)]
struct Backoff {
    due: u64,
    wait: u64,
}

impl Backoff {
    fn failed(&mut self, now: u64) {
        self.wait = (self.wait * 2).clamp(RETRY_MIN_SECS, RETRY_MAX_SECS);
        self.due = now + self.wait;
    }
}

/// Groups a contact still has to be poked about.
#[derive(Default)]
struct Unpoked {
    groups: BTreeSet<GroupId>,
    backoff: Backoff,
}

/// A node with a transport.
pub struct Driver<T: Transport> {
    node: Arc<Mutex<Node>>,
    net: T,
    clock: Clock,
    /// Groups to sync because a contact poked (group, who poked).
    poked: Mutex<Vec<(GroupId, PublicKey)>>,
    /// Syncs a poke asked for that couldn't reach the poker yet (K36).
    unsynced: Mutex<BTreeMap<(GroupId, PublicKey), Backoff>>,
    /// Pokes that haven't got through yet (K36). Not saved: a restarted
    /// phone pokes everyone once instead.
    unpoked: Mutex<BTreeMap<PublicKey, Unpoked>>,
}

fn lock<X>(m: &Mutex<X>) -> MutexGuard<'_, X> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn address(cert: &EndpointCert) -> Address {
    Address {
        endpoint: cert.endpoint,
        relay: cert.relay.clone(),
    }
}

fn frame(p: Packet) -> Vec<u8> {
    to_frame(&PacketFrame::new(p))
}

fn unframe(bytes: &[u8]) -> Option<Packet> {
    from_frame::<PacketFrame>(bytes).ok().map(|f| f.packet)
}

impl<T: Transport> Driver<T> {
    /// Wraps `node` (which must have an endpoint set) and `net`.
    ///
    /// Every contact is due a poke about every group shared with them: the
    /// app may have been killed before an earlier one got through (K36).
    pub fn new(node: Node, net: T, clock: Clock) -> Self {
        let mut unpoked: BTreeMap<PublicKey, Unpoked> = BTreeMap::new();
        for (group, _) in node.groups() {
            for (peer, _) in node.poke_all(*group).pokes {
                unpoked.entry(peer).or_default().groups.insert(*group);
            }
        }
        Driver {
            node: Arc::new(Mutex::new(node)),
            net,
            clock,
            poked: Mutex::new(Vec::new()),
            unsynced: Mutex::new(BTreeMap::new()),
            unpoked: Mutex::new(unpoked),
        }
    }

    /// The node, for queries and local commands. Don't hold it across an
    /// `.await`.
    pub fn node(&self) -> MutexGuard<'_, Node> {
        self.node.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The transport.
    pub fn net(&self) -> &T {
        &self.net
    }

    fn now(&self) -> u64 {
        (self.clock)()
    }

    /// Sends one packet to `to`'s endpoint and returns the answer.
    async fn exchange(&self, to: &EndpointCert, p: Packet) -> Option<Packet> {
        let mine = self.node().endpoint().cloned()?;
        let answer = self
            .net
            .request(&address(to), frame(Packet::Cert(mine)), frame(p))
            .await
            .ok()?;
        unframe(&answer)
    }

    /// Sends one packet to contact `peer`.
    async fn ask(&self, peer: PublicKey, p: Packet) -> Option<Packet> {
        let to = self.node().contact(peer)?.endpoint.clone()?;
        self.exchange(&to, p).await
    }

    /// Delivers waiting pairwise messages to `peer` (as many as get through).
    pub async fn deliver_outbox(&self, peer: PublicKey) {
        let waiting = self.node().outbox_for(peer);
        for (n, d) in waiting {
            match self.ask(peer, Packet::Direct(d)).await {
                Some(Packet::Ack) => {
                    let _ = self.node().delivered(peer, &[n]);
                }
                _ => return,
            }
        }
    }

    /// Delivers what a command produced: pairwise messages, then pokes.
    pub async fn flush(&self, out: Outgoing) {
        for peer in &out.directs_for {
            self.deliver_outbox(*peer).await;
        }
        for (peer, group) in out.pokes {
            if !self.poke(peer, group).await {
                let now = self.now();
                let mut unpoked = lock(&self.unpoked);
                let u = unpoked.entry(peer).or_default();
                u.groups.insert(group);
                u.backoff.failed(now);
            }
        }
    }

    /// Tells `peer` there's something new in `group`. True if they heard.
    async fn poke(&self, peer: PublicKey, group: GroupId) -> bool {
        matches!(
            self.ask(peer, Packet::Poke { group }).await,
            Some(Packet::Ack)
        )
    }

    /// Tries the pokes that didn't get through, where a try is due (K36).
    /// Call it every few seconds, **apart from [`Driver::step`]**: a phone
    /// out of reach takes a whole timeout, which mustn't delay messages
    /// from the others.
    pub async fn retry_pokes(&self) {
        let now = self.now();
        let due: Vec<(PublicKey, Vec<GroupId>)> = lock(&self.unpoked)
            .iter()
            .filter(|(_, u)| u.backoff.due <= now)
            .map(|(p, u)| (*p, u.groups.iter().copied().collect()))
            .collect();
        for (peer, groups) in due {
            let mut reached = true;
            for group in groups {
                // Someone who left since then isn't told of news anymore.
                let wanted = self
                    .node()
                    .poke_all(group)
                    .pokes
                    .iter()
                    .any(|(p, _)| *p == peer);
                if wanted && !self.poke(peer, group).await {
                    reached = false;
                    break;
                }
                if let Some(u) = lock(&self.unpoked).get_mut(&peer) {
                    u.groups.remove(&group);
                }
            }
            let now = self.now();
            let mut unpoked = lock(&self.unpoked);
            if let Some(u) = unpoked.get_mut(&peer) {
                if !reached {
                    u.backoff.failed(now);
                } else if u.groups.is_empty() {
                    unpoked.remove(&peer);
                }
            }
        }
    }

    /// Syncs `group` with its reachable members (and `via`, if given).
    pub async fn sync(&self, group: GroupId, via: Option<PublicKey>) -> SyncReport {
        let mut run = self.node().begin_sync(group, via);
        while let Some((peer, packet)) = run.next_request() {
            let answer = self.ask(peer, packet).await;
            let now = self.now();
            if let Err(e) = self.node().on_sync_reply(&mut run, answer, now) {
                let mut report = run.report.clone();
                report.failed.push(peer);
                let _ = e;
                return report;
            }
        }
        let now = self.now();
        self.node().finish_sync(run, now)
    }

    /// Syncs, then posts a chat message and delivers its keys and pokes.
    pub async fn send(&self, group: GroupId, text: &str) -> Result<(), NodeError> {
        // Catch up first, so a removal not heard of yet doesn't get the
        // new key (K21, ADR 0028).
        self.sync(group, None).await;
        let now = self.now();
        let out = self.node().send(group, text, now)?;
        self.flush(out).await;
        Ok(())
    }

    /// Asks `members` for their proofs and starts a group with them.
    pub async fn create_group(
        &self,
        name: &str,
        members: &[PublicKey],
    ) -> Result<GroupId, NodeError> {
        let me = self.node().id();
        let mut everyone = members.to_vec();
        everyone.push(me);
        let mut proofs = Vec::new();
        for m in members {
            let ask = Packet::ProofsAsk {
                members: everyone.clone(),
            };
            if let Some(Packet::Proofs(p)) = self.ask(*m, ask).await {
                proofs.push(p);
            }
        }
        let now = self.now();
        let (group, out) = self.node().create_group(name, members, proofs, now)?;
        self.flush(out).await;
        Ok(group)
    }

    /// Asks `newcomer` for their proofs and adds them to `group`.
    pub async fn add_member(&self, group: GroupId, newcomer: PublicKey) -> Result<(), NodeError> {
        self.sync(group, None).await;
        let ask = self
            .node()
            .add_proofs_ask(group)
            .ok_or(NodeError::UnknownGroup)?;
        let proofs = match self.ask(newcomer, ask).await {
            Some(Packet::Proofs(p)) => p,
            _ => Default::default(),
        };
        let now = self.now();
        let out = self.node().add_member(group, newcomer, proofs, now)?;
        self.flush(out).await;
        Ok(())
    }

    /// Dev meeting: pastes the other phone's code and completes the
    /// meeting with them over the network if they've pasted this phone's
    /// code too. `Ok(None)`: they haven't yet; their paste completes it.
    #[cfg(feature = "dev")]
    pub async fn meet(&self, code: &str) -> Result<Option<Contact>, NodeError> {
        let now = self.now();
        let (their_cert, packet) = self.node().scan(code, now)?;
        let Some(answer) = self.exchange(&their_cert, packet).await else {
            return Ok(None);
        };
        let now = self.now();
        let done = self.node().meet_answer(answer, now)?;
        match done {
            Some((contact, out)) => {
                self.flush(out).await;
                Ok(Some(contact))
            }
            None => Ok(None),
        }
    }

    /// Background work, every few seconds: syncs groups contacts poked
    /// about (again later if the poker couldn't be reached, K36), retries
    /// the outbox, posts acknowledgements that came due.
    /// Returns the reports of the syncs it ran.
    pub async fn step(&self) -> Vec<(GroupId, SyncReport)> {
        let mut poked: Vec<_> = std::mem::take(&mut *lock(&self.poked));
        let now = self.now();
        poked.extend(
            lock(&self.unsynced)
                .iter()
                .filter(|(_, b)| b.due <= now)
                .map(|(k, _)| *k),
        );
        let mut reports: Vec<(GroupId, SyncReport)> = Vec::new();
        let mut seen = Vec::new();
        for (group, via) in poked {
            if seen.contains(&(group, via)) {
                continue;
            }
            // One sync asks every member, so it serves every poke about
            // the group; a poker it couldn't reach is asked again later.
            let synced = reports.iter().find(|(g, _)| *g == group);
            let unreachable = match synced {
                Some((_, r)) => r.unreachable.contains(&via),
                None => {
                    let r = self.sync(group, Some(via)).await;
                    let u = r.unreachable.contains(&via);
                    reports.push((group, r));
                    u
                }
            };
            seen.push((group, via));
            let now = self.now();
            let mut unsynced = lock(&self.unsynced);
            if unreachable {
                unsynced.entry((group, via)).or_default().failed(now);
            } else {
                unsynced.remove(&(group, via));
            }
        }
        let peers = self.node().outbox_peers();
        for peer in peers {
            self.deliver_outbox(peer).await;
        }
        let now = self.now();
        let ticked = self.node().tick(now);
        if let Ok(out) = ticked {
            self.flush(out).await;
        }
        reports
    }

    /// Syncs every group this phone has (e.g. at start-up).
    pub async fn sync_all(&self) -> Vec<(GroupId, SyncReport)> {
        let groups: Vec<GroupId> = self.node().groups().map(|(g, _)| *g).collect();
        let mut reports = Vec::new();
        for g in groups {
            reports.push((g, self.sync(g, None).await));
        }
        reports
    }

    /// Contacts, for display.
    pub fn contacts(&self) -> Vec<Contact> {
        self.node().contacts().cloned().collect()
    }
}

impl<T: Transport> Inbound for Driver<T> {
    fn answer(&self, endpoint: [u8; 32], cert: &[u8], request: &[u8]) -> Option<Vec<u8>> {
        let Some(Packet::Cert(cert)) = unframe(cert) else {
            return None;
        };
        let request = unframe(request)?;
        let now = self.now();
        let mut node = self.node();
        let from = node.accept_cert(&endpoint, &cert)?;
        let mut to_sync = Vec::new();
        let (answer, _out) = node.handle(from, request, now, &mut to_sync).ok()?;
        drop(node);
        // Pairwise replies wait in the outbox; `step` delivers them.
        lock(&self.poked).extend(to_sync);
        Some(frame(answer))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_failure_doubles_the_wait_up_to_a_limit() {
        let mut b = Backoff::default();
        assert_eq!(b.due, 0, "the first try is due at once");
        let waits: Vec<u64> = (0..6)
            .map(|_| {
                b.failed(1000);
                b.due - 1000
            })
            .collect();
        assert_eq!(waits, [2, 4, 8, 16, 30, 30]);
    }
}
