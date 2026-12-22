//! Cancelling a move this phone didn't make (K153, ADR 0063 part 7).
//!
//! The old phone (`K`) still has its key, so it can notice when its
//! recovery friends have signed a move away from it. Each day it looks up
//! its own vouched slots (one per recovery friend, [`directory::vouched_slot`]).
//! A friends-signed move from `K` to a new key that is still waiting is
//! kept for the person to decide ([`Node::pending_move`]). If they didn't
//! want it, [`Node::cancel_move`] signs `KeyChangeCancel(K)` and posts it
//! into every group where `K` is active; the rules honour a cancel while
//! the move waits (`firl-rules`), so the move never takes effect there.
//!
//! The kept move and the cancel are saved (`own_move`, `own_cancel` in the
//! `me` table), so a restart still shows the move. The warning on screen is
//! the app's (K153).

use crate::directory::{self, FUTURE_SLACK_SECS};
use crate::node::{Node, NodeError, Outgoing};
use crate::persist::Changes;
use firl_ports::Slot;
use firl_protocol::records::{
    recovery_friends_needed, Authority, Body, GroupId, KeyChange, KeyChangeCancel, KeyRotation,
};
use firl_types::PublicKey;

/// A kept move, for the app ([`Node::pending_move_view`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoveView {
    /// The key the move takes this phone's key to.
    pub new: PublicKey,
    /// The friends who signed it.
    pub friends: Vec<PublicKey>,
    /// When it takes effect if nothing is cancelled (unix seconds).
    pub takes_effect_at: u64,
}

/// How often the old phone looks at its own vouched slots (K153): daily.
pub const OWN_MOVE_EVERY_SECS: u64 = 24 * 60 * 60;

impl Node {
    /// The vouched slots to look up for this phone's own key: one per
    /// recovery friend in its recovery cert (K153). Empty without one.
    pub fn own_move_slots(&self) -> Vec<Slot> {
        let Some(cert) = self.my_recovery.as_ref() else {
            return Vec::new();
        };
        let me = self.id();
        let mut slots: Vec<Slot> = cert
            .body
            .friends
            .iter()
            .map(|f| directory::vouched_slot(&me, f))
            .collect();
        // A words move from this key goes to its words-move slot (ADR 0069).
        if let Some(r) = cert.body.recovery {
            slots.push(directory::words_move_slot(&me, &r));
        }
        slots
    }

    /// What was found in this phone's own vouched slots. Keeps the newest
    /// friends-signed move from this key to another that is still waiting,
    /// and returns whether one is kept. Only moves the recovery friends
    /// really signed count: each signature is checked, and the signers must
    /// be friends of this phone's recovery cert, enough of them.
    pub fn on_own_move_found(
        &mut self,
        found: &[(Slot, Vec<Vec<u8>>)],
        now: u64,
    ) -> Result<bool, NodeError> {
        let me = self.id();
        let Some(cert) = self.my_recovery.as_ref() else {
            return Ok(false);
        };
        let friends = cert.body.friends.clone();
        let needed = recovery_friends_needed(friends.len());
        let words = cert.body.recovery;
        self.note_words_seen(me, words, found, now);
        let best = found
            .iter()
            .flat_map(|(slot, values)| {
                let mut moves = directory::open_vouched(&me, slot, values);
                if let Some(r) = words {
                    moves.extend(directory::open_words_moves(&me, &r, slot, values));
                }
                moves
            })
            .filter(|r| self.own_move_counts(&friends, needed, r, now))
            // The person kept this very move: it isn't asked about again.
            .filter(|r| self.own_move_kept.as_ref() != Some(r))
            .filter(|r| {
                // Already cancelled by this phone: nothing to ask about.
                !self
                    .own_cancel
                    .as_ref()
                    .is_some_and(|c| c.cancels(me, r.body.created_at, self.words_effective_at(r)))
            })
            .max_by_key(|r| r.body.created_at);
        if let Some(best) = best {
            // Kept across restarts: the person's decision is still open.
            self.own_move = Some(best);
            self.commit(Changes {
                own_move: true,
                ..Changes::default()
            })?;
        }
        Ok(self.own_move.is_some())
    }

