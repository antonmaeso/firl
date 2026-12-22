//! Mail through friends (ADR 0043 §8): leaving it for someone who can't be
//! reached, passing it on, keeping it, and picking it up.
//!
//! - **Sender.** What a contact is missing (key shares waiting in the
//!   outbox, this phone's own messages in shared groups) is sealed once into
//!   **letters** and saved. Each is left with up to [`COPIES`] of the
//!   contact's holders. A holder's receipt is checked before the
//!   letter counts as held. A letter goes once the contact is known to have
//!   what is in it.
//! - **Go-between.** The sender asks a friend who is online to pass the
//!   deposit on, so the holder doesn't see who wrote. The go-between can't
//!   open it.
//! - **Holder.** Keeps mail only for friends its owner said yes to
//!   (`relay.rs`), within the limits of `firl-mailbox`.
//! - **Receiver.** What it picks up is treated as if the sender had
//!   delivered it: Olm says who wrote it, the rules decide the rest.

use crate::identity::random_bytes;
use crate::mail_log::Step;
use crate::node::{Node, NodeError, Outgoing};
use crate::persist::Changes;
use firl_engine::sessions::Received;
use firl_engine::sync::Response;
use firl_mailbox::{
    open_deposit, open_letter, seal_deposit, seal_letter, MailboxPublicKey, EXPIRY_SECS,
    MAX_DEPOSIT, MAX_LETTER,
};
use firl_protocol::records::{Direct, GroupId, MailboxBlob, Packet};
use firl_protocol::{decode_canonical, encode};
use firl_types::PublicKey;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// With how many holders a letter is left, so one being away or losing it
/// doesn't matter.
pub const COPIES: usize = 2;
/// Most letters waiting for one contact. More messages wait here, as
/// without mailboxes. Below the 40 skipped keys Olm keeps: if the contact
/// comes back and syncs directly first, none of the letters (nor the key
/// shares in the outbox) becomes unreadable.
pub const MAX_LETTERS: usize = 32;
/// Most deposits a go-between keeps to pass on, in all and per sender.
const MAX_PASSES: usize = 32;
const MAX_PASSES_EACH: usize = 8;
/// How long a go-between may take to say how it went.
const PASS_SECS: u64 = 60;
/// A go-between that couldn't pass something to a holder isn't asked for
/// that holder again for this long.
const NO_WAY_SECS: u64 = 60 * 60;
/// Without news, the holders of someone who is away are tried at most this
/// often.
const TRY_AGAIN_SECS: u64 = 120;
/// Room for what Olm, `Direct` and the sync reply add around a message.
const WRAPPING: usize = 512;

/// What a letter carries, to know when it isn't needed any more.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(crate) enum Carries {
    /// Pairwise message number `n` in the outbox (a key share, a Hello).
    Direct(u64),
    /// This phone's own message with this number in the group.
    Message(GroupId, u64),
}

/// Something sealed for a contact who couldn't be reached.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Letter {
    pub to: PublicKey,
    pub carries: Carries,
    pub made_at: u64,
    /// The sealed letter; empty once it expired.
    pub sealed: Vec<u8>,
    /// Who keeps it, and until when (from their receipts).
    pub held: BTreeMap<PublicKey, u64>,
}

/// A deposit a friend asked this phone to pass on.
#[derive(Clone, Debug)]
pub(crate) struct Pass {
    pub from: PublicKey,
    pub holder: PublicKey,
    pub deposit: Vec<u8>,
}

/// A deposit of this phone's a go-between is passing on.
#[derive(Clone)]
pub(crate) struct Passing {
    letter: u64,
    holder: PublicKey,
    receipt_key: [u8; 32],
    via: PublicKey,
    until: u64,
}

/// A deposit to make: `bytes` to `holder`.
#[derive(Clone)]
pub(crate) struct Deposit {
    pub letter: u64,
    pub holder: PublicKey,
    /// Secret, so not printable: with it a receipt could be made up.
    pub receipt_key: [u8; 32],
    pub bytes: Vec<u8>,
}

