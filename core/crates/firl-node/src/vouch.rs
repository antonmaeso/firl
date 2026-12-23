//! Three Amigos recovery (ADR 0063): friends vouch, in person, for the new
//! phone of someone who lost theirs. Choosing the friends is
//! [`crate::amigos`]; this is the recovery itself.
//!
//! **A friend** `F` (chosen by the owner of the lost key `K`):
//! 1. meets the new phone `N` by touch, like anyone, then says "this is
//!    `K`, who lost their phone": [`Node::vouch_for`] gives `N` the
//!    recovery cert of `K` (`Packet::LostCert`) if `F` is one of `K`'s
//!    chosen friends and hasn't vouched for another new phone of `K` in
//!    [`VOUCH_LIMIT_SECS`];
//! 2. signs the rotation `K → N` that `N` then asks for
//!    (`Packet::VouchAsk`), only for that `N` and that `K`;
//! 3. keeps the complete rotation `N` sends back (`Packet::Vouched`) and
//!    leaves it in its vouched slot in the directory for 30 days.
//!
//! **The new phone** `N`:
//! 1. takes the lost key's cert from a friend ([`Node::lost_key`]), only
//!    while it is new (no groups, no move, and it met only that key's
//!    friends);
//! 2. picks which friends will vouch ([`Node::choose_vouchers`]: a majority
//!    of them, at least 3) and asks each one it has met;
//! 3. with every signature, assembles the rotation, keeps it as its move
//!    and leaves it in the vouched slot of each friend who signed.
//!
//! **A contact** `C` of `K`:
//! 1. looks up the vouched slots of contacts silent for [`SILENT_SECS`],
//!    at most [`LOOKUPS_PER_ROUND`] contacts a round and each at most once
//!    a day (the driver adds a random slot per lookup, so the directory
//!    can't tell which are real);
//! 2. accepts a rotation only if it holds on its own, is signed by enough
//!    of the friends of the cert that counted when it was made, and its 48
//!    hours have passed;
//! 3. then finds `N`'s own card and hands it the old key as in a recovery
//!    with words; `N` answers, and `N` replaces `K` as a contact and in
//!    every shared group.

use crate::directory::{self, Kind, FUTURE_SLACK_SECS, MOVED_CARD_SECS};
use crate::node::{Node, NodeError, Outgoing};
use crate::persist::Changes;
use firl_ports::Slot;
use firl_protocol::records::{
    recovery_friends_needed, Authority, CarriedMove, EndpointCert, KeyRotation, Packet, ProofSet,
    RecoveryCert, RotationBody,
};
use firl_protocol::ProtocolVersion;
use firl_types::{PublicKey, Signature};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// A friend vouches for at most one new phone of the same key in this long
/// (30 days).
pub const VOUCH_LIMIT_SECS: u64 = 30 * 24 * 60 * 60;

/// Contacts silent this long (3 days) are looked for in the directory.
pub const SILENT_SECS: u64 = 3 * 24 * 60 * 60;

/// At most this many contacts are looked up a round.
pub const LOOKUPS_PER_ROUND: usize = 3;

/// Each contact is looked up at most this often (a day).
pub const LOOKUP_EVERY_SECS: u64 = 24 * 60 * 60;

/// A step of looking for contacts who moved to a new phone, for the app's
/// debug log (ADR 0081): fixed names, never whose key or phone it was. The
/// number that goes with it is named in each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LookStep {
    /// There is no directory to look in.
    NoDirectory,
    /// No contact's recovery cert is known, so none can be looked for.
    NobodyToLookFor,
    /// The next look is due in this many hours (rounded up).
    NextLook,
    /// Looking for this many contacts now.
    Looking,
    /// This many of a contact's slots couldn't be looked up.
    Unanswered,
    /// No move was in the slots; they held this many values.
    NoMove,
    /// This many moves were found.
    MoveFound,
    /// A words move was seen for the first time: its 48 hours start.
    FirstSeen,
    /// The move counts in this many hours (rounded up).
    Waiting,
    /// The old phone cancelled the move.
    Cancelled,
    /// The move's wait is over or unknown, but it doesn't check out.
    NotCounted,
    /// The new phone's own card wasn't found; its slot held this many values.
    NoCard,
    /// The new phone didn't answer.
    NoAnswer,
    /// The new phone refused, or its answer didn't check out.
    Refused,
    /// The new phone took the old one's place here.
    Followed,
}

