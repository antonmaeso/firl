//! Recovery with the 24 words, and finding a recovered phone through the
//! public directory (roadmap 2.5, ADR 0023, ADR 0047).
//!
//! **The recovered phone** (`N`, new key) starts knowing nothing but its
//! recovery key `R`:
//! 1. [`Node::begin_recovery`]: checks the words, signs its own
//!    `RecoveryCert(N, R)`, keeps the secret **in memory only**, and from
//!    then on [`Node::moved_card`] is its card for `R`'s moved slot.
//! 2. A contact `C` of the old key `K` finds the card and hands over what
//!    proves it knew `K`: `Packet::Proofs` with `MetCert(K, C)` and
//!    `RecoveryCert(K, R)`. `N` signs `KeyRotation(K → N)` with `R` and `N`
//!    and answers with it ([`Node::handle`] → `on_handover`). `C` waits
//!    in [`Node::waiting`] until its own card is looked up.
//! 3. [`Node::on_card_lookup`]: `C`'s card gives its encryption keys and
//!    endpoint; `C` becomes a contact and the pairwise session starts.
//!
//! **A contact** (`C`):
//! 1. [`Node::moved_slots`]: where to look for each contact's move.
//! 2. [`Node::on_moved_lookup`]: a valid, newer card signed by the
//!    contact's registered recovery key: the hand-over to send to `N`.
//! 3. [`Node::on_handover_answer`]: checks the rotation (signed by that
//!    recovery key, `K → N`), replaces the contact, posts the rotation into
//!    every group where `K` is active, and starts a session with `N`.

use crate::directory::{self, Card, Kind};
use crate::identity::random_bytes;
use crate::names::first_name;
use crate::node::{Contact, Node, NodeError, Outgoing};
use crate::persist::Changes;
use firl_crypto::recovery::RecoverySecret;
use firl_ports::Slot;
use firl_protocol::records::{
    Authority, Body, CarriedMove, EndpointCert, KeyChange, KeyRotation, MetCert, Packet, ProofSet,
    RecoveryBody, RecoveryCert, RotationBody,
};
use firl_protocol::ProtocolVersion;
use firl_types::PublicKey;
use serde::{Deserialize, Serialize};
use std::ops::Deref;

/// Someone who handed this recovered phone its old key: they become a
/// contact once their card is found.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Waiting {
    /// The MetCert between them and the old key.
    pub cert: MetCert,
    /// Their recovery cert, if they sent it.
    pub recovery: Option<RecoveryCert>,
    /// The name chosen here for the old key, if any: it carries over.
    pub chosen: Option<String>,
}

/// How far typed recovery words are, for a screen to say so while they're
/// typed ([`check_recovery_words`]). Holds no word.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WordsCheck {
    /// How many words there are.
    pub count: usize,
    /// Which of them (from 1) aren't recovery words at all (a typo).
    pub unknown: Vec<usize>,
    /// Exactly 24 known words that add up (their checksum matches): words
    /// a recovery accepts.
    pub valid: bool,
}

/// Checks typed recovery words word by word: which aren't in the list, and
/// whether all 24 add up. Case and extra spaces are ignored. Keeps nothing.
pub fn check_recovery_words(words: &str) -> WordsCheck {
    let list: Vec<&str> = words.split_whitespace().collect();
    // A word is known if 24 of it fail only on the checksum (or pass):
    // `firl-crypto` keeps the list to itself.
    let known = |w: &str| {
        let same = vec![w; firl_crypto::recovery::WORD_COUNT].join(" ");
        !matches!(
            RecoverySecret::from_words(&same),
            Err(firl_crypto::recovery::RecoveryError::UnknownWord(_))
        )
    };
    let unknown: Vec<usize> = list
        .iter()
        .enumerate()
        .filter(|(_, w)| !known(w))
        .map(|(i, _)| i + 1)
        .collect();
    let valid = unknown.is_empty()
        && list.len() == firl_crypto::recovery::WORD_COUNT
        && RecoverySecret::from_words(words).is_ok();
    WordsCheck {
        count: list.len(),
        unknown,
        valid,
    }
}