/// What the sender and a go-between call a deposit.
pub fn deposit_hash(deposit: &[u8]) -> [u8; 32] {
    firl_crypto::hash(&[b"firl/mailbox-deposit-id/1", deposit])
}

/// A holder's receipt that it keeps `letter` until `held_until`. Made with
/// the random key the sender put into the deposit, so only someone who
/// opened it can give one: not a go-between. (BLAKE3 with a secret first
/// part of fixed length is a sound MAC.)
pub fn receipt(receipt_key: &[u8; 32], letter: &[u8], held_until: u64) -> [u8; 32] {
    let until = held_until.to_be_bytes();
    firl_crypto::hash(&[b"firl/mailbox-receipt/1", receipt_key, &until, letter])
}

// ---------- the sender ----------

impl Node {
    /// Is there a holder to leave mail for `peer` with?
    fn has_mailbox(&self, peer: PublicKey) -> bool {
        let me = self.id();
        self.contacts.contains_key(&peer)
            && self
                .relay
                .lists
                .get(&peer)
                .is_some_and(|l| l.holders.iter().any(|h| h.id != me))
    }

    /// Is the letter of no more use: delivered, or for a group one of the
    /// two left?
    fn settled(&self, l: &Letter) -> bool {
        match l.carries {
            Carries::Direct(n) => !self.outbox.get(&l.to).is_some_and(|m| m.contains_key(&n)),
            Carries::Message(g, seq) => {
                !self.shares(g, l.to) || self.reached(g).get(&l.to).is_none_or(|n| *n >= seq)
            }
        }
    }

    /// Drops letters that arrived, and empties expired ones (they stay
    /// listed, so the same message isn't sealed again and again).
    fn tidy_letters(&mut self, now: u64, c: &mut Changes) {
        let settled: Vec<u64> = self
            .letters
            .iter()
            .filter(|(_, l)| self.settled(l))
            .map(|(n, _)| *n)
            .collect();
        let mut done = BTreeMap::new();
        for n in settled {
            if let Some(l) = self.letters.remove(&n) {
                *done.entry(l.to).or_insert(0) += 1;
            }
            c.letters.insert(n);
        }
        for (to, letters) in done {
            self.trace(now, Step::Done { to, letters });
        }
        for (n, l) in &mut self.letters {
            if !l.sealed.is_empty() && now >= l.made_at.saturating_add(EXPIRY_SECS) {
                l.sealed.clear();
                l.held.clear();
                c.letters.insert(*n);
            }
        }
    }

    /// Seals what `peer` is missing and has no letter yet. Saved before it
    /// returns (sealing moves the ratchet, K32). True if it's worth trying
    /// the holders now: something is new, or the last try was a while ago.
    pub(crate) fn write_letters(&mut self, peer: PublicKey, now: u64) -> Result<bool, NodeError> {
        let mut c = Changes::default();
        self.tidy_letters(now, &mut c);
        let reachable = self.has_mailbox(peer);
        let new = match reachable {
            true => self.seal_missing(peer, now),
            false => Vec::new(),
        };
        c.sessions = !new.is_empty();
        c.letters.extend(&new);
        if !c.letters.is_empty() {
            if let Err(e) = self.commit(c) {
                for n in new {
                    self.letters.remove(&n);
                }
                return Err(e);
            }
        }
        if !reachable {
            return Ok(false);
        }
        if !new.is_empty() {
            let letters = new.len();
            self.trace(now, Step::Sealed { to: peer, letters });
        }
        let tried = self.mail_tried.get(&peer).copied();
        let due = tried.is_none_or(|t| now >= t.saturating_add(TRY_AGAIN_SECS));
        if new.is_empty() && !due {
            return Ok(false);
        }
        self.mail_tried.insert(peer, now);
        Ok(true)
    }