/// Seconds as hours, rounded up.
pub(crate) fn hours(secs: u64) -> u64 {
    secs.div_ceil(60 * 60)
}

/// A rotation to sign must be this recent (a day): it is made just before
/// the friends are asked.
const ASK_FRESH_SECS: u64 = 24 * 60 * 60;

/// "Last heard" times are saved only when they moved this much (an hour).
const HEARD_STEP_SECS: u64 = 60 * 60;

/// What Three Amigos recovery keeps on disk (one record).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct Amigos {
    /// As a friend: the last rotation of each key this phone signed (the
    /// new key, and when).
    pub signed: BTreeMap<PublicKey, (PublicKey, u64)>,
    /// As a friend: complete rotations to leave in the directory, and
    /// since when.
    pub cards: BTreeMap<PublicKey, (KeyRotation, u64)>,
    /// As a new phone: the recovery under way.
    pub vouching: Option<Vouching>,
    /// When each contact was last heard from (to the hour).
    pub heard: BTreeMap<PublicKey, u64>,
    /// When each contact's vouched slots were last looked up.
    pub looked: BTreeMap<PublicKey, u64>,
    /// Keys a contact hinted (ADR 0069, item 4): look at their slots next
    /// round, whatever the usual schedule says.
    #[serde(default)]
    pub hinted: BTreeSet<PublicKey>,
    /// When a words move (old key, new key) was first seen here (ADR 0069).
    /// Its 48-hour wait counts from the later of this and the move's own
    /// date, so a backdated move can't skip the wait.
    #[serde(default)]
    pub words_seen: BTreeMap<(PublicKey, PublicKey), u64>,
}

/// A new phone's recovery under way.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Vouching {
    /// The lost key's recovery cert, from a friend.
    pub cert: RecoveryCert,
    /// The rotation to sign, once the vouchers are chosen.
    pub body: Option<RotationBody>,
    /// Signatures given so far.
    pub sigs: BTreeMap<PublicKey, Signature>,
}

/// A new phone's recovery under way, for a screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LostKey {
    /// The key lost.
    pub key: PublicKey,
    /// Its chosen recovery friends.
    pub friends: Vec<PublicKey>,
    /// How many of them must vouch.
    pub needed: usize,
    /// Those chosen to vouch (empty until [`Node::choose_vouchers`]).
    pub vouchers: Vec<PublicKey>,
    /// Those who signed.
    pub signed: Vec<PublicKey>,
    /// Every chosen friend signed: the phone took the old key's place.
    pub done: bool,
}

impl Node {
    // ---------- a friend ----------

    /// The owner says that `n`, met just now, is the new phone of contact
    /// `k`, who lost theirs. Gives `n` the lost key's recovery cert, so it
    /// can ask for this phone's signature. Refused unless `k` chose this
    /// phone as a recovery friend, and if it vouched for another new phone
    /// of `k` in the last 30 days.
    pub fn vouch_for(&mut self, n: PublicKey, k: PublicKey, now: u64) -> Result<Packet, NodeError> {
        let me = self.id();
        if n == k || !self.contacts.contains_key(&n) || !self.contacts.contains_key(&k) {
            return Err(NodeError::Recovery("meet their new phone first"));
        }
        let cert = self
            .contact_recovery_at(k, now)
            .filter(|c| c.body.friends.contains(&me))
            .cloned()
            .ok_or(NodeError::Recovery(
                "they didn't choose you as a recovery friend",
            ))?;
        if self.vouched_elsewhere(k, n, now) {
            return Err(NodeError::Recovery(
                "you vouched for another phone of theirs less than 30 days ago",
            ));
        }
        self.vouch_open.insert(n, k);
        Ok(Packet::LostCert(cert))
    }

