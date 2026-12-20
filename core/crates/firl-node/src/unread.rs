//! What a chats list needs: each group's last message, and how many the
//! owner hasn't read. Reading is this phone's own business: nobody is told.

use crate::node::{ChatLine, Node, NodeError};
use crate::persist::Changes;
use firl_protocol::records::GroupId;
use firl_types::PublicKey;
use std::collections::{BTreeMap, BTreeSet};

/// A group in the chats list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    /// The last chat line in the group's order.
    pub last: Option<ChatLine>,
    /// Others' messages that can be read and haven't been. Locked ones don't
    /// count: there is nothing to read yet.
    pub unread: u32,
    /// When the last chat line says it was written; without one, when
    /// something last happened in the group. This phone's newest message
    /// not sent yet, if later.
    pub at: u64,
    /// This phone's newest message not sent yet, if any (K45): the list
    /// shows it rather than the last sent one.
    pub unsent: Option<crate::unsent::Unsent>,
}

impl Node {
    /// `group`'s last message and unread count. Decrypts only those.
    pub fn summary(&mut self, group: GroupId) -> Result<Summary, NodeError> {
        let me = self.id();
        let g = self.groups.get(&group).ok_or(NodeError::UnknownGroup)?;
        let sent_at = |(a, n): (PublicKey, u64)| g.range(a, n, n).first().map_or(0, |e| e.sent_at);
        let lines: BTreeMap<(PublicKey, u64), _> =
            g.chats().into_iter().map(|(a, n, s)| ((a, n), s)).collect();
        let order = g.order();
        let mut last = None;
        if let Some(key) = order.iter().rev().find(|k| lines.contains_key(k)) {
            let text = self
                .opened
                .open(&mut self.crypto, group, key.0, key.1, lines[key]);
            last = Some(ChatLine {
                author: key.0,
                seq: key.1,
                sent_at: sent_at(*key),
                text,
            });
        }
        let at = match &last {
            Some(l) => l.sent_at,
            None => order.last().map_or(0, |k| sent_at(*k)),
        };
        let mut unread = 0;
        for ((author, seq), sealed) in &lines {
            let read = self.read.get(&(group, *author)).copied().unwrap_or(0);
            if *author != me
                && *seq > read
                && self
                    .opened
                    .readable(&mut self.crypto, group, *author, *seq, sealed)
            {
                unread += 1;
            }
        }
        let unsent = self
            .unsent
            .get(&group)
            .and_then(|q| q.values().next_back())
            .cloned();
        let at = unsent.as_ref().map_or(at, |u| at.max(u.at));
        Ok(Summary {
            last,
            unread,
            at,
            unsent,
        })
    }

    /// The owner saw everything in `group` that can be read now.
    pub fn mark_read(&mut self, group: GroupId) -> Result<(), NodeError> {
        let me = self.id();
        let g = self.groups.get(&group).ok_or(NodeError::UnknownGroup)?;
        let mut done = BTreeSet::new();
        let mut marks = Vec::new();
        // Newest first: each author's last readable message is the mark.
        for (author, seq, sealed) in g.chats().into_iter().rev() {
            let read = self.read.get(&(group, author)).copied().unwrap_or(0);
            if author == me || seq <= read || done.contains(&author) {
                continue;
            }
            if self
                .opened
                .readable(&mut self.crypto, group, author, seq, sealed)
            {
                done.insert(author);
                marks.push(((group, author), seq));
            }
        }
        if marks.is_empty() {
            return Ok(());
        }
        let before = self.read.clone();
        let c = Changes {
            read: marks.iter().map(|(k, _)| *k).collect(),
            ..Changes::default()
        };
        self.read.extend(marks);
        if let Err(e) = self.commit(c) {
            self.read = before;
            return Err(e);
        }
        Ok(())
    }
}