fn signing_failed<E>(_: E) -> NodeError {
    NodeError::Compose(crate::replica::ComposeError::Signing)
}

impl Node {
    /// This phone's recovery cert, once set up (or made by a recovery).
    pub fn recovery_cert(&self) -> Option<&RecoveryCert> {
        self.my_recovery.as_ref()
    }

    /// Sets up recovery: a new recovery key, its cert (signed by the device
    /// key and the recovery key), and the 24 words to write down. The words
    /// are returned once and never kept; show them, then drop them.
    ///
    /// Refused once someone may have this phone's recovery cert (groups
    /// keep the first one): after meeting anyone, and on a phone that began
    /// a recovery (it keeps the old words). Until then new words replace
    /// the old ones, e.g. when the first ones weren't written down.
    pub fn set_up_recovery(&mut self, now: u64) -> Result<impl Deref<Target = String>, NodeError> {
        let replaceable = self.can_recover() && self.recovering_since.is_none();
        if self.my_recovery.is_some() && !replaceable {
            return Err(NodeError::Recovery("recovery is already set up"));
        }
        let secret = RecoverySecret::from_entropy(random_bytes());
        self.my_recovery = Some(self.sign_recovery_cert(&secret, now)?);
        self.commit(Changes {
            recovery: true,
            ..Changes::default()
        })?;
        Ok(secret.words())
    }

    fn sign_recovery_cert(
        &self,
        secret: &RecoverySecret,
        now: u64,
    ) -> Result<RecoveryCert, NodeError> {
        let body = RecoveryBody {
            version: ProtocolVersion::CURRENT,
            key: self.id(),
            recovery: Some(secret.public_key()),
            friends: Vec::new(),
            created_at: now,
        };
        let id = self.identity.clone();
        RecoveryCert::sign(
            body,
            |b| id.sign(b).map_err(signing_failed),
            |b| Ok(secret.sign(b).expect("infallible")),
        )
    }

    /// Can this phone still recover an old identity ([`Node::begin_recovery`])?
    /// Only while nobody knows it: no contacts (also removed ones), no
    /// groups, nobody handed it a key and it made no move. A recovery cert
    /// of its own (set up at the start) doesn't count: nobody has it yet.
    pub fn can_recover(&self) -> bool {
        self.contacts.is_empty()
            && self.removed.is_empty()
            && self.groups.is_empty()
            && self.waiting.is_empty()
            && self.my_moves.is_empty()
    }

    /// When the recovery with the words began on this phone, if one did
    /// (it stays open for [`directory::MOVED_CARD_SECS`], see
    /// [`Node::recovering`]).
    pub fn recovering_since(&self) -> Option<u64> {
        self.recovering_since
    }

    /// Does the open recovery need the words typed again? The secret is
    /// never saved, so after a restart it is gone; until a first contact
    /// has handed over the old key (the move is signed once, then kept),
    /// contacts who find this phone can't be answered without it.
    pub fn recovery_needs_words(&self, now: u64) -> bool {
        self.recovering(now) && self.recovery_secret.is_none() && self.my_moves.is_empty()
    }

    /// Starts recovering on this new, empty phone ([`Node::can_recover`])
    /// from the 24 words: signs this key's recovery cert with the recovery
    /// key and keeps the secret in memory (never saved) to sign the move
    /// once a contact names the old key. Publish [`Node::moved_card`] next.
    /// A recovery cert set up on this phone before is replaced (nobody has
    /// it yet); so is a recovery begun with other words that nobody has
    /// answered yet.
    ///
    /// On a phone already recovering with these words (the app restarted
    /// and forgot the secret), typing them again only takes the secret back.
    pub fn begin_recovery(&mut self, words: &str, now: u64) -> Result<(), NodeError> {
        let secret = RecoverySecret::from_words(words)
            .map_err(|_| NodeError::Recovery("those aren't valid recovery words"))?;
        let same = self
            .my_recovery
            .as_ref()
            .is_some_and(|c| c.body.recovery == Some(secret.public_key()));
        if same && self.recovering_since.is_some() {
            self.recovery_secret = Some(secret);
            return Ok(());
        }
        if !self.can_recover() {
            return Err(NodeError::Recovery("recover on a new, empty phone"));
        }
        self.my_recovery = Some(self.sign_recovery_cert(&secret, now)?);
        self.recovering_since = Some(now);
        self.recovery_secret = Some(secret);
        self.commit(Changes {
            recovery: true,
            ..Changes::default()
        })
    }

