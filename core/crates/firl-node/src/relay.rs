//! Friends who hold mail for each other (ADR 0043 §1): asking, answering,
//! stopping, and telling contacts who the holders are.
//!
//! Asked, never assumed: this phone holds mail only for friends its owner
//! said yes to, and names as its own holders only friends who said yes. The
//! notes ([`RelayNote`]) go over Olm through the outbox, so they reach a
//! friend who is away, and nobody else sees them.

use crate::node::{Node, NodeError, Outgoing};
use crate::persist::Changes;
use firl_mailbox::{LimitError, Limits, MailboxPublicKey, MailboxSecretKey, EXPIRY_SECS};
use firl_protocol::records::{Holder, MailboxList, RelayNote, MAX_HOLDERS};
use firl_types::PublicKey;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Where a friend stands who was asked to hold this phone's mail.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Helper {
    /// Asked; their owner hasn't answered.
    Asked,
    /// They hold this phone's mail.
    Yes {
        /// Their mailbox key: deposits for them are sealed to it.
        key: [u8; 32],
        /// When they said yes.
        since: u64,
    },
    /// They said no.
    No,
    /// One of the two stopped it. Mail left before is still picked up,
    /// until it has expired.
    Ended {
        /// When.
        at: u64,
    },
}

/// Everything about holding mail that is saved, apart from the mail.
#[derive(Clone, Default, Serialize, Deserialize)]
pub(crate) struct Relay {
    /// This phone's secret mailbox key, made when first needed.
    secret: Option<[u8; 32]>,
    /// The owner turned relaying for friends off as a whole.
    pub off: bool,
    /// Friends who asked this phone, waiting for the owner's answer.
    pub asked_me: BTreeSet<PublicKey>,
    /// Friends whose mail this phone agreed to hold.
    pub holding: BTreeSet<PublicKey>,
    /// Friends this phone asked.
    pub helpers: BTreeMap<PublicKey, Helper>,
    /// The holders contacts were last told, and that list's revision.
    told: Vec<Holder>,
    revision: u64,
    /// Contacts' lists: where to leave mail for them.
    pub lists: BTreeMap<PublicKey, MailboxList>,
    /// What Settings allows: total, per friend, largest blob.
    limits: Option<(u64, u64, u64)>,
}

impl Relay {
    /// The limits set in Settings, or the defaults.
    pub fn limits(&self) -> Limits {
        self.limits
            .and_then(|(total, friend, blob)| {
                let blob = usize::try_from(blob).ok()?;
                Limits::new(total, friend).ok()?.with_max_blob(blob).ok()
            })
            .unwrap_or_default()
    }

    /// The friends who hold this phone's mail, longest first.
    fn holders(&self) -> Vec<Holder> {
        let mut yes: Vec<_> = self
            .helpers
            .iter()
            .filter_map(|(id, h)| match h {
                Helper::Yes { key, since } => Some((*since, *id, *key)),
                _ => None,
            })
            .collect();
        yes.sort();
        yes.truncate(MAX_HOLDERS);
        yes.into_iter()
            .map(|(_, id, key)| Holder { id, key })
            .collect()
    }
}

impl Node {
    /// This phone's mailbox key. A new one is saved by the caller's commit
    /// (`c.relay`).
    fn mailbox_key(&mut self, c: &mut Changes) -> MailboxSecretKey {
        self.saved_mailbox_key().unwrap_or_else(|| {
            let key = MailboxSecretKey::generate();
            self.relay.secret = Some(key.to_bytes());
            c.relay = true;
            key
        })
    }

    /// This phone's mailbox key, if it ever needed one.
    pub(crate) fn saved_mailbox_key(&self) -> Option<MailboxSecretKey> {
        MailboxSecretKey::from_bytes(&self.relay.secret?).ok()
    }

    /// Queues `note` for `peer`. False without a pairwise session.
    fn note(
        &mut self,
        peer: PublicKey,
        note: RelayNote,
        c: &mut Changes,
        out: &mut Outgoing,
    ) -> bool {
        let Ok(d) = self.crypto.seal_relay(peer, note) else {
            return false;
        };
        self.queue(d, c, out);
        c.sessions = true;
        true
    }

