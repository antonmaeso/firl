//! What happened in a group besides chat, for showing between the messages:
//! who started it, who was added, who left.

use crate::node::{Node, NodeError};
use firl_protocol::records::{Body, GroupId, GroupRevocation};
use firl_rules::Outcome;
use firl_types::PublicKey;
use std::collections::BTreeSet;

/// Something that happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    /// The author started the group.
    Started,
    /// The author added this person.
    Added(PublicKey),
    /// This person left. Whatever the reason was (they left, or removed
    /// someone here as a contact), the others aren't told it: ADR 0039.
    Left(PublicKey),
}

/// A note between the messages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Note {
    /// Whose message in the log did it.
    pub author: PublicKey,
    /// That message's number.
    pub seq: u64,
    /// When it says it was written.
    pub sent_at: u64,
    /// What happened.
    pub what: What,
    /// How many chat messages come before it, in the group's order.
    pub place: usize,
}

impl Node {
    /// `group`'s notes, in the order every phone shows. Only what took
    /// effect: a refused add isn't one.
    pub fn notes(&self, group: GroupId) -> Result<Vec<Note>, NodeError> {
        let g = self.groups.get(&group).ok_or(NodeError::UnknownGroup)?;
        let mut inside: BTreeSet<PublicKey> = BTreeSet::new();
        let mut place = 0;
        let mut notes = Vec::new();
        for (author, seq) in g.order() {
            if g.outcome(author, seq) != Some(&Outcome::Applied) {
                continue;
            }
            let found = g.range(author, seq, seq);
            let Some(e) = found.first() else { continue };
            // People keep their place in the group when their key moves.
            let now = |k: PublicKey| g.current_key(k);
            let what = match &e.body {
                Body::Chat(_) => {
                    place += 1;
                    continue;
                }
                Body::Create { members, .. } => {
                    inside.extend(members.iter().map(|m| now(*m)));
                    inside.insert(now(author));
                    What::Started
                }
                Body::Add { member, .. } => {
                    inside.insert(now(*member));
                    What::Added(now(*member))
                }
                Body::Leave if inside.remove(&now(author)) => What::Left(now(author)),
                // The rules take out `by`, if both were in the group.
                Body::Revoke(GroupRevocation::Contact(r))
                    if inside.contains(&now(r.other)) && inside.remove(&now(r.by)) =>
                {
                    What::Left(now(r.by))
                }
                Body::Revoke(GroupRevocation::Approval(r))
                    if inside.contains(&now(r.contact)) && inside.remove(&now(r.child)) =>
                {
                    What::Left(now(r.child))
                }
                // Votes and key changes come with their own screens.
                _ => continue,
            };
            notes.push(Note {
                author: now(author),
                seq,
                sent_at: e.sent_at,
                what,
                place,
            });
        }
        Ok(notes)
    }
}