    /// Adds the letters `peer` needs; returns their numbers.
    fn seal_missing(&mut self, peer: PublicKey, now: u64) -> Vec<u64> {
        let key = self.relay.lists.get(&peer).map(|l| l.key);
        let Some(key) = key.and_then(|k| MailboxPublicKey::from_bytes(k).ok()) else {
            return Vec::new();
        };
        let mine: Vec<Carries> = self
            .letters
            .values()
            .filter(|l| l.to == peer)
            .map(|l| l.carries)
            .collect();
        let mut room = MAX_LETTERS.saturating_sub(mine.len());
        let mut new = Vec::new();
        let mut add = |node: &mut Node, carries, d: &Direct| {
            let Ok(sealed) = seal_letter(key, &encode(d)) else {
                return false;
            };
            let n = node.letters.keys().next_back().map_or(0, |n| n + 1);
            let letter = Letter {
                to: peer,
                carries,
                made_at: now,
                sealed,
                held: BTreeMap::new(),
            };
            node.letters.insert(n, letter);
            new.push(n);
            true
        };
        // Keys first: the messages are read with them.
        for (n, d) in self.outbox_for(peer) {
            if room > 0 && !mine.contains(&Carries::Direct(n)) {
                room -= usize::from(add(self, Carries::Direct(n), &d));
            }
        }
        let me = self.id();
        let groups: Vec<GroupId> = self.groups.keys().copied().collect();
        for group in groups {
            if !self.shares(group, peer) {
                continue;
            }
            let has = self.reached(group).get(&peer).copied().unwrap_or(0);
            let written = mine.iter().filter_map(|c| match c {
                Carries::Message(g, seq) if *g == group => Some(*seq),
                _ => None,
            });
            let first = written.max().unwrap_or(0).max(has) + 1;
            let last = self.groups[&group].last_seq(me);
            for seq in first..=last {
                let envelopes = self.groups[&group].range(me, seq, seq);
                let payload = encode(&Response::Messages(envelopes));
                // In order or not at all: a later message without this one
                // couldn't be shown anyway.
                if room == 0 || payload.len() + WRAPPING > MAX_LETTER {
                    break;
                }
                let Ok(d) = self.crypto.seal_sync(peer, group, payload) else {
                    break;
                };
                if !add(self, Carries::Message(group, seq), &d) {
                    break;
                }
                room -= 1;
            }
        }
        new
    }

    /// The next deposit to make for `peer`, not with a holder in `skip`.
    pub(crate) fn next_deposit(
        &mut self,
        peer: PublicKey,
        skip: &BTreeSet<PublicKey>,
        now: u64,
    ) -> Option<Deposit> {
        self.passing.retain(|_, p| {
            let waiting = now < p.until;
            if !waiting {
                self.no_way.insert((p.via, p.holder), now);
            }
            waiting
        });
        let me = self.id();
        let list = self.relay.lists.get(&peer)?;
        let holders: Vec<_> = list.holders.iter().filter(|h| h.id != me).collect();
        let want = COPIES.min(holders.len());
        for (n, l) in self.letters.iter().filter(|(_, l)| l.to == peer) {
            if l.sealed.is_empty() {
                continue;
            }
            let mut placed: BTreeSet<PublicKey> = l
                .held
                .iter()
                .filter(|(_, until)| now < **until)
                .map(|(h, _)| *h)
                .collect();
            let on_the_way = self.passing.values().filter(|p| p.letter == *n);
            placed.extend(on_the_way.map(|p| p.holder));
            if placed.len() >= want {
                continue;
            }
            for h in &holders {
                if placed.contains(&h.id) || skip.contains(&h.id) {
                    continue;
                }
                // A key that isn't one: the next holder may do.
                let receipt_key = random_bytes();
                let sealed = MailboxPublicKey::from_bytes(h.key)
                    .and_then(|key| seal_deposit(key, peer.as_bytes(), &receipt_key, &l.sealed));
                if let Ok(bytes) = sealed {
                    return Some(Deposit {
                        letter: *n,
                        holder: h.id,
                        receipt_key,
                        bytes,
                    });
                }
            }
        }
        None
    }

