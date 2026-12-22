//! Removing a contact (ADR 0005, 0039): one side is enough, and whoever
//! removes the other leaves the groups they share.
//!
//! The signed unfriend is kept with the removed person and posted into
//! every group both are in, also into ones that turn up later (someone who
//! hasn't heard may still start one with both). It goes nowhere else: other
//! people don't need to know.
//!
//! Whoever this phone left behind in a group must still hear about it, but
//! it no longer counts as a member there. So it keeps a list of
//! **farewells**: members to poke until they ask for that group once.

use crate::node::{Contact, Node, NodeError, Outgoing};
use crate::persist::Changes;
use crate::replica::ComposeError;
use firl_protocol::records::{Body, ContactRevocation, EndpointCert, GroupId, GroupRevocation};
use firl_types::PublicKey;

/// Someone who was a contact, until one of the two removed the other.
#[derive(Clone, Debug)]
pub(crate) struct Removed {
    /// What this phone knew about them.
    pub contact: Contact,
    /// The signed unfriend: this phone's own, or theirs.
    pub unfriend: ContactRevocation,
}

impl Node {
    /// Removes contact `other` and leaves the groups shared with them.
    /// Needs no network: the others hear when they're in reach.
    pub fn unfriend(&mut self, other: PublicKey, now: u64) -> Result<(), NodeError> {
        let contact = self.contacts.get(&other).ok_or(NodeError::NotAContact)?;
        // Never before the meeting it cancels, even if a clock went back.
        let at = now.max(contact.cert.body.met_at);
        let unfriend = ContactRevocation::sign(self.id(), other, at, |b| self.identity.sign(b))
            .map_err(|_| NodeError::Compose(ComposeError::Signing))?;
        self.remove(other, unfriend)?;
        self.post_unfriends(now);
        Ok(())
    }

    /// Moves a contact to the removed ones, saved.
    fn remove(&mut self, other: PublicKey, unfriend: ContactRevocation) -> Result<(), NodeError> {
        let Some(contact) = self.contacts.remove(&other) else {
            return Ok(());
        };
        let back = contact.clone();
        self.removed.insert(other, Removed { contact, unfriend });
        // Someone removed is never woken by this phone again.
        let token = self.wake_tokens.remove(&other);
        let mut c = Changes::default();
        c.contacts.insert(other);
        c.wake_tokens.insert(other);
        // Mail for or through them stops too. The new list of holders waits
        // in the outbox, which `step` delivers.
        let relay = self.relay.clone();
        self.forget_mail_of(other, &mut c, &mut Outgoing::default());
        if let Err(e) = self.commit(c) {
            // Not saved, so not removed: the caller is told.
            self.removed.remove(&other);
            self.relay = relay;
            self.contacts.insert(other, back);
            if let Some(t) = token {
                self.wake_tokens.insert(other, t);
            }
            return Err(e);
        }
        Ok(())
    }

    /// Posts this phone's unfriends into every group where both people are
    /// active; it leaves those groups. What fails now (this phone is still
    /// catching up, K33) is tried again after the next sync and on every
    /// [`Node::tick`].
    pub(crate) fn post_unfriends(&mut self, now: u64) {
        let me = self.id();
        let mine: Vec<ContactRevocation> = self
            .removed
            .values()
            .filter(|r| r.unfriend.by == me)
            .map(|r| r.unfriend.clone())
            .collect();
        for r in mine {
            let shared: Vec<GroupId> = self
                .groups
                .iter()
                .filter(|(id, g)| {
                    g.is_active(me)
                        && g.is_active(g.current_key(r.other))
                        && g.last_seq(me) >= self.own_seq.get(id).copied().unwrap_or(0)
                })
                .map(|(id, _)| *id)
                .collect();
            for group in shared {
                let body = Body::Revoke(GroupRevocation::Contact(r.clone()));
                let _ = self.post_leaving(group, body, now);
            }
        }
    }

    /// Leaves `group`. Its messages stay here, read-only. Needs no network:
    /// the others hear when they're in reach.
    pub fn leave(&mut self, group: GroupId, now: u64) -> Result<(), NodeError> {
        self.post_leaving(group, Body::Leave, now)
    }

    /// Posts something that takes this phone out of `group`, and remembers
    /// whom to tell.
    fn post_leaving(&mut self, group: GroupId, body: Body, now: u64) -> Result<(), NodeError> {
        let g = self.groups.get(&group).ok_or(NodeError::UnknownGroup)?;
        let members = g.active_members();
        self.post(group, body, now)?;
        if !self.groups[&group].is_active(self.id()) {
            for m in members {
                // One left from an earlier time would count as told: they
                // heard that time from someone else.
                self.farewells.remove(&(group, m));
                self.owe_farewell(group, m);
            }
        }
        Ok(())
    }

    /// Removes contacts whose own unfriend of this phone's owner is in
    /// `group`: one side is enough. Only their signature counts, whoever
    /// passed it on, and never against a later meeting.
    pub(crate) fn learn_unfriends(&mut self, group: GroupId) {
        let me = self.id();
        let Some(g) = self.groups.get(&group) else {
            return;
        };
        let found: Vec<ContactRevocation> = g
            .envelopes()
            .filter_map(|e| match &e.body {
                Body::Revoke(GroupRevocation::Contact(r)) if r.other == me => Some(r),
                _ => None,
            })
            .filter(|r| {
                let known = self.contacts.get(&r.by);
                known.is_some_and(|c| r.revokes(&c.cert)) && r.verify().is_ok()
            })
            .cloned()
            .collect();
        for r in found {
            // Not saved: found again after the next sync.
            let _ = self.remove(r.by, r);
        }
    }

    /// `peer` still has to hear that this phone left `group`.
    pub(crate) fn owe_farewell(&mut self, group: GroupId, peer: PublicKey) {
        if peer == self.id() || !self.knows(peer) || !self.farewells.insert((group, peer)) {
            return;
        }
        self.new_farewells.push((group, peer));
        let mut c = Changes::default();
        c.farewells.insert((group, peer));
        // Not saved: they're told unless this phone restarts first, and
        // again when they next poke.
        let _ = self.commit(c);
    }

    /// Does `peer` still have to hear that this phone left `group`?
    pub(crate) fn owes_farewell(&self, group: GroupId, peer: PublicKey) -> bool {
        self.farewells.contains(&(group, peer))
            && self
                .groups
                .get(&group)
                .is_some_and(|g| !g.is_active(self.id()))
    }

    /// Farewells that came up since the last call (or since a restart).
    pub(crate) fn take_new_farewells(&mut self) -> Vec<(GroupId, PublicKey)> {
        std::mem::take(&mut self.new_farewells)
    }

    /// Was `peer` ever met: a contact now, or a removed one?
    pub(crate) fn knows(&self, peer: PublicKey) -> bool {
        self.contacts.contains_key(&peer) || self.removed.contains_key(&peer)
    }

    /// Where `peer` can be reached. Removed people too: they may still have
    /// to hear about it, or be owed earlier messages' keys.
    pub(crate) fn reach(&self, peer: PublicKey) -> Option<&EndpointCert> {
        let contact = self.contacts.get(&peer);
        contact
            .or_else(|| self.removed.get(&peer).map(|r| &r.contact))?
            .endpoint
            .as_ref()
    }
}
