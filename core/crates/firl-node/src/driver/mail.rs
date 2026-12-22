//! Mail through friends (ADR 0043 §8): the network side of
//! [`crate::mailbox`]. As everywhere in the driver, the node is never held
//! across a wait, and friends are tried side by side.

use super::{join_all, lock, Driver, RETRY_ROUND_SECS};
use crate::mail_log::Step;
use crate::mailbox::{deposit_hash, Deposit, Pass};
use firl_ports::{BoxFuture, Transport};
use firl_protocol::records::Packet;
use firl_types::PublicKey;
use std::collections::BTreeSet;

/// How often friends who hold this phone's mail are asked for it while the
/// app runs. [`Driver::catch_up`] asks them each time.
pub const PICK_UP_EVERY_SECS: u64 = 10 * 60;
/// Someone who answered this recently is asked to pass mail on.
const ONLINE_SECS: u64 = 10 * 60;
/// Most friends asked to pass on one deposit, before the holder is asked
/// directly.
const MAX_VIAS: usize = 3;
/// Most answers taken from one holder at a pick-up: it can't keep this
/// phone busy.
const MAX_PICK_UPS: usize = 20;

impl<T: Transport> Driver<T> {
    /// `peer` can't be reached: leaves what they're missing with the friends
    /// who hold their mail, if they named any.
    pub(super) async fn leave_mail(&self, peer: PublicKey) {
        let now = self.now();
        if !matches!(self.node().write_letters(peer, now), Ok(true)) {
            return;
        }
        let until = now.saturating_add(RETRY_ROUND_SECS);
        // Holders who couldn't be reached or refused, this time.
        let mut skip = BTreeSet::new();
        while self.now() <= until {
            let now = self.now();
            let Some(d) = self.node().next_deposit(peer, &skip, now) else {
                return;
            };
            if !self.deposit(peer, &d).await {
                skip.insert(d.holder);
            }
        }
    }

    /// Gives one deposit to its holder: through a friend who is online, so
    /// the holder doesn't see who it is from, or else directly. False if it
    /// didn't work.
    async fn deposit(&self, peer: PublicKey, d: &Deposit) -> bool {
        let now = self.now();
        let online: Vec<PublicKey> = lock(&self.answered)
            .iter()
            .filter(|(_, at)| now < at.saturating_add(ONLINE_SECS))
            .map(|(id, _)| *id)
            .collect();
        let vias = self.node().go_betweens(peer, d.holder, &online, now);
        for via in vias.into_iter().take(MAX_VIAS) {
            let pass = Packet::MailboxPass {
                holder: d.holder,
                deposit: d.bytes.clone(),
            };
            let answer = self.ask(via, pass).await;
            let now = self.now();
            match answer {
                Some(Packet::Ack) => {
                    self.node().passed_on(d, via, now);
                    return true;
                }
                Some(_) => self.node().no_way(via, d.holder, now),
                None => {}
            }
        }
        // `ask` reaches contacts only: others need a go-between.
        let deposit = Packet::MailboxDeposit {
            deposit: d.bytes.clone(),
        };
        let answer = self.ask(d.holder, deposit).await;
        let now = self.now();
        let mut node = self.node();
        let kept = match answer {
            Some(Packet::MailboxKept { held_until, proof }) => {
                let receipt = (held_until, proof);
                node.on_receipt(d.letter, d.holder, &d.receipt_key, receipt, now)
            }
            _ => false,
        };
        if !kept {
            node.not_taken(d.letter, d.holder, now);
        }
        kept
    }

    /// Passes on what friends asked this phone to, and tells them how it
    /// went. Side by side: one holder out of reach doesn't hold up the rest.
    pub(super) async fn pass_on(&self) {
        let passes = self.node().take_passes();
        let each = |p: Pass| {
            Box::pin(async move {
                let hash = deposit_hash(&p.deposit);
                let deposit = Packet::MailboxDeposit { deposit: p.deposit };
                let receipt = match self.ask(p.holder, deposit).await {
                    Some(Packet::MailboxKept { held_until, proof }) => Some((held_until, proof)),
                    _ => None,
                };
                let (from, holder, kept) = (p.from, p.holder, receipt.is_some());
                let step = Step::Passed { from, holder, kept };
                self.node().trace(self.now(), step);
                let passed = Packet::MailboxPassed {
                    deposit: hash,
                    receipt,
                };
                // Not heard: the sender tries another way after a while.
                let _ = self.ask(p.from, passed).await;
            }) as BoxFuture<'_, ()>
        };
        join_all(passes.into_iter().map(each).collect()).await;
    }

    /// Fetches this phone's mail from every friend who may hold some.
    pub async fn pick_up(&self) {
        let now = self.now();
        *lock(&self.picked_up) = Some(now);
        let holders = self.node().pick_up_from(now);
        let each = |h| Box::pin(self.pick_up_at(h)) as BoxFuture<'_, ()>;
        join_all(holders.into_iter().map(each).collect()).await;
    }

    async fn pick_up_at(&self, holder: PublicKey) {
        let slot = self.node().id();
        for _ in 0..MAX_PICK_UPS {
            let blobs = match self.ask(holder, Packet::MailboxFetch { slot }).await {
                Some(Packet::MailboxBlobs(blobs)) if !blobs.is_empty() => blobs,
                _ => return,
            };
            let now = self.now();
            // Not saved: the holder keeps it for the next time.
            let Ok((ids, out)) = self.node().take_mail(blobs, now) else {
                return;
            };
            let letters = ids.len();
            self.node().trace(now, Step::Collected { holder, letters });
            let dropped = self.ask(holder, Packet::MailboxAck { slot, ids }).await;
            self.flush(out).await;
            if !matches!(dropped, Some(Packet::Ack)) {
                return;
            }
        }
    }

    /// When the next pick-up is due; `None` if nobody holds mail for this
    /// phone. The first is due at once.
    pub(super) fn pick_up_due(&self, now: u64, node: &crate::Node) -> Option<u64> {
        let last = *lock(&self.picked_up);
        (!node.pick_up_from(now).is_empty())
            .then(|| last.map_or(now, |at| at.saturating_add(PICK_UP_EVERY_SECS)))
    }
}