    /// Of `online`, the friends to ask to pass mail for `peer` to `holder`:
    /// not one of `peer`'s holders, who could tell whose mail it is.
    pub(crate) fn go_betweens(
        &self,
        peer: PublicKey,
        holder: PublicKey,
        online: &[PublicKey],
        now: u64,
    ) -> Vec<PublicKey> {
        let holders = self.relay.lists.get(&peer).map(|l| &l.holders);
        let is_holder = |id: PublicKey| holders.is_some_and(|hs| hs.iter().any(|h| h.id == id));
        let failed = |id: PublicKey| {
            self.no_way
                .get(&(id, holder))
                .is_some_and(|t| now < t.saturating_add(NO_WAY_SECS))
        };
        online
            .iter()
            .copied()
            .filter(|id| self.contacts.contains_key(id) && *id != peer)
            .filter(|id| !is_holder(*id) && !failed(*id))
            .collect()
    }

    /// `via` took the deposit to pass on.
    pub(crate) fn passed_on(&mut self, d: &Deposit, via: PublicKey, now: u64) {
        let passing = Passing {
            letter: d.letter,
            holder: d.holder,
            receipt_key: d.receipt_key,
            via,
            until: now.saturating_add(PASS_SECS),
        };
        self.passing.insert(deposit_hash(&d.bytes), passing);
        let holder = d.holder;
        self.trace(now, Step::WithGoBetween { via, holder });
    }

    /// `holder` refused `letter`, didn't answer, or gave no right receipt.
    pub(crate) fn not_taken(&mut self, letter: u64, holder: PublicKey, now: u64) {
        if let Some(to) = self.letters.get(&letter).map(|l| l.to) {
            self.trace(now, Step::NotTaken { to, holder });
        }
    }

    /// `via` can't pass anything to `holder`.
    pub(crate) fn no_way(&mut self, via: PublicKey, holder: PublicKey, now: u64) {
        self.no_way.insert((via, holder), now);
    }

    /// `holder` answered a deposit of `letter` made with `receipt_key`. True
    /// if its receipt counts.
    pub(crate) fn on_receipt(
        &mut self,
        letter: u64,
        holder: PublicKey,
        receipt_key: &[u8; 32],
        (held_until, proof): (u64, [u8; 32]),
        now: u64,
    ) -> bool {
        let Some(l) = self.letters.get_mut(&letter) else {
            return false;
        };
        if held_until <= now || proof != receipt(receipt_key, &l.sealed, held_until) {
            return false;
        }
        l.held.insert(holder, held_until);
        let to = l.to;
        self.trace(now, Step::Left { to, holder });
        let mut c = Changes::default();
        c.letters.insert(letter);
        // Not saved: left with them again after a restart, and kept once.
        let _ = self.commit(c);
        true
    }

    /// Go-between `from` says how a deposit went.
    fn on_passed(
        &mut self,
        from: PublicKey,
        deposit: [u8; 32],
        receipt: Option<(u64, [u8; 32])>,
        now: u64,
    ) {
        // Only the one it was given to may say.
        if self.passing.get(&deposit).is_none_or(|p| p.via != from) {
            return;
        }
        let p = self.passing.remove(&deposit).expect("just looked up");
        let kept =
            receipt.is_some_and(|r| self.on_receipt(p.letter, p.holder, &p.receipt_key, r, now));
        if !kept {
            self.no_way.insert((from, p.holder), now);
            self.not_taken(p.letter, p.holder, now);
            // Another way is tried at once.
            if let Some(l) = self.letters.get(&p.letter) {
                self.mail_tried.remove(&l.to);
            }
        }
    }

    /// This phone's messages in `group` a holder gave a receipt for, and for
    /// whom ([`crate::watch`]).
    pub(crate) fn held_with_friends(&self, group: GroupId) -> BTreeSet<(u64, PublicKey)> {
        self.letters
            .values()
            .filter(|l| !l.held.is_empty())
            .filter_map(|l| match l.carries {
                Carries::Message(g, seq) if g == group => Some((seq, l.to)),
                _ => None,
            })
            .collect()
    }

    /// For whom this phone's message `seq` in `group` waits with a friend:
    /// they don't have it yet, and a holder's receipt says it's kept.
    pub fn with_a_friend(&self, group: GroupId, seq: u64, now: u64) -> BTreeSet<PublicKey> {
        self.letters
            .values()
            .filter(|l| l.carries == Carries::Message(group, seq))
            .filter(|l| l.held.values().any(|until| now < *until) && !self.settled(l))
            .map(|l| l.to)
            .collect()
    }
}

