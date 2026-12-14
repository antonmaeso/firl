//! Who has this phone's messages. Nothing extra is asked of anyone: a phone
//! that syncs a group says what it holds (ADR 0028), and its own messages
//! say what it had seen. It means "their phone has it", not "they read it".

use crate::node::Node;
use crate::persist::Changes;
use firl_engine::sync::{Request, Response, Summary};
use firl_protocol::records::GroupId;
use firl_types::PublicKey;
use std::collections::BTreeMap;

impl Node {
    /// Up to which of this phone's messages each other active member of
    /// `group` is known to hold (0: none known).
    pub fn reached(&self, group: GroupId) -> BTreeMap<PublicKey, u64> {
        let me = self.id();
        let Some(g) = self.groups.get(&group) else {
            return BTreeMap::new();
        };
        let mark = |peer: PublicKey| {
            let told = self.holds.get(&(group, peer)).copied().unwrap_or(0);
            let last = g.last_seq(peer);
            let wrote = g.range(peer, last, last);
            let saw = wrote.first().and_then(|e| e.deps.get(&me)).copied();
            (peer, told.max(saw.unwrap_or(0)))
        };
        let others = g.active_members().into_iter().filter(|m| *m != me);
        others.map(mark).collect()
    }

    /// `peer` said what it holds. Never more than this phone wrote: a claim
    /// to have later messages would count for ones not written yet.
    pub(crate) fn note_holds(
        &mut self,
        group: GroupId,
        peer: PublicKey,
        summary: &Summary,
        c: &mut Changes,
    ) {
        let me = self.id();
        let Some(g) = self.groups.get(&group).filter(|g| g.is_active(peer)) else {
            return;
        };
        let n = summary.have.get(me).min(g.last_seq(me));
        let known = self.holds.entry((group, peer)).or_insert(0);
        if n > *known {
            *known = n;
            c.holds.insert((group, peer));
        }
    }

    /// Is `from` fetching messages of this phone's it wasn't known to hold?
    /// The answer may still get lost, so it's asked afterwards what it has.
    pub(crate) fn may_hold_more(
        &self,
        group: GroupId,
        from: PublicKey,
        request: &Request,
        answer: &Response,
    ) -> bool {
        let known = self.holds.get(&(group, from)).copied().unwrap_or(0);
        matches!(request, Request::Fetch { author, to, .. } if *author == self.id() && *to > known)
            && matches!(answer, Response::Messages(m) if !m.is_empty())
    }
}

#[cfg(all(test, feature = "dev"))]
mod tests {
    use super::*;
    use firl_engine::sync::VersionVector;

    /// 🔒 A phone claiming messages that don't exist yet doesn't make later
    /// ones look delivered, and someone outside the group doesn't count.
    #[test]
    fn a_false_claim_counts_only_for_what_exists() {
        let (mut node, group, peer) = crate::node::tests::node_in_a_group();
        let me = node.id();
        let own = node.groups[&group].last_seq(me);
        let claim = Summary {
            have: VersionVector([(me, u64::MAX)].into()),
            ..Summary::default()
        };
        let mut c = Changes::default();
        node.note_holds(group, peer, &claim, &mut c);
        assert_eq!(node.reached(group)[&peer], own);
        let stranger = crate::node::tests::phone(9).id();
        node.note_holds(group, stranger, &claim, &mut c);
        assert_eq!(node.reached(group).len(), 1);
        assert_eq!(c.holds.len(), 1);
    }
}