    /// Is a recovery still open (contacts may still be looking for this
    /// phone)? For [`directory::MOVED_CARD_SECS`] after it began.
    pub fn recovering(&self, now: u64) -> bool {
        self.recovering_since
            .is_some_and(|t| t.saturating_add(directory::MOVED_CARD_SECS) >= now)
    }

    /// Forgets the recovery secret now (it is never saved; a restart
    /// forgets it too). Contacts who find this phone later still get the
    /// moves already signed.
    pub fn forget_recovery_secret(&mut self) {
        self.recovery_secret = None;
    }

    /// While recovering: this phone's card for its recovery key's moved
    /// slot, sealed (ADR 0047). `None` otherwise.
    pub fn moved_card(&self, now: u64) -> Option<(Slot, Vec<u8>)> {
        if !self.recovering(now) {
            return None;
        }
        let cert = self.my_recovery.clone()?;
        let r = cert.body.recovery?;
        directory::seal(Kind::Moved, &r, &self.directory_card(Some(cert))?)
    }

    /// This phone's own card, sealed for its identity key's slot: left for a
    /// recovered contact, so it can find this phone's keys and endpoint.
    pub fn own_card(&self) -> Option<(Slot, Vec<u8>)> {
        let card = self.directory_card(self.my_recovery.clone())?;
        directory::seal(Kind::Own, &self.id(), &card)
    }

    fn directory_card(&self, recovery: Option<RecoveryCert>) -> Option<Card> {
        Some(Card {
            version: ProtocolVersion::CURRENT,
            endpoint: self.endpoint.clone()?,
            keys: self.device_keys.clone(),
            recovery,
        })
    }

    /// The moves this phone made (to carry into new groups).
    pub fn moves(&self) -> &[CarriedMove] {
        &self.my_moves
    }

    /// May someone who isn't a contact call (to hand over an old key)?
    /// [`Node::handle`] also checks the recovery is still open.
    pub(crate) fn welcomes_handovers(&self) -> bool {
        self.words_rt.recover.is_some()
            || self.words.pending_move.is_some()
            || (self.recovering_since.is_some()
                && (self.recovery_secret.is_some() || !self.my_moves.is_empty()))
    }

    /// Whether a hand-over of the old key is answered now: while recovering,
    /// or for a words move still in its window (ADR 0069).
    fn welcomes_handovers_at(&self, now: u64) -> bool {
        self.recovering(now)
            || self
                .words
                .pending_move
                .as_ref()
                .is_some_and(|p| p.created_at.saturating_add(directory::MOVED_CARD_SECS) >= now)
    }

