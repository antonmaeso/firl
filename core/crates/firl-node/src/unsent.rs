//! Chat messages written but not sent yet. Writing one only saves it here;
//! the driver sends them in order once it has caught up with the group
//! (ADR 0028), so the owner never waits for someone who is away, and a
//! message written just before the app is closed isn't lost.
//!
//! Each one leaves this table in the same batch that saves it as a message,
//! so it is sent once, never twice and never not at all.

use crate::node::{Node, NodeError, Outgoing};
use crate::persist::Changes;
use crate::replica::ComposeError;
use firl_protocol::records::GroupId;
use serde::{Deserialize, Serialize};

/// A chat message this phone hasn't sent yet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unsent {
    /// Its place in the queue, this phone only.
    pub n: u64,
    /// What the owner wrote.
    pub text: String,
    /// When they wrote it (this phone's clock).
    pub at: u64,
    /// The rules refused it (e.g. the owner was removed meanwhile): it
    /// stays, unsent, until the owner removes it.
    pub refused: bool,
}

impl Node {
    /// Keeps `text` to send to `group`. Refused at once if this phone isn't
    /// an active member of it. Returns its number.
    pub fn queue_send(&mut self, group: GroupId, text: &str, now: u64) -> Result<u64, NodeError> {
        crate::node::check_length(text)?;
        let g = self.groups.get(&group).ok_or(NodeError::UnknownGroup)?;
        if !g.is_active(self.id()) {
            return Err(NodeError::Compose(ComposeError::Rules(
                firl_rules::Reject::NotMember(self.id()),
            )));
        }
        let n = self.next_unsent + 1;
        let u = Unsent {
            n,
            text: text.to_owned(),
            at: now,
            refused: false,
        };
        self.unsent.entry(group).or_default().insert(n, u);
        self.next_unsent = n;
        let c = Changes {
            unsent: [(group, n)].into(),
            next_unsent: true,
            ..Changes::default()
        };
        if let Err(e) = self.commit(c) {
            self.unsent.get_mut(&group).map(|m| m.remove(&n));
            return Err(e);
        }
        Ok(n)
    }

    /// `group`'s unsent messages, oldest first.
    pub fn unsent(&self, group: GroupId) -> Vec<Unsent> {
        let all = self.unsent.get(&group);
        all.map(|m| m.values().cloned().collect())
            .unwrap_or_default()
    }

    /// Groups with a message waiting to be sent (not refused ones).
    pub fn groups_to_send(&self) -> Vec<GroupId> {
        let waiting = |(g, m): (&GroupId, &std::collections::BTreeMap<u64, Unsent>)| {
            m.values().any(|u| !u.refused).then_some(*g)
        };
        self.unsent.iter().filter_map(waiting).collect()
    }

    /// Sends `group`'s oldest waiting message. `None` if there is none.
    /// If the rules refuse it, it is marked refused and the error returned;
    /// on any other error it stays, to be tried again.
    pub fn send_next(&mut self, group: GroupId, now: u64) -> Option<Result<Outgoing, NodeError>> {
        let next = self.unsent.get(&group)?.values().find(|u| !u.refused)?;
        let (n, text) = (next.n, next.text.clone());
        let gone = Changes {
            unsent: [(group, n)].into(),
            ..Changes::default()
        };
        // Removed from memory first, so the batch deletes it.
        let kept = self.unsent.get_mut(&group).and_then(|m| m.remove(&n))?;
        let result = self.send_with(group, &text, now, gone);
        match &result {
            Ok(_) => {}
            Err(NodeError::Compose(ComposeError::Rules(_)) | NodeError::UnknownGroup) => {
                let refused = Unsent {
                    refused: true,
                    ..kept
                };
                self.unsent.entry(group).or_default().insert(n, refused);
                let c = Changes {
                    unsent: [(group, n)].into(),
                    ..Changes::default()
                };
                let _ = self.commit(c);
            }
            Err(_) => {
                self.unsent.entry(group).or_default().insert(n, kept);
            }
        }
        if self.unsent.get(&group).is_some_and(|m| m.is_empty()) {
            self.unsent.remove(&group);
        }
        Some(result)
    }

    /// Forgets unsent message `n` of `group`, refused or not. True if it
    /// was there.
    pub fn discard_unsent(&mut self, group: GroupId, n: u64) -> Result<bool, NodeError> {
        let Some(kept) = self.unsent.get_mut(&group).and_then(|m| m.remove(&n)) else {
            return Ok(false);
        };
        let c = Changes {
            unsent: [(group, n)].into(),
            ..Changes::default()
        };
        if let Err(e) = self.commit(c) {
            self.unsent.entry(group).or_default().insert(n, kept);
            return Err(e);
        }
        if self.unsent.get(&group).is_some_and(|m| m.is_empty()) {
            self.unsent.remove(&group);
        }
        Ok(true)
    }
}

#[cfg(all(test, feature = "dev"))]
mod tests {
    use crate::node::tests::node_in_a_group;
    use firl_ports::{Batch, MemoryStore, Op, Store, StoreError};
    use firl_protocol::records::Body;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    const NOW: u64 = 1_800_000_100;