    fn vouched_elsewhere(&self, k: PublicKey, n: PublicKey, now: u64) -> bool {
        self.amigos
            .signed
            .get(&k)
            .is_some_and(|(other, t)| *other != n && now < t.saturating_add(VOUCH_LIMIT_SECS))
    }

    /// `from` asks this phone to sign `body`: only the rotation of the key
    /// the owner named for `from` ([`Node::vouch_for`]), to `from`, by
    /// enough of that key's friends, this phone among them.
    pub(crate) fn on_vouch_ask(
        &mut self,
        from: PublicKey,
        body: RotationBody,
        now: u64,
    ) -> Result<Packet, NodeError> {
        let me = self.id();
        let Some(k) = self.vouch_open.get(&from).copied() else {
            return Ok(Packet::Refused);
        };
        let Some(cert) = self.contact_recovery_at(k, now) else {
            return Ok(Packet::Refused);
        };
        let Authority::Friends(ks) = &body.authority else {
            return Ok(Packet::Refused);
        };
        let friends = &cert.body.friends;
        let fine = body.version.check().is_ok()
            && body.old == k
            && body.new == from
            && ks.contains(&me)
            && ks.windows(2).all(|w| w[0] < w[1])
            && ks.iter().all(|f| friends.contains(f))
            && ks.len() >= recovery_friends_needed(friends.len())
            && body.created_at <= now.saturating_add(FUTURE_SLACK_SECS)
            && body.created_at.saturating_add(ASK_FRESH_SECS) >= now
            && !self.vouched_elsewhere(k, from, now);
        if !fine {
            return Ok(Packet::Refused);
        }
        let sig = self
            .identity
            .sign(&body.signing_bytes())
            .map_err(|_| NodeError::Recovery("the device key didn't sign"))?;
        self.amigos.signed.insert(k, (from, now));
        self.commit(Changes {
            amigos: true,
            ..Changes::default()
        })?;
        Ok(Packet::Vouch { body, sig })
    }

    /// The new phone sends the complete rotation this phone signed: kept,
    /// to leave in the directory.
    pub(crate) fn on_vouched(
        &mut self,
        from: PublicKey,
        rotation: KeyRotation,
        now: u64,
    ) -> Packet {
        let me = self.id();
        let b = &rotation.body;
        let mine = self
            .amigos
            .signed
            .get(&b.old)
            .is_some_and(|(n, _)| *n == from);
        let signed_by_me = matches!(&b.authority, Authority::Friends(ks) if ks.contains(&me));
        if !mine || !signed_by_me || b.new != from || rotation.verify().is_err() {
            return Packet::Refused;
        }
        self.vouch_open.remove(&from);
        self.amigos.cards.insert(b.old, (rotation, now));
        let _ = self.commit(Changes {
            amigos: true,
            ..Changes::default()
        });
        Packet::Ack
    }

    // ---------- the new phone ----------

    /// A friend gave this new phone the recovery cert of the key it lost.
    /// Taken only while the phone is new: no groups, no move, and it met
    /// only friends of that key.
    pub(crate) fn on_lost_cert(&mut self, from: PublicKey, cert: RecoveryCert) -> Packet {
        let me = self.id();
        let friends = &cert.body.friends;
        let fine = cert.verify().is_ok()
            && cert.body.key != me
            && friends.contains(&from)
            && self.contacts.keys().all(|c| friends.contains(c))
            && self.groups.is_empty()
            && self.my_moves.is_empty()
            && self.recovering_since.is_none();
        if !fine {
            return Packet::Refused;
        }
        match &mut self.amigos.vouching {
            Some(v) if v.cert.body.key != cert.body.key => return Packet::Refused,
            Some(v) => {
                if cert.body.created_at > v.cert.body.created_at {
                    v.cert = cert;
                    v.body = None;
                    v.sigs.clear();
                }
            }
            None => {
                self.amigos.vouching = Some(Vouching {
                    cert,
                    body: None,
                    sigs: BTreeMap::new(),
                })
            }
        }
        let _ = self.commit(Changes {
            amigos: true,
            ..Changes::default()
        });
        Packet::Ack
    }