// ---------- the go-between and the holder ----------

impl Node {
    /// Answers a mailbox packet from contact `from`.
    pub(crate) fn on_mail_packet(&mut self, from: PublicKey, packet: Packet, now: u64) -> Packet {
        match packet {
            Packet::MailboxDeposit { deposit } => self
                .keep_mail(from, &deposit, now)
                .unwrap_or(Packet::Refused),
            Packet::MailboxPass { holder, deposit } => self.take_pass(from, holder, deposit, now),
            Packet::MailboxPassed { deposit, receipt } => {
                self.on_passed(from, deposit, receipt, now);
                Packet::Ack
            }
            Packet::MailboxFetch { slot } if slot == from => {
                Packet::MailboxBlobs(self.mail_for_pickup(now, &slot))
            }
            Packet::MailboxAck { slot, ids } if slot == from => {
                let letters = self.mail.ack(&slot, &ids);
                if letters == 0 {
                    return Packet::Ack;
                }
                if self.save_mail().is_err() {
                    return Packet::Refused;
                }
                let owner = slot;
                self.trace(now, Step::PickedUp { owner, letters });
                Packet::Ack
            }
            _ => Packet::Refused,
        }
    }

    /// Keeps a deposit handed over by `from`, for a friend the owner said
    /// yes to. The answer is a receipt; `None` if it isn't kept.
    fn keep_mail(&mut self, from: PublicKey, deposit: &[u8], now: u64) -> Option<Packet> {
        let Some((d, owner)) = self.open_mail(deposit) else {
            self.trace(now, Step::Unusable { from });
            return None;
        };
        if !self.relay.holding.contains(&owner) || !self.contacts.contains_key(&owner) {
            self.trace(now, Step::NotAgreed { from });
            return None;
        }
        self.expire_mail(now);
        let kept = match self.mail.deposit(now, owner, from, d.letter.clone()) {
            Ok(kept) => kept,
            Err(why) => {
                self.trace(now, Step::NoRoom { owner, from, why });
                return None;
            }
        };
        if self.save_mail().is_err() {
            self.trace(now, Step::Unusable { from });
            return None;
        }
        let bytes = d.letter.len();
        self.trace(now, Step::Kept { owner, from, bytes });
        Some(Packet::MailboxKept {
            held_until: kept.held_until,
            proof: receipt(&d.receipt_key, &d.letter, kept.held_until),
        })
    }

    /// What is in a deposit made to this phone, and whose mail it is.
    fn open_mail(&self, deposit: &[u8]) -> Option<(firl_mailbox::Deposit, PublicKey)> {
        if deposit.len() > MAX_DEPOSIT {
            return None;
        }
        let d = open_deposit(&self.saved_mailbox_key()?, deposit).ok()?;
        let owner = firl_crypto::parse_public_key(&d.slot).ok()?;
        Some((d, owner))
    }

    /// Forgets mail nobody picked up in time; saved with the next change.
    pub(crate) fn expire_mail(&mut self, now: u64) {
        let letters = self.mail.expire(now);
        if letters > 0 {
            self.mail_dirty = true;
            self.trace(now, Step::Expired { letters });
        }
    }

    /// Deletes mail nobody picked up in time, also when no one leaves or
    /// fetches any. If the database fails, the next change saves it.
    pub(crate) fn drop_old_mail(&mut self, now: u64) {
        self.expire_mail(now);
        if self.mail_dirty {
            let _ = self.save_mail();
        }
    }

    /// Takes a deposit to pass on to `holder`, a contact of this phone.
    fn take_pass(
        &mut self,
        from: PublicKey,
        holder: PublicKey,
        deposit: Vec<u8>,
        now: u64,
    ) -> Packet {
        let each = self.passes.iter().filter(|p| p.from == from).count();
        let ok = !self.relay.off
            && holder != from
            && self.contacts.contains_key(&holder)
            && deposit.len() <= MAX_DEPOSIT
            && self.passes.len() < MAX_PASSES
            && each < MAX_PASSES_EACH;
        if !ok {
            self.trace(now, Step::WouldNotPass { from, holder });
            return Packet::Refused;
        }
        self.trace(now, Step::TookToPass { from, holder });
        self.passes.push(Pass {
            from,
            holder,
            deposit,
        });
        Packet::Ack
    }

