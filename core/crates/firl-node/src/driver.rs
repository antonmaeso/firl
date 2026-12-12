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

/// A node with a transport.
pub struct Driver<T: Transport> {
    node: Arc<Mutex<Node>>,
    net: T,
    clock: Clock,
    /// Groups to sync because a contact poked (group, who poked).
    poked: Mutex<Vec<(GroupId, PublicKey)>>,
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
    pub fn new(node: Node, net: T, clock: Clock) -> Self {
        Driver {
            node: Arc::new(Mutex::new(node)),
            net,
            clock,
            poked: Mutex::new(Vec::new()),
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
            let _ = self.ask(peer, Packet::Poke { group }).await;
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
    /// about, retries the outbox, posts acknowledgements that came due.
    /// Returns the reports of the syncs it ran.
    pub async fn step(&self) -> Vec<(GroupId, SyncReport)> {
        let poked: Vec<_> =
            std::mem::take(&mut *self.poked.lock().unwrap_or_else(|e| e.into_inner()));
        let mut reports = Vec::new();
        let mut seen = Vec::new();
        for (group, via) in poked {
            if seen.contains(&group) {
                continue;
            }
            seen.push(group);
            reports.push((group, self.sync(group, Some(via)).await));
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
        self.poked
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .extend(to_sync);
        Some(frame(answer))
    }
}