    /// The recovery under way on this new phone, if a friend started one.
    pub fn lost_key(&self) -> Option<LostKey> {
        let v = self.amigos.vouching.as_ref()?;
        let friends = v.cert.body.friends.clone();
        let vouchers = match v.body.as_ref().map(|b| &b.authority) {
            Some(Authority::Friends(ks)) => ks.clone(),
            _ => Vec::new(),
        };
        Some(LostKey {
            key: v.cert.body.key,
            needed: recovery_friends_needed(friends.len()),
            friends,
            done: !vouchers.is_empty() && vouchers.iter().all(|k| v.sigs.contains_key(k)),
            signed: v.sigs.keys().copied().collect(),
            vouchers,
        })
    }

    /// Chooses which of the lost key's friends will vouch (a majority, at
    /// least 3): the rotation they'll sign. Choosing others again starts
    /// the signatures over.
    pub fn choose_vouchers(&mut self, vouchers: &[PublicKey], now: u64) -> Result<(), NodeError> {
        let me = self.id();
        let v = self
            .amigos
            .vouching
            .as_mut()
            .ok_or(NodeError::Recovery("meet one of their friends first"))?;
        let mut ks = vouchers.to_vec();
        ks.sort();
        ks.dedup();
        let friends = &v.cert.body.friends;
        if !ks.iter().all(|k| friends.contains(k)) {
            return Err(NodeError::Recovery("only their chosen friends can vouch"));
        }
        if ks.len() < recovery_friends_needed(friends.len()) {
            return Err(NodeError::Recovery("choose more of their friends"));
        }
        let same = v
            .body
            .as_ref()
            .is_some_and(|b| b.authority == Authority::Friends(ks.clone()));
        if !same {
            v.body = Some(RotationBody {
                version: ProtocolVersion::CURRENT,
                old: v.cert.body.key,
                new: me,
                created_at: now,
                authority: Authority::Friends(ks),
            });
            v.sigs.clear();
        }
        self.commit(Changes {
            amigos: true,
            ..Changes::default()
        })
    }

    /// The vouchers met but not signed yet, and what to ask them.
    pub fn vouches_to_ask(&self) -> Vec<(PublicKey, Packet)> {
        let Some(v) = &self.amigos.vouching else {
            return Vec::new();
        };
        let Some(body) = &v.body else {
            return Vec::new();
        };
        let Authority::Friends(ks) = &body.authority else {
            return Vec::new();
        };
        ks.iter()
            .filter(|k| self.contacts.contains_key(k) && !v.sigs.contains_key(k))
            .map(|k| (*k, Packet::VouchAsk(body.clone())))
            .collect()
    }

    /// A voucher's answer. With every signature, the rotation is put
    /// together and kept as this phone's move (it then answers contacts of
    /// the lost key, as after a recovery with words); returned, with the
    /// vouchers to send it to.
    pub fn on_vouch(
        &mut self,
        from: PublicKey,
        answer: Packet,
        now: u64,
    ) -> Result<Option<(KeyRotation, Vec<PublicKey>)>, NodeError> {
        let refused = Err(NodeError::Recovery("their signature doesn't check out"));
        let Packet::Vouch { body, sig } = answer else {
            return refused;
        };
        let Some(v) = self.amigos.vouching.as_mut() else {
            return refused;
        };
        let Some(mine) = v.body.clone() else {
            return refused;
        };
        let Authority::Friends(ks) = &mine.authority else {
            return refused;
        };
        if body != mine
            || !ks.contains(&from)
            || firl_crypto::verify(&from, &mine.signing_bytes(), &sig).is_err()
        {
            return refused;
        }
        v.sigs.insert(from, sig);
        if !ks.iter().all(|k| v.sigs.contains_key(k)) {
            self.commit(Changes {
                amigos: true,
                ..Changes::default()
            })?;
            return Ok(None);
        }
        let sigs = v.sigs.clone();
        let cert = v.cert.clone();
        let ks = ks.clone();
        let id = self.identity.clone();
        let me = self.id();
        let rotation = KeyRotation::sign(mine, |key, bytes| {
            if key == me {
                id.sign(bytes)
                    .map_err(|_| NodeError::Recovery("the device key didn't sign"))
            } else {
                sigs.get(&key)
                    .copied()
                    .ok_or(NodeError::Recovery("a signature is missing"))
            }
        })?;
        if rotation.verify().is_err() {
            return Err(NodeError::Recovery("the rotation doesn't check out"));
        }
        self.my_moves.push(CarriedMove {
            rotation: rotation.clone(),
            old_cert: Some(cert),
        });
        self.recovering_since = Some(now);
        self.commit(Changes {
            amigos: true,
            recovery: true,
            ..Changes::default()
        })?;
        Ok(Some((rotation, ks)))
    }