    fn own_move_counts(
        &self,
        friends: &[firl_types::PublicKey],
        needed: usize,
        rotation: &KeyRotation,
        now: u64,
    ) -> bool {
        let b = &rotation.body;
        let common = rotation.verify().is_ok()
            && b.old == self.id()
            && b.new != self.id()
            && b.created_at <= now.saturating_add(FUTURE_SLACK_SECS)
            && now < self.words_effective_at(rotation);
        common
            && match &b.authority {
                Authority::Friends(ks) => {
                    ks.iter().all(|f| friends.contains(f)) && ks.len() >= needed
                }
                // A words move this phone's own cert names (ADR 0069).
                Authority::Words(r) => {
                    self.my_recovery.as_ref().and_then(|c| c.body.recovery) == Some(*r)
                }
                _ => false,
            }
    }

    /// The move this phone is asked about, if one is kept.
    pub fn pending_move(&self) -> Option<&KeyRotation> {
        self.own_move.as_ref()
    }

    /// The kept move as the app shows it: the new key, the friends who
    /// signed it, and when it takes effect if nothing is cancelled.
    pub fn pending_move_view(&self) -> Option<MoveView> {
        let m = self.own_move.as_ref()?;
        let friends = match &m.body.authority {
            Authority::Friends(ks) => ks.clone(),
            _ => Vec::new(),
        };
        Some(MoveView {
            new: m.body.new,
            friends,
            takes_effect_at: self.words_effective_at(m),
        })
    }

    /// The person says the move is theirs (or doesn't mind): nothing is
    /// cancelled, and the kept move is dropped.
    pub fn keep_move(&mut self) -> Result<(), NodeError> {
        self.own_move_kept = self.own_move.take();
        self.commit(Changes {
            own_move: true,
            ..Changes::default()
        })
    }

    /// Cancels the kept move: signs `KeyChangeCancel(K)` with this phone's
    /// own key and posts it into every group where `K` is active. Returns
    /// how many groups got it, and what to send about it.
    pub fn cancel_move(&mut self, now: u64) -> Result<(usize, Outgoing), NodeError> {
        let Some(rotation) = self.own_move.clone() else {
            return Err(NodeError::Recovery("no move to cancel"));
        };
        // A words move's wait counts from when this phone first saw it (ADR 0069).
        if now >= self.words_effective_at(&rotation) {
            return Err(NodeError::Recovery("the move already took effect"));
        }
        let me = self.id();
        let cancel = KeyChangeCancel::sign(me, now, |b| self.identity.sign(b))
            .map_err(|_| NodeError::Recovery("the key refused to sign"))?;
        let groups: Vec<GroupId> = self
            .groups()
            .filter(|(_, g)| g.is_active(me))
            .map(|(id, _)| *id)
            .collect();
        let mut out = Outgoing::default();
        let mut posted = 0;
        for group in groups {
            if self
                .post(
                    group,
                    Body::KeyChange(KeyChange::Cancel(cancel.clone())),
                    now,
                )
                .is_ok()
            {
                posted += 1;
                out.pokes.extend(self.poke_all(group).pokes);
            }
        }
        self.own_move = None;
        self.own_cancel = Some(cancel);
        self.commit(Changes {
            own_move: true,
            ..Changes::default()
        })?;
        Ok((posted, out))
    }

    /// The cancel of this phone's move, sealed for each of its vouched
    /// slots (one per recovery friend), to publish there: contacts that
    /// find it refuse the move (K153). Empty until [`Node::cancel_move`].
    pub fn own_cancel_values(&self) -> Vec<(Slot, Vec<u8>)> {
        let (Some(cancel), Some(cert)) = (self.own_cancel.as_ref(), self.my_recovery.as_ref())
        else {
            return Vec::new();
        };
        let me = self.id();
        let mut values: Vec<(Slot, Vec<u8>)> = cert
            .body
            .friends
            .iter()
            .filter_map(|f| directory::seal_vouched_cancel(f, &me, cancel))
            .collect();
        // The words move's slot too (ADR 0069): contacts look there as well.
        if let Some(r) = cert.body.recovery {
            values.extend(directory::seal_words_cancel(&me, &r, cancel));
        }
        values
    }
}