    /// Deposits to pass on now.
    pub(crate) fn take_passes(&mut self) -> Vec<Pass> {
        std::mem::take(&mut self.passes)
    }

    /// Is there a deposit to pass on?
    pub(crate) fn has_passes(&self) -> bool {
        !self.passes.is_empty()
    }
}

// ---------- the receiver ----------

impl Node {
    /// Takes the mail a holder kept for this phone. Returns the ids to
    /// acknowledge: all of them, since one that doesn't open never will (a
    /// second copy, or not from a contact).
    pub(crate) fn take_mail(
        &mut self,
        blobs: Vec<MailboxBlob>,
        now: u64,
    ) -> Result<(Vec<u64>, Outgoing), NodeError> {
        let (mut c, mut out) = (Changes::default(), Outgoing::default());
        let mut groups = BTreeSet::new();
        let ids = blobs.iter().map(|b| b.id).collect();
        // Without a key nobody could seal anything for this phone.
        let Some(key) = self.saved_mailbox_key() else {
            return Ok((ids, out));
        };
        for b in blobs {
            let direct = open_letter(&key, &b.sealed)
                .ok()
                .and_then(|plain| decode_canonical::<Direct>(&plain).ok());
            if let Some(d) = direct.filter(|d| self.contacts.contains_key(&d.from)) {
                groups.extend(self.take_letter(&d, now, &mut c, &mut out));
            }
        }
        self.commit(c)?;
        for group in groups {
            self.after_messages(group, now);
        }
        Ok((ids, out))
    }

    /// One letter from contact `d.from`. Returns the group it brought a
    /// message for.
    fn take_letter(
        &mut self,
        d: &Direct,
        now: u64,
        c: &mut Changes,
        out: &mut Outgoing,
    ) -> Option<GroupId> {
        c.sessions = true;
        let received = self.crypto.receive(d).ok()?;
        let Received::Sync { group, payload } = received else {
            self.take_received(d.from, received, now, c, out);
            return None;
        };
        let Ok(Response::Messages(msgs)) = decode_canonical(&payload.0) else {
            return None;
        };
        for m in msgs {
            // A sender leaves only their own messages.
            if m.author == d.from && m.group == group {
                self.take_message(m, now, c);
            }
        }
        Some(group)
    }
}

#[cfg(all(test, feature = "dev"))]
mod tests {
    use super::*;
    use crate::node::tests::{node_in_a_group, phone};

    /// 🔒 Only the friend a deposit was given to may say how it went:
    /// anyone else could make the sender give up on it, or leave it twice.
    #[test]
    fn only_the_go_between_may_report() {
        let (mut node, _, _) = node_in_a_group();
        let (via, holder, other) = (phone(10).id(), phone(11).id(), phone(12).id());
        let d = Deposit {
            letter: 0,
            holder,
            receipt_key: [5; 32],
            bytes: vec![1; 100],
        };
        node.passed_on(&d, via, 100);
        let hash = deposit_hash(&d.bytes);
        node.on_passed(other, hash, None, 101);
        assert!(node.passing.contains_key(&hash));
        assert!(node.no_way.is_empty());
        node.on_passed(via, hash, None, 101);
        assert!(node.passing.is_empty());
        assert!(node.no_way.contains_key(&(via, holder)));
    }

    /// 🔒 A receipt is for one deposit, one letter and one time.
    #[test]
    fn a_receipt_covers_the_time_and_the_exact_bytes() {
        let r = receipt(&[5; 32], b"letter", 100);
        assert_eq!(r, receipt(&[5; 32], b"letter", 100));
        assert_ne!(r, receipt(&[6; 32], b"letter", 100), "another deposit");
        assert_ne!(r, receipt(&[5; 32], b"Letter", 100), "other bytes");
        assert_ne!(r, receipt(&[5; 32], b"letter", 101), "another time");
    }
}