    // ---------- the directory ----------

    /// What to leave in the directory: as a friend, each rotation it
    /// signed (for 30 days); as a new phone, its rotation in the slot of
    /// each voucher, and its own card.
    pub fn vouched_cards(&self, now: u64) -> Vec<(Slot, Vec<u8>)> {
        let me = self.id();
        let mut out: Vec<_> = self
            .amigos
            .cards
            .values()
            .filter(|(_, since)| since.saturating_add(MOVED_CARD_SECS) >= now)
            .filter_map(|(r, _)| directory::seal_vouched(&me, r))
            .collect();
        // A words move (ADR 0069) goes to its own slot while it is fresh,
        // with this phone's card for the hand-over.
        for m in &self.my_moves {
            if let Authority::Words(_) = m.rotation.body.authority {
                if m.rotation
                    .body
                    .created_at
                    .saturating_add(directory::MOVED_CARD_SECS)
                    >= now
                {
                    out.extend(directory::seal_words_move(&m.rotation));
                    out.extend(self.own_card());
                }
            }
        }
        if self.recovering(now) {
            for m in &self.my_moves {
                if let Authority::Friends(ks) = &m.rotation.body.authority {
                    out.extend(
                        ks.iter()
                            .filter_map(|f| directory::seal_vouched(f, &m.rotation)),
                    );
                    out.extend(self.own_card());
                }
            }
        }
        out
    }

    /// A contact was heard from (any packet): it isn't silent.
    pub(crate) fn heard_from(&mut self, from: PublicKey, now: u64) {
        let stale = self
            .amigos
            .heard
            .get(&from)
            .is_none_or(|t| now >= t.saturating_add(HEARD_STEP_SECS));
        if stale && self.contacts.contains_key(&from) {
            self.amigos.heard.insert(from, now);
            let _ = self.commit(Changes {
                amigos: true,
                ..Changes::default()
            });
        }
    }

    /// When contact `k` is due a look in the directory (0: a contact hinted
    /// that it moved). `None` if its recovery cert isn't known.
    fn look_due_at(&self, k: PublicKey, now: u64) -> Option<u64> {
        let met_at = self.contacts.get(&k)?.cert.body.met_at;
        let cert = self.contact_recovery_at(k, now)?;
        if cert.body.friends.is_empty() && cert.body.recovery.is_none() {
            return None;
        }
        let a = &self.amigos;
        if a.hinted.contains(&k) {
            return Some(0);
        }
        let heard = a.heard.get(&k).copied().unwrap_or(met_at);
        let looked = a.looked.get(&k).copied().unwrap_or(0);
        Some(
            heard
                .saturating_add(SILENT_SECS)
                .max(looked.saturating_add(LOOKUP_EVERY_SECS)),
        )
    }

    /// When the next contact is due a look. `None` if there is nobody to
    /// look for. A query, for the debug log.
    pub fn next_look_at(&self, now: u64) -> Option<u64> {
        self.contacts
            .keys()
            .filter_map(|k| self.look_due_at(*k, now))
            .min()
    }