    /// A contact (or would-be contact) hands this recovered phone its old
    /// key. Answers with the signed move, or `Refused`.
    pub(crate) fn on_handover(
        &mut self,
        from: PublicKey,
        p: &ProofSet,
        now: u64,
    ) -> Result<Packet, NodeError> {
        let me = self.id();
        if !self.welcomes_handovers_at(now) {
            return Ok(Packet::Refused);
        }
        // A move the friends vouched for (ADR 0063): to anyone who proves
        // they met the old key.
        let vouched = self.my_moves.iter().find_map(|m| {
            let old = m.rotation.body.old;
            let friends = matches!(m.rotation.body.authority, Authority::Friends(_));
            let met = p.certs.iter().find(|x| {
                let pair = (x.body.a, x.body.b);
                (pair == (old, from) || pair == (from, old)) && x.verify()
            });
            friends.then_some(())?;
            Some((m.clone(), met?.clone()))
        });
        if let Some((carried, met)) = vouched {
            let mut c = Changes::default();
            self.wait_for_card(from, met, p, &mut c);
            self.commit(c)?;
            return Ok(Packet::Proofs(ProofSet {
                recovery: self.my_recovery.iter().cloned().collect(),
                moves: vec![carried],
                ..ProofSet::default()
            }));
        }
        // The recovery key: this phone's own cert's, or the one a words move
        // was signed with (ADR 0069).
        let Some(r) = self
            .my_recovery
            .as_ref()
            .and_then(|c| c.body.recovery)
            .or_else(|| {
                self.my_moves
                    .iter()
                    .find_map(|m| match m.rotation.body.authority {
                        Authority::Words(r) => Some(r),
                        _ => None,
                    })
            })
        else {
            return Ok(Packet::Refused);
        };
        // The old key's cert, signed by this phone's recovery key.
        let Some(old_cert) = p
            .recovery
            .iter()
            .find(|c| c.body.recovery == Some(r) && c.body.key != me && c.verify().is_ok())
        else {
            return Ok(Packet::Refused);
        };
        let old = old_cert.body.key;
        // Proof that the caller met the old key.
        let Some(met) = p.certs.iter().find(|m| {
            let pair = (m.body.a, m.body.b);
            (pair == (old, from) || pair == (from, old)) && m.verify()
        }) else {
            return Ok(Packet::Refused);
        };
        let mut c = Changes::default();
        let carried = match self.my_moves.iter().find(|m| m.rotation.body.old == old) {
            Some(m) => m.clone(),
            None => {
                // The 24-word path ended in version 3 (ADR 0069, part 7): this
                // phone writes no new move of that kind.
                if ProtocolVersion::CURRENT > ProtocolVersion(2) {
                    return Ok(Packet::Refused);
                }
                let Some(secret) = self.recovery_secret.as_ref() else {
                    return Ok(Packet::Refused);
                };
                let body = RotationBody {
                    version: ProtocolVersion::CURRENT,
                    old,
                    new: me,
                    created_at: now,
                    authority: Authority::RecoveryKey(r),
                };
                let id = self.identity.clone();
                let rotation = KeyRotation::sign(body, |key, bytes| {
                    if key == r {
                        Ok(secret.sign(bytes).expect("infallible"))
                    } else {
                        id.sign(bytes).map_err(signing_failed)
                    }
                })?;
                let m = CarriedMove {
                    rotation,
                    old_cert: Some(old_cert.clone()),
                };
                self.my_moves.push(m.clone());
                c.recovery = true;
                m
            }
        };
        self.wait_for_card(from, met.clone(), p, &mut c);
        self.commit(c)?;
        Ok(Packet::Proofs(ProofSet {
            recovery: self.my_recovery.iter().cloned().collect(),
            moves: vec![carried],
            ..ProofSet::default()
        }))
    }

    /// `from` handed over the old key: unless already a contact, it waits
    /// until its own card is found.
    fn wait_for_card(&mut self, from: PublicKey, met: MetCert, p: &ProofSet, c: &mut Changes) {
        if self.contacts.contains_key(&from) {
            return;
        }
        let theirs = p
            .recovery
            .iter()
            .find(|x| x.body.key == from && x.verify().is_ok())
            .cloned();
        // The old key's contact is the one this MetCert was made with.
        let chosen = self
            .contacts
            .iter()
            .find(|(_, c)| c.cert.body.signing_bytes() == met.body.signing_bytes())
            .filter(|(k, c)| c.name != first_name(k))
            .map(|(_, c)| c.name.clone());
        self.waiting.insert(
            from,
            Waiting {
                cert: met,
                recovery: theirs,
                chosen,
            },
        );
        c.waiting.insert(from);
    }

    /// People who handed over an old key, and the slot of their card.
    pub fn waiting(&self) -> Vec<(PublicKey, Slot)> {
        self.waiting
            .keys()
            .map(|k| (*k, directory::slot(Kind::Own, k)))
            .collect()
    }

