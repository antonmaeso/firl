//! What happens to friends' mail on this phone, for the mailbox monitor of
//! dev builds (ADR 0043 §8).
//!
//! The node says each step with [`Node::trace`]. Only a build with the `dev`
//! feature keeps them, in memory, the last [`KEPT`]; without it `trace` does
//! nothing and nothing can be asked, since a stock app keeps no log of the
//! mail it holds. Never any text, key or sealed bytes: people, sizes, times.

use crate::node::Node;
pub use firl_mailbox::Refusal;
use firl_types::PublicKey;

/// One step, as this phone saw it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Holder: kept `bytes` for `owner`, handed over by `from`.
    Kept {
        /// Whose mail it is.
        owner: PublicKey,
        /// Who handed it over: the sender or a go-between.
        from: PublicKey,
        /// Its size, sealed.
        bytes: usize,
    },
    /// Holder: refused mail for `owner`, as it doesn't fit.
    NoRoom {
        /// Whose mail it is.
        owner: PublicKey,
        /// Who handed it over.
        from: PublicKey,
        /// Which limit.
        why: Refusal,
    },
    /// Holder: refused mail for someone it didn't agree to hold mail for.
    NotAgreed {
        /// Who handed it over.
        from: PublicKey,
    },
    /// Holder: refused a deposit it couldn't open or save.
    Unusable {
        /// Who handed it over.
        from: PublicKey,
    },
    /// Holder: `owner` picked up this many and they are deleted.
    PickedUp {
        /// Whose mail it was.
        owner: PublicKey,
        /// How many.
        letters: usize,
    },
    /// Holder: deleted this many nobody picked up in 14 days.
    Expired {
        /// How many.
        letters: usize,
    },
    /// Go-between: took something of `from`'s to pass on to `holder`.
    TookToPass {
        /// Whose it is.
        from: PublicKey,
        /// Where it goes.
        holder: PublicKey,
    },
    /// Go-between: wouldn't pass on something of `from`'s.
    WouldNotPass {
        /// Whose it is.
        from: PublicKey,
        /// Where it was to go.
        holder: PublicKey,
    },
    /// Go-between: passed it on, or `holder` didn't take it.
    Passed {
        /// Whose it is.
        from: PublicKey,
        /// Where it went.
        holder: PublicKey,
        /// Did the holder keep it?
        kept: bool,
    },
    /// Sender: sealed this many letters for `to`, who can't be reached.
    Sealed {
        /// The contact who is away.
        to: PublicKey,
        /// How many.
        letters: usize,
    },
    /// Sender: `via` is passing a letter on to `holder`.
    WithGoBetween {
        /// Who passes it on.
        via: PublicKey,
        /// Where it goes.
        holder: PublicKey,
    },
    /// Sender: `holder` keeps a letter for `to` (its receipt is right).
    Left {
        /// The contact who is away.
        to: PublicKey,
        /// Who keeps it.
        holder: PublicKey,
    },
    /// Sender: `holder` didn't take a letter for `to`.
    NotTaken {
        /// The contact who is away.
        to: PublicKey,
        /// Who refused or didn't answer.
        holder: PublicKey,
    },
    /// Sender: `to` has what was in this many letters, or left the chat.
    Done {
        /// The contact.
        to: PublicKey,
        /// How many.
        letters: usize,
    },
    /// Receiver: took this many letters `holder` kept for this phone.
    Collected {
        /// Who kept them.
        holder: PublicKey,
        /// How many.
        letters: usize,
    },
}

#[cfg(not(feature = "dev"))]
impl Node {
    /// Nothing: only dev builds keep steps.
    #[inline(always)]
    pub(crate) fn trace(&mut self, _now: u64, _step: Step) {}
}

#[cfg(feature = "dev")]
pub use monitor::*;

#[cfg(feature = "dev")]
mod monitor {
    use super::{Node, PublicKey, Step};
    use std::collections::{BTreeMap, VecDeque};

    /// How many steps are kept.
    pub const KEPT: usize = 200;

    /// The last steps, oldest first, each with its time.
    #[derive(Default)]
    pub(crate) struct MailLog(VecDeque<(u64, Step)>);

    /// Mail this phone holds for one friend.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct HeldFor {
        /// How many letters.
        pub letters: usize,
        /// Their size together.
        pub bytes: u64,
        /// When the oldest came.
        pub oldest: u64,
    }

    /// This phone's letters for one contact who is away.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct LeftFor {
        /// How many letters.
        pub letters: usize,
        /// How many of them a friend keeps now.
        pub with_friends: usize,
        /// How many nobody picked up in 14 days.
        pub expired: usize,
    }

    /// Dev builds only: how mailboxes are used on this phone.
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct MailMonitor {
        /// Mail held for friends.
        pub held: BTreeMap<PublicKey, HeldFor>,
        /// This phone's letters, by who they are for.
        pub left: BTreeMap<PublicKey, LeftFor>,
        /// Friends' deposits waiting here to be passed on.
        pub to_pass: usize,
        /// The last [`KEPT`] steps since the app started, oldest first.
        pub steps: Vec<(u64, Step)>,
    }

    impl Node {
        /// Keeps `step` for the monitor.
        pub(crate) fn trace(&mut self, now: u64, step: Step) {
            let log = &mut self.mail_log.0;
            if log.len() == KEPT {
                log.pop_front();
            }
            log.push_back((now, step));
        }

        /// **Dev builds only**: how mailboxes are used on this phone.
        pub fn mail_monitor(&self, now: u64) -> MailMonitor {
            let mut held = BTreeMap::<_, HeldFor>::new();
            for s in self.mail.stored() {
                let h = held.entry(s.slot).or_default();
                h.oldest = match h.letters {
                    0 => s.deposited_at,
                    _ => h.oldest.min(s.deposited_at),
                };
                h.letters += 1;
                h.bytes += s.sealed.len() as u64;
            }
            let mut left = BTreeMap::<_, LeftFor>::new();
            for l in self.letters.values() {
                let w = left.entry(l.to).or_default();
                w.letters += 1;
                w.expired += usize::from(l.sealed.is_empty());
                w.with_friends += usize::from(l.held.values().any(|until| now < *until));
            }
            MailMonitor {
                held,
                left,
                to_pass: self.passes.len(),
                steps: self.mail_log.0.iter().copied().collect(),
            }
        }
    }
}