    /// Why no move of contact `k` in `found` counts at `now`, for the debug
    /// log: after [`Node::on_vouched_lookup`] gave none. A query.
    pub fn why_not_followed(
        &self,
        k: PublicKey,
        found: &[(Slot, Vec<Vec<u8>>)],
        now: u64,
    ) -> (LookStep, Option<u64>) {
        let Some(newest) = self
            .moves_in(k, found, now)
            .into_iter()
            .max_by_key(|r| r.body.created_at)
        else {
            let values = found.iter().map(|(_, v)| v.len() as u64).sum();
            return (LookStep::NoMove, Some(values));
        };
        let effective = self.words_effective_at(&newest);
        let words = self
            .contact_recovery_at(k, now)
            .and_then(|c| c.body.recovery);
        let cancelled = found.iter().any(|(slot, values)| {
            let mut cancels = directory::open_vouched_cancels(&k, slot, values);
            if let Some(r) = words {
                cancels.extend(directory::open_words_cancels(&k, &r, slot, values));
            }
            cancels
                .iter()
                .any(|c| c.cancels(k, newest.body.created_at, effective))
        });
        if cancelled {
            (LookStep::Cancelled, None)
        } else if now < effective && effective != u64::MAX {
            (LookStep::Waiting, Some(hours(effective - now)))
        } else {
            (LookStep::NotCounted, None)
        }
    }

    /// The moves of contact `k` in `found` that open and verify on their own.
    pub(crate) fn moves_in(
        &self,
        k: PublicKey,
        found: &[(Slot, Vec<Vec<u8>>)],
        now: u64,
    ) -> Vec<KeyRotation> {
        let words = self
            .contact_recovery_at(k, now)
            .and_then(|c| c.body.recovery);
        found
            .iter()
            .flat_map(|(slot, values)| {
                let mut moves = directory::open_vouched(&k, slot, values);
                if let Some(r) = words {
                    moves.extend(directory::open_words_moves(&k, &r, slot, values));
                }
                moves
            })
            .collect()
    }

    /// Contacts to look for this round, with their vouched slots: silent
    /// for [`SILENT_SECS`], with chosen friends, not looked up in the last
    /// day, at most [`LOOKUPS_PER_ROUND`] (those waiting longest first).
    /// Marked as looked up (saved).
    pub fn vouch_lookups(&mut self, now: u64) -> Vec<(PublicKey, Vec<Slot>)> {
        let a = &self.amigos;
        let mut due: Vec<(u64, PublicKey, Vec<Slot>)> = self
            .contacts
            .keys()
            .filter_map(|k| {
                let due = now >= self.look_due_at(*k, now)?;
                let cert = self.contact_recovery_at(*k, now)?;
                let friends = &cert.body.friends;
                let words = cert.body.recovery;
                let looked = a.looked.get(k).copied().unwrap_or(0);
                due.then(|| {
                    let mut slots: Vec<Slot> = friends
                        .iter()
                        .map(|f| directory::vouched_slot(k, f))
                        .collect();
                    slots.extend(words.map(|r| directory::words_move_slot(k, &r)));
                    (looked, *k, slots)
                })
            })
            .collect();
        due.sort_by_key(|(looked, k, _)| (*looked, *k));
        due.truncate(LOOKUPS_PER_ROUND);
        for (_, k, _) in &due {
            self.amigos.looked.insert(*k, now);
            self.amigos.hinted.remove(k);
        }
        if !due.is_empty() {
            let _ = self.commit(Changes {
                amigos: true,
                ..Changes::default()
            });
        }
        due.into_iter().map(|(_, k, s)| (k, s)).collect()
    }

    /// A contact says it has seen a words move from `old` (ADR 0069, item 4):
    /// look at `old`'s slots next round. Only a contact can hint, and the hint
    /// says nothing about anyone else.
    pub(crate) fn on_move_hint(&mut self, from: PublicKey, old: PublicKey) -> Packet {
        if !self.contacts.contains_key(&from) {
            return Packet::Refused;
        }
        if self.amigos.hinted.insert(old) {
            let _ = self.commit(Changes {
                amigos: true,
                ..Changes::default()
            });
        }
        Packet::Ack
    }

    /// Whether this lookup of contact `k`'s slots shows a words move from `k`
    /// for the first time (ADR 0069, item 4). Records it, as `on_vouched_lookup`
    /// does; only a fresh sight is hinted on.
    pub fn on_move_first_seen(
        &mut self,
        k: PublicKey,
        found: &[(Slot, Vec<Vec<u8>>)],
        now: u64,
    ) -> bool {
        let words = self
            .contact_recovery_at(k, now)
            .and_then(|c| c.body.recovery);
        let before = self.amigos.words_seen.len();
        self.note_words_seen(k, words, found, now);
        self.amigos.words_seen.len() > before
    }