    /// What was found in `who`'s card slot (they're [`Node::waiting`]):
    /// with a valid card of theirs, they become a contact and the pairwise
    /// session starts.
    pub fn on_card_lookup(
        &mut self,
        who: PublicKey,
        values: &[Vec<u8>],
    ) -> Result<Outgoing, NodeError> {
        let mut out = Outgoing::default();
        let Some(w) = self.waiting.get(&who).cloned() else {
            return Ok(out);
        };
        let Some(card) = directory::newest_own(directory::open(Kind::Own, &who, values), who)
        else {
            return Ok(out);
        };
        if self.crypto.add_peer(card.keys.clone()).is_err() {
            return Ok(out);
        }
        let recovery = card.recovery.clone().or(w.recovery);
        let contact = Contact {
            name: self
                .name_of(who)
                .map(str::to_string)
                .or(w.chosen.clone())
                .unwrap_or_else(|| first_name(&who)),
            cert: w.cert,
            keys: card.keys,
            endpoint: Some(card.endpoint),
        };
        self.contacts.insert(who, contact);
        if let Some(r) = recovery {
            self.contact_recovery.insert(who, r);
        }
        self.waiting.remove(&who);
        let mut c = Changes::default();
        c.contacts.insert(who);
        c.contact_recovery.insert(who);
        c.waiting.insert(who);
        c.sessions = true;
        self.pair(who, &mut c, &mut out);
        self.commit(c)?;
        Ok(out)
    }

    /// Contacts with a recovery key, and the moved slot to look them up in.
    pub fn moved_slots(&self) -> Vec<(PublicKey, Slot)> {
        self.contact_recovery
            .iter()
            .filter(|(k, _)| self.contacts.contains_key(k))
            .filter_map(|(k, c)| Some((*k, directory::slot(Kind::Moved, &c.body.recovery?))))
            .collect()
    }

    /// What was found in contact `old`'s moved slot. A valid card that
    /// shows they moved (ADR 0047: newer, fresh, signed by their registered
    /// recovery key): their new endpoint and the hand-over to send there.
    pub fn on_moved_lookup(
        &mut self,
        old: PublicKey,
        values: &[Vec<u8>],
        now: u64,
    ) -> Option<(EndpointCert, Packet)> {
        let old_cert = self.contact_recovery.get(&old)?.clone();
        let r = old_cert.body.recovery?;
        let contact = self.contacts.get(&old)?;
        let cards = directory::open(Kind::Moved, &r, values);
        let card = directory::newest_move(cards, &old_cert, now)?;
        if self.knows(card.id()) {
            return None;
        }
        let mut recovery = vec![old_cert];
        recovery.extend(self.my_recovery.clone());
        let handover = Packet::Proofs(ProofSet {
            certs: vec![contact.cert.clone()],
            recovery,
            ..ProofSet::default()
        });
        let endpoint = card.endpoint.clone();
        self.found.insert(old, card);
        Some((endpoint, handover))
    }

    /// The recovered phone's answer to the hand-over about contact `old`:
    /// a rotation `old → new`, signed by `old`'s registered recovery key,
    /// to the key of the card found. Then `new` replaces `old` as a
    /// contact, the rotation is posted into every group where `old` is
    /// active, and a pairwise session with `new` starts.
    pub fn on_handover_answer(
        &mut self,
        old: PublicKey,
        answer: Packet,
        now: u64,
    ) -> Result<Outgoing, NodeError> {
        let refused = Err(NodeError::Recovery("their move doesn't check out"));
        let Some(card) = self.found.get(&old).cloned() else {
            return refused;
        };
        let Packet::Proofs(p) = answer else {
            return refused;
        };
        let Some(old_cert) = self.contact_recovery.get(&old).cloned() else {
            return refused;
        };
        let new = card.id();
        let Some(r) = old_cert.body.recovery else {
            return refused;
        };
        let Some(m) = p.moves.into_iter().find(|m| {
            let b = &m.rotation.body;
            b.old == old
                && b.new == new
                && b.authority == Authority::RecoveryKey(r)
                && m.rotation.verify().is_ok()
        }) else {
            return refused;
        };
        if card.recovery.is_none() {
            return refused;
        }
        let carried = CarriedMove {
            rotation: m.rotation,
            old_cert: Some(old_cert),
        };
        self.take_move(old, card, carried, now)
    }