    #[test]
    fn queued_messages_are_sent_in_order_and_once() {
        let (mut a, g, _) = node_in_a_group();
        let first = a.queue_send(g, "one", NOW).unwrap();
        a.queue_send(g, "two", NOW).unwrap();
        assert_eq!(a.groups_to_send(), vec![g]);
        assert_eq!(a.unsent(g)[0].n, first);
        a.send_next(g, NOW).unwrap().unwrap();
        a.send_next(g, NOW).unwrap().unwrap();
        assert!(a.send_next(g, NOW).is_none());
        assert!(a.unsent(g).is_empty() && a.groups_to_send().is_empty());
        let texts: Vec<_> = a.messages(g).unwrap().into_iter().map(|l| l.text).collect();
        assert_eq!(texts, vec![Some("one".into()), Some("two".into())]);
    }

    /// A message queued before the limit got shorter (an app update) still
    /// goes out: it mustn't hold up the messages queued after it.
    #[test]
    fn a_queued_message_over_a_newer_limit_still_goes_out() {
        let (mut a, g, _) = node_in_a_group();
        let n = a.queue_send(g, "old", NOW).unwrap();
        a.queue_send(g, "new", NOW).unwrap();
        let long = "a".repeat(crate::MAX_MESSAGE_CHARS + 1);
        a.unsent.get_mut(&g).unwrap().get_mut(&n).unwrap().text = long.clone();
        a.send_next(g, NOW).unwrap().unwrap();
        a.send_next(g, NOW).unwrap().unwrap();
        let texts: Vec<_> = a.messages(g).unwrap().into_iter().map(|l| l.text).collect();
        assert_eq!(texts, vec![Some(long), Some("new".into())]);
    }

    #[test]
    fn a_chat_this_phone_left_refuses_at_once() {
        let (mut a, g, _) = node_in_a_group();
        a.post(g, Body::Leave, NOW).unwrap();
        assert!(a.queue_send(g, "hi", NOW).is_err());
        assert!(a.unsent(g).is_empty());
    }

    #[test]
    fn one_the_rules_refuse_later_stays_marked_until_discarded() {
        let (mut a, g, _) = node_in_a_group();
        let n = a.queue_send(g, "hi", NOW).unwrap();
        a.post(g, Body::Leave, NOW).unwrap();
        assert!(a.send_next(g, NOW).unwrap().is_err());
        assert!(a.unsent(g)[0].refused);
        assert!(a.groups_to_send().is_empty(), "not tried again");
        assert!(a.discard_unsent(g, n).unwrap());
        assert!(a.unsent(g).is_empty());
        assert!(!a.discard_unsent(g, n).unwrap());
    }

    /// A store that fails to save a posted message while `full`.
    struct Full(Box<dyn Store>, Arc<AtomicBool>);

    impl Store for Full {
        fn get(&self, table: &str, key: &[u8]) -> Result<Option<Vec<u8>>, StoreError> {
            self.0.get(table, key)
        }
        fn scan(&self, table: &str, prefix: &[u8]) -> Result<firl_ports::Entries, StoreError> {
            self.0.scan(table, prefix)
        }
        fn write(&mut self, batch: Batch) -> Result<(), StoreError> {
            let posts = |op: &Op| matches!(op, Op::Put { table, .. } if table == "messages");
            if batch.ops.iter().any(posts) && self.1.load(Ordering::SeqCst) {
                return Err(StoreError::Backend("disk full".into()));
            }
            self.0.write(batch)
        }
    }

    /// The disk is full just as a message is sent: it stays unsent, the chat
    /// doesn't show it as sent, and it goes once there is room. Once.
    #[test]
    fn a_full_disk_doesnt_send_it_twice() {
        let (mut a, g, _) = node_in_a_group();
        let full = Arc::new(AtomicBool::new(true));
        let real = std::mem::replace(&mut a.store, Box::new(MemoryStore::new()));
        a.store = Box::new(Full(real, full.clone()));
        a.queue_send(g, "once", NOW).unwrap();
        let seq = a.group(g).unwrap().last_seq(a.id());
        assert!(a.send_next(g, NOW).unwrap().is_err());
        assert_eq!(a.group(g).unwrap().last_seq(a.id()), seq);
        assert!(a.messages(g).unwrap().is_empty());
        assert!(!a.unsent(g)[0].refused);
        full.store(false, Ordering::SeqCst);
        a.send_next(g, NOW).unwrap().unwrap();
        assert!(a.unsent(g).is_empty());
        let texts: Vec<_> = a.messages(g).unwrap().into_iter().map(|l| l.text).collect();
        assert_eq!(texts, vec![Some("once".into())]);
    }

    /// K33: a phone that is behind doesn't post; the message
    /// stays, not refused, and goes once it has caught up.
    #[test]
    fn one_that_cant_go_yet_is_kept_for_later() {
        let (mut a, g, _) = node_in_a_group();
        a.queue_send(g, "later", NOW).unwrap();
        let own = a.own_seq.get(&g).copied().unwrap_or(0);
        a.own_seq.insert(g, own + 5);
        assert!(matches!(
            a.send_next(g, NOW),
            Some(Err(crate::NodeError::Behind))
        ));
        assert!(!a.unsent(g)[0].refused);
        assert_eq!(a.groups_to_send(), vec![g]);
        a.own_seq.insert(g, own);
        a.send_next(g, NOW).unwrap().unwrap();
        assert!(a.unsent(g).is_empty());
    }
}