    /// Whether a contact hinted this phone's own key (it is the lost one):
    /// clears the hint, and says so once. Saved.
    pub fn take_own_hint(&mut self) -> bool {
        let me = self.id();
        if self.amigos.hinted.remove(&me) {
            let _ = self.commit(Changes {
                amigos: true,
                ..Changes::default()
            });
            true
        } else {
            false
        }
    }

    /// Who to hint about a words move from `old` (ADR 0069, item 4): the
    /// contacts that share an active chat with `old`, and `old` itself if it
    /// is a contact. Nothing else leaves this phone.
    pub fn move_hint_targets(&self, old: PublicKey) -> Vec<PublicKey> {
        let me = self.id();
        let mut out = BTreeSet::new();
        for (_, g) in self.groups() {
            if !g.is_active(old) {
                continue;
            }
            for k in self.contacts.keys() {
                if *k != old && *k != me && g.is_active(*k) {
                    out.insert(*k);
                }
            }
        }
        if self.contacts.contains_key(&old) {
            out.insert(old);
        }
        out.into_iter().collect()
    }

    /// A contact's certified endpoint, if this phone knows it.
    pub fn contact_endpoint(&self, k: PublicKey) -> Option<EndpointCert> {
        self.contacts.get(&k).and_then(|c| c.endpoint.clone())
    }

    /// Does `rotation` move contact `k` by its friends, at `now`? It holds
    /// on its own; enough of the friends of the cert that counted when it
    /// was made signed; its 48 hours passed; it is no older than the
    /// meeting nor than 30 days, and not from the future.
    fn vouched_move_counts(&self, k: PublicKey, rotation: &KeyRotation, now: u64) -> bool {
        let b = &rotation.body;
        let Some(contact) = self.contacts.get(&k) else {
            return false;
        };
        let Some(cert) = self.contact_recovery_at(k, b.created_at) else {
            return false;
        };
        let common = rotation.verify().is_ok()
            && b.old == k
            && b.new != self.id()
            && b.created_at >= contact.cert.body.met_at
            && b.created_at <= now.saturating_add(FUTURE_SLACK_SECS)
            && b.created_at.saturating_add(MOVED_CARD_SECS) >= now
            && now >= self.words_effective_at(rotation);
        if !common {
            return false;
        }
        match &b.authority {
            Authority::Friends(ks) => {
                let friends = &cert.body.friends;
                ks.iter().all(|f| friends.contains(f))
                    && ks.len() >= recovery_friends_needed(friends.len())
            }
            // A words move counts when it is signed by the recovery key the
            // contact's cert names (ADR 0069).
            Authority::Words(r) => cert.body.recovery == Some(*r),
            _ => false,
        }
    }

    /// Records when each verified words move in `found` was first seen
    /// (ADR 0069). Only moves that open and verify are recorded.
    pub(crate) fn note_words_seen(
        &mut self,
        k: PublicKey,
        words: Option<PublicKey>,
        found: &[(Slot, Vec<Vec<u8>>)],
        now: u64,
    ) {
        let Some(r) = words else { return };
        let mut changed = false;
        for (slot, values) in found {
            for m in directory::open_words_moves(&k, &r, slot, values) {
                let key = (m.body.old, m.body.new);
                if let std::collections::btree_map::Entry::Vacant(e) =
                    self.amigos.words_seen.entry(key)
                {
                    e.insert(now);
                    changed = true;
                }
            }
        }
        if changed {
            let _ = self.commit(Changes {
                amigos: true,
                ..Changes::default()
            });
        }
    }