    /// Contact `old` moved to the key of `card` (their move checked):
    /// `card`'s key replaces `old` as a contact, the move is posted into
    /// every group where `old` is active, and a pairwise session starts.
    pub(crate) fn take_move(
        &mut self,
        old: PublicKey,
        card: Card,
        carried: CarriedMove,
        now: u64,
    ) -> Result<Outgoing, NodeError> {
        let mut out = Outgoing::default();
        let new = card.id();
        let new_cert = card.recovery.clone();
        if self.crypto.add_peer(card.keys.clone()).is_err() {
            return Err(NodeError::Recovery("their move doesn't check out"));
        }
        // The contact, under the new key; the MetCert with the old key
        // counts for it wherever the move is known.
        let mut contact = self.contacts.remove(&old).ok_or(NodeError::NotAContact)?;
        // Met in person already (a friend who vouched, ADR 0063): that
        // meeting stays.
        match self.contacts.entry(new) {
            std::collections::btree_map::Entry::Vacant(e) => {
                contact.keys = card.keys.clone();
                contact.endpoint = Some(card.endpoint.clone());
                // Not a name anyone chose: the next meeting may replace it.
                if contact.name == first_name(&old) {
                    contact.name = first_name(&new);
                }
                e.insert(contact);
            }
            std::collections::btree_map::Entry::Occupied(mut e) => {
                // The new key is already known here under its default name:
                // a name the person chose for the old key carries over (ADR
                // 0065), so the profile they send can't replace it.
                if e.get().name == first_name(&new) && contact.name != first_name(&old) {
                    e.get_mut().name = contact.name.clone();
                }
            }
        }
        self.contact_recovery.remove(&old);
        self.contact_recovery_next.remove(&old);
        if let Some(c) = &new_cert {
            self.contact_recovery.insert(new, c.clone());
        }
        let mut moves = self.contact_moves.remove(&old).unwrap_or_default();
        moves.push(carried.clone());
        self.contact_moves.insert(new, moves);
        self.found.remove(&old);
        if let Some(photo) = self.photos.remove(&old) {
            self.photos.insert(new, photo);
        }
        let mut c = Changes::default();
        for k in [old, new] {
            c.contacts.insert(k);
            c.contact_recovery.insert(k);
            c.contact_recovery_next.insert(k);
            c.photos.insert(k);
        }
        // What waited for the old phone can't reach it any more.
        for n in self.outbox.remove(&old).unwrap_or_default().into_keys() {
            c.outbox_delete.push((old, n));
        }
        c.sessions = true;
        // Mail held under the old key can't be picked up any more, and the
        // new phone has to be asked again.
        self.forget_mail_of(old, &mut c, &mut out);
        self.pair(new, &mut c, &mut out);
        self.commit(c)?;
        // Into every group where the old key is still active.
        let me = self.id();
        let groups: Vec<_> = self
            .groups
            .iter()
            .filter(|(_, g)| g.is_active(me) && g.is_active(old))
            .map(|(id, _)| *id)
            .collect();
        for group in groups {
            let change = KeyChange::Rotation {
                rotation: carried.rotation.clone(),
                recovery: new_cert.clone(),
            };
            if self.post(group, Body::KeyChange(change), now).is_ok() {
                out.pokes.extend(self.poke_all(group).pokes);
            }
        }
        Ok(out)
    }

    /// The recovery cert of a contact, if known.
    pub fn contact_recovery(&self, id: PublicKey) -> Option<&RecoveryCert> {
        self.contact_recovery.get(&id)
    }
}