    /// Saves a changed [`Relay`]; if that fails, it's as it was in `old`.
    fn commit_relay(&mut self, old: Relay, mut c: Changes) -> Result<(), NodeError> {
        c.relay = true;
        self.commit(c).inspect_err(|_| self.relay = old)
    }

    fn list(&mut self, c: &mut Changes) -> MailboxList {
        MailboxList {
            revision: self.relay.revision,
            key: self.mailbox_key(c).public().to_bytes(),
            holders: self.relay.told.clone(),
        }
    }

    /// Tells every contact who the holders are now, if that changed.
    fn publish_list(&mut self, c: &mut Changes, out: &mut Outgoing) {
        let now = self.relay.holders();
        if now == self.relay.told {
            return;
        }
        self.relay.told = now;
        self.relay.revision += 1;
        c.relay = true;
        let list = self.list(c);
        let contacts: Vec<PublicKey> = self.contacts.keys().copied().collect();
        for peer in contacts {
            // Without a session yet: told once there is one ([`Node::greet`]).
            self.note(peer, RelayNote::Mailbox(list.clone()), c, out);
        }
    }

    /// A pairwise session with `peer` started: tells them the holders.
    pub(crate) fn greet(&mut self, peer: PublicKey, c: &mut Changes, out: &mut Outgoing) {
        if self.contacts.contains_key(&peer) && self.relay.revision > 0 {
            let list = self.list(c);
            self.note(peer, RelayNote::Mailbox(list), c, out);
        }
    }

    // ---------- commands ----------

    /// Asks contact `friend` to hold this phone's mail. Their owner decides.
    pub fn ask_to_hold(&mut self, friend: PublicKey) -> Result<Outgoing, NodeError> {
        if !self.contacts.contains_key(&friend) {
            return Err(NodeError::NotAContact);
        }
        let mut out = Outgoing::default();
        if matches!(
            self.relay.helpers.get(&friend),
            Some(Helper::Asked | Helper::Yes { .. })
        ) {
            return Ok(out);
        }
        let (old, mut c) = (self.relay.clone(), Changes::default());
        if !self.note(friend, RelayNote::Ask, &mut c, &mut out) {
            return Err(NodeError::OutOfReach(friend));
        }
        self.relay.helpers.insert(friend, Helper::Asked);
        self.commit_relay(old, c)?;
        Ok(out)
    }

    /// The owner's answer to `friend`, who asked this phone to hold their
    /// mail. Nothing happens if they didn't ask.
    pub fn answer_hold(&mut self, friend: PublicKey, yes: bool) -> Result<Outgoing, NodeError> {
        let mut out = Outgoing::default();
        if !self.relay.asked_me.contains(&friend) {
            return Ok(out);
        }
        let (old, mut c) = (self.relay.clone(), Changes::default());
        self.relay.asked_me.remove(&friend);
        let yes = yes && !self.relay.off;
        if yes {
            self.relay.holding.insert(friend);
        }
        self.answer(friend, yes, &mut c, &mut out);
        self.commit_relay(old, c)?;
        Ok(out)
    }

    fn answer(&mut self, friend: PublicKey, yes: bool, c: &mut Changes, out: &mut Outgoing) {
        let key = yes.then(|| self.mailbox_key(c).public().to_bytes());
        self.note(friend, RelayNote::Answer { key }, c, out);
    }

    /// Stops holding `friend`'s mail; they are told. What is already held
    /// stays until they pick it up or it expires, so the receipts given for
    /// it stay true.
    pub fn stop_holding(&mut self, friend: PublicKey) -> Result<Outgoing, NodeError> {
        let (old, mut c) = (self.relay.clone(), Changes::default());
        let mut out = Outgoing::default();
        if self.relay.holding.remove(&friend) {
            self.answer(friend, false, &mut c, &mut out);
            self.commit_relay(old, c)?;
        }
        Ok(out)
    }

    /// Stops asking `friend` to hold this phone's mail; they and the
    /// contacts are told. Mail they still have is picked up.
    pub fn stop_asking(&mut self, friend: PublicKey, now: u64) -> Result<Outgoing, NodeError> {
        let (old, mut c) = (self.relay.clone(), Changes::default());
        let mut out = Outgoing::default();
        match self.relay.helpers.get(&friend) {
            Some(Helper::Yes { .. }) => {
                self.relay.helpers.insert(friend, Helper::Ended { at: now });
            }
            Some(Helper::Asked) => {
                self.relay.helpers.remove(&friend);
            }
            _ => return Ok(out),
        }
        self.note(friend, RelayNote::Stop, &mut c, &mut out);
        self.publish_list(&mut c, &mut out);
        self.commit_relay(old, c)?;
        Ok(out)
    }