    /// When a rotation takes effect here. A words move's wait counts from
    /// the later of its own date and when this phone first saw it; an
    /// unseen words move never counts yet (ADR 0069).
    pub(crate) fn words_effective_at(&self, rotation: &KeyRotation) -> u64 {
        let b = &rotation.body;
        match b.authority {
            Authority::Words(_) => {
                let seen = self
                    .amigos
                    .words_seen
                    .get(&(b.old, b.new))
                    .copied()
                    .unwrap_or(u64::MAX);
                b.created_at
                    .max(seen)
                    .saturating_add(b.authority.delay_secs())
            }
            _ => rotation.effective_at(),
        }
    }

    /// What was found in contact `k`'s vouched slots: the new key of a
    /// move that counts ([`Node::vouched_move_counts`]), to look up its own
    /// card next. Nothing if none counts yet.
    pub fn on_vouched_lookup(
        &mut self,
        k: PublicKey,
        found: &[(Slot, Vec<Vec<u8>>)],
        now: u64,
    ) -> Option<PublicKey> {
        // K153: a cancel the old key posted during the wait stops the move.
        let words = self
            .contact_recovery_at(k, now)
            .and_then(|c| c.body.recovery);
        let mut cancels: Vec<_> = found
            .iter()
            .flat_map(|(slot, values)| directory::open_vouched_cancels(&k, slot, values))
            .collect();
        if let Some(r) = words {
            cancels.extend(
                found
                    .iter()
                    .flat_map(|(slot, values)| directory::open_words_cancels(&k, &r, slot, values)),
            );
        }
        self.note_words_seen(k, words, found, now);
        let best = found
            .iter()
            .flat_map(|(slot, values)| {
                let mut moves = directory::open_vouched(&k, slot, values);
                if let Some(r) = words {
                    moves.extend(directory::open_words_moves(&k, &r, slot, values));
                }
                moves
            })
            .filter(|r| self.vouched_move_counts(k, r, now))
            .filter(|r| {
                !cancels
                    .iter()
                    .any(|c| c.cancels(k, r.body.created_at, self.words_effective_at(r)))
            })
            .max_by_key(|r| r.body.created_at)?;
        let new = best.body.new;
        self.vouch_found.insert(k, best);
        Some(new)
    }

    /// The new phone's own card was found: its endpoint, and the hand-over
    /// of the old key to send there (as after a recovery with words).
    pub fn on_vouched_card(
        &mut self,
        k: PublicKey,
        values: &[Vec<u8>],
    ) -> Option<(EndpointCert, Packet)> {
        let new = self.vouch_found.get(&k)?.body.new;
        let card = directory::newest_own(directory::open(Kind::Own, &new, values), new)?;
        let contact = self.contacts.get(&k)?;
        let mut recovery: Vec<_> = self.contact_recovery.get(&k).cloned().into_iter().collect();
        recovery.extend(self.my_recovery.clone());
        let handover = Packet::Proofs(ProofSet {
            certs: vec![contact.cert.clone()],
            recovery,
            ..ProofSet::default()
        });
        let endpoint = card.endpoint.clone();
        self.found.insert(k, card);
        Some((endpoint, handover))
    }

    /// The new phone's answer to the hand-over: it took this phone in.
    /// Then the new key replaces `k` as a contact and in every shared
    /// group, and a session starts.
    pub fn on_vouched_answer(
        &mut self,
        k: PublicKey,
        answer: Packet,
        now: u64,
    ) -> Result<Outgoing, NodeError> {
        let refused = Err(NodeError::Recovery("their move doesn't check out"));
        let Some(rotation) = self.vouch_found.get(&k).cloned() else {
            return refused;
        };
        let Packet::Proofs(p) = answer else {
            return refused;
        };
        if !p.moves.iter().any(|m| m.rotation == rotation) {
            return refused;
        }
        if !self.vouched_move_counts(k, &rotation, now) {
            return refused;
        }
        let Some(card) = self.found.get(&k).cloned() else {
            return refused;
        };
        let old_cert = self.contact_recovery.get(&k).cloned();
        let carried = CarriedMove { rotation, old_cert };
        self.vouch_found.remove(&k);
        self.amigos.looked.remove(&k);
        self.amigos.heard.remove(&k);
        let out = self.take_move(k, card, carried, now)?;
        self.commit(Changes {
            amigos: true,
            ..Changes::default()
        })?;
        Ok(out)
    }
}
