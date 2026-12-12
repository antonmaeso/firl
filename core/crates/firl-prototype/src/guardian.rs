//! Parent / child supervision.
//!
//! - A parent and child meet in person and both sign a [`GuardianCert`]:
//!   "this key is that key's parent".
//! - A supervised child can still meet people, but a contact only counts once
//!   a parent signs an [`Approval`] for it: "I approve <contact> for <child>".
//!   The parent can approve later, remotely.
//! - The rule is checked wherever "have these two met?" is checked (creating a
//!   group, adding a member), on every phone. So a child can't be in a group
//!   with anyone the parent hasn't approved, from either direction.
//!
//! A child can have more than one guardian; approval from any one is enough.
//! A child's own parent never needs approving.

use crate::identity::{Identity, PublicId};
use firl_ports::SignError;
pub use firl_protocol::records::{Approval, GuardianBody, GuardianCert};
use firl_protocol::ProtocolVersion;

/// Parent and child link their phones (both sign). In the app this happens
/// in person, like meeting. Approvals: [`Identity::approve`].
pub fn link(parent: &Identity, child: &Identity, now: u64) -> Result<GuardianCert, SignError> {
    let body = GuardianBody {
        version: ProtocolVersion::CURRENT,
        parent: parent.id(),
        child: child.id(),
        created_at: now,
        ends_at: None,
    };
    GuardianCert::sign(body, |b| parent.sign(b), |b| child.sign(b))
}

/// The supervision facts known in some context (e.g. one group).
pub struct Supervision<'a> {
    pub guardians: &'a [GuardianCert],
    pub approvals: &'a [Approval],
}

impl Supervision<'_> {
    /// Valid guardians of `child` (empty = not supervised).
    pub fn parents_of(&self, child: PublicId) -> Vec<PublicId> {
        self.guardians
            .iter()
            .filter(|g| g.body.child == child && g.verify())
            .map(|g| g.body.parent)
            .collect()
    }

    /// May `child` be connected with `other`? True if `child` isn't
    /// supervised, `other` is one of their parents, or a parent approved.
    fn approved_for(&self, child: PublicId, other: PublicId) -> bool {
        let parents = self.parents_of(child);
        parents.is_empty()
            || parents.contains(&other)
            || self.approvals.iter().any(|a| {
                a.child == child && a.contact == other && parents.contains(&a.parent) && a.verify()
            })
    }

    /// The first (child, contact) pair among `members` lacking approval.
    pub fn missing_approval(&self, members: &[PublicId]) -> Option<(PublicId, PublicId)> {
        for &x in members {
            for &y in members {
                if x != y && !self.approved_for(x, y) {
                    return Some((x, y));
                }
            }
        }
        None
    }
}