    /// Turns relaying for friends on or off as a whole (Settings). Off:
    /// every friend this phone holds mail for is told, new asks are
    /// declined, and nothing is passed on for others.
    pub fn set_relay_for_friends(&mut self, on: bool) -> Result<Outgoing, NodeError> {
        let mut out = Outgoing::default();
        if self.relay.off != on {
            return Ok(out);
        }
        let (old, mut c) = (self.relay.clone(), Changes::default());
        self.relay.off = !on;
        if !on {
            for friend in std::mem::take(&mut self.relay.asked_me) {
                self.answer(friend, false, &mut c, &mut out);
            }
            for friend in std::mem::take(&mut self.relay.holding) {
                self.answer(friend, false, &mut c, &mut out);
            }
            self.passes.clear();
        }
        self.commit_relay(old, c)?;
        Ok(out)
    }

    /// Sets how much mail this phone holds for friends (Settings).
    pub fn set_mail_limits(
        &mut self,
        total_bytes: u64,
        per_friend_bytes: u64,
        max_blob: usize,
    ) -> Result<Result<(), LimitError>, NodeError> {
        let limits = match Limits::new(total_bytes, per_friend_bytes)
            .and_then(|l| l.with_max_blob(max_blob))
        {
            Ok(l) => l,
            Err(e) => return Ok(Err(e)),
        };
        let old = self.relay.clone();
        self.relay.limits = Some((total_bytes, per_friend_bytes, max_blob as u64));
        self.commit_relay(old, Changes::default())?;
        self.mail.set_limits(limits);
        Ok(Ok(()))
    }

    // ---------- queries ----------

    /// Is relaying for friends on?
    pub fn relays_for_friends(&self) -> bool {
        !self.relay.off
    }

    /// How much mail this phone holds for friends at most.
    pub fn mail_limits(&self) -> Limits {
        self.mail.limits()
    }

    /// Friends who asked this phone to hold their mail and wait for the
    /// owner's answer.
    pub fn hold_requests(&self) -> impl Iterator<Item = &PublicKey> {
        self.relay.asked_me.iter()
    }

    /// Does this phone hold `friend`'s mail?
    pub fn holds_mail_for(&self, friend: PublicKey) -> bool {
        self.relay.holding.contains(&friend)
    }

    /// Where `friend` stands, if this phone asked them to hold its mail.
    pub fn helper(&self, friend: PublicKey) -> Option<Helper> {
        self.relay.helpers.get(&friend).copied()
    }

    /// Friends who may hold mail for this phone now: those who said yes,
    /// and those who stopped less than a mail's lifetime ago.
    pub(crate) fn pick_up_from(&self, now: u64) -> Vec<PublicKey> {
        let may_hold = |h: &Helper| match h {
            Helper::Yes { .. } => true,
            Helper::Ended { at } => now < at.saturating_add(EXPIRY_SECS),
            Helper::Asked | Helper::No => false,
        };
        self.relay
            .helpers
            .iter()
            .filter(|(_, h)| may_hold(h))
            .map(|(id, _)| *id)
            .collect()
    }

    // ---------- notes from friends ----------

    /// Takes a note from contact `from` (saved by the caller's commit).
    pub(crate) fn take_note(
        &mut self,
        from: PublicKey,
        note: RelayNote,
        now: u64,
        c: &mut Changes,
        out: &mut Outgoing,
    ) {
        if !self.contacts.contains_key(&from) {
            return;
        }
        c.relay = true;
        match note {
            RelayNote::Ask if self.relay.off => self.answer(from, false, c, out),
            // They ask again (their phone forgot): the owner said yes before.
            RelayNote::Ask if self.relay.holding.contains(&from) => {
                self.answer(from, true, c, out);
            }
            RelayNote::Ask => {
                self.relay.asked_me.insert(from);
            }
            RelayNote::Answer { key } => {
                // Only an answer to this phone's own ask counts.
                let since = match self.relay.helpers.get(&from) {
                    Some(Helper::Asked) => now,
                    Some(Helper::Yes { since, .. }) => *since,
                    _ => return,
                };
                let was_yes = matches!(self.relay.helpers[&from], Helper::Yes { .. });
                let helper = match key {
                    Some(key) if MailboxPublicKey::from_bytes(key).is_ok() => {
                        Helper::Yes { key, since }
                    }
                    // They held mail until now: it is still picked up.
                    _ if was_yes => Helper::Ended { at: now },
                    _ => Helper::No,
                };
                self.relay.helpers.insert(from, helper);
                self.publish_list(c, out);
            }
            RelayNote::Stop => {
                self.relay.asked_me.remove(&from);
                self.relay.holding.remove(&from);
            }
            RelayNote::Mailbox(list) => {
                let newer = self
                    .relay
                    .lists
                    .get(&from)
                    .is_none_or(|old| list.revision > old.revision);
                if newer && list.is_valid(from) {
                    self.relay.lists.insert(from, list);
                }
            }
        }
    }

    /// `other` is no longer a contact (or their key moved): everything
    /// about mail with them goes (K213).
    pub(crate) fn forget_mail_of(&mut self, other: PublicKey, c: &mut Changes, out: &mut Outgoing) {
        if self.mail.drop_slot(&other) > 0 {
            self.mail_dirty = true;
        }
        self.relay.asked_me.remove(&other);
        self.relay.holding.remove(&other);
        self.relay.lists.remove(&other);
        self.relay.helpers.remove(&other);
        self.publish_list(c, out);
        c.relay = true;
        self.mail_tried.remove(&other);
        self.passes.retain(|p| p.from != other && p.holder != other);
        let gone: Vec<u64> = self
            .letters
            .iter()
            .filter(|(_, l)| l.to == other)
            .map(|(n, _)| *n)
            .collect();
        for n in gone {
            self.letters.remove(&n);
            c.letters.insert(n);
        }
    }
}

#[cfg(all(test, feature = "dev"))]
mod tests {
    use super::*;
    use crate::node::tests::{node_in_a_group, phone};

    fn take(node: &mut Node, from: PublicKey, note: RelayNote) {
        let (mut c, mut out) = (Changes::default(), Outgoing::default());
        node.take_note(from, note, 100, &mut c, &mut out);
        node.commit(c).unwrap();
    }

    fn list(revision: u64, holders: &[PublicKey]) -> RelayNote {
        let holder = |id: &PublicKey| Holder {
            id: *id,
            key: [9; 32],
        };
        RelayNote::Mailbox(MailboxList {
            revision,
            key: [8; 32],
            holders: holders.iter().map(holder).collect(),
        })
    }

    /// 🔒 A yes nobody asked for doesn't make someone a holder.
    #[test]
    fn an_answer_to_nothing_is_ignored() {
        let (mut node, _, peer) = node_in_a_group();
        let yes = RelayNote::Answer { key: Some([7; 32]) };
        take(&mut node, peer, yes);
        assert_eq!(node.helper(peer), None);
        assert!(node.relay.holders().is_empty());
    }

    /// 🔒 Only contacts are listened to.
    #[test]
    fn a_stranger_can_ask_and_say_nothing() {
        let (mut node, _, _) = node_in_a_group();
        let stranger = phone(9).id();
        take(&mut node, stranger, RelayNote::Ask);
        take(&mut node, stranger, list(1, &[]));
        assert_eq!(node.hold_requests().count(), 0);
        assert!(node.relay.lists.is_empty());
    }

    /// 🔒 A replayed older list doesn't bring back a holder who stopped, and
    /// a list that names too many, or its owner, is ignored.
    #[test]
    fn only_a_newer_valid_list_counts() {
        let (mut node, _, peer) = node_in_a_group();
        let who: Vec<PublicKey> = (10..14).map(|i| phone(i).id()).collect();
        take(&mut node, peer, list(2, &who[..1]));
        take(&mut node, peer, list(1, &who[..2]));
        take(&mut node, peer, list(2, &who[..2]));
        take(&mut node, peer, list(3, &who));
        take(&mut node, peer, list(3, &[peer]));
        assert_eq!(node.relay.lists[&peer].revision, 2);
        assert_eq!(node.relay.lists[&peer].holders.len(), 1);
        take(&mut node, peer, list(3, &[]));
        assert!(node.relay.lists[&peer].holders.is_empty());
    }
}
