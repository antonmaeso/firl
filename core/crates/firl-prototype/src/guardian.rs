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
use firl_crypto::Signature;
use firl_ports::SignError;
use serde::{Deserialize, Serialize};

const GUARDIAN_DOMAIN: &[u8] = b"firl/guardian/v1";
const APPROVAL_DOMAIN: &[u8] = b"firl/approval/v1";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuardianBody {
    pub parent: PublicId,
    pub child: PublicId,
    pub created_at: u64,
}

/// "`parent` supervises `child`", signed by both (done in person).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GuardianCert {
    pub body: GuardianBody,
    pub sig_parent: Signature,
    pub sig_child: Signature,
}

impl GuardianCert {
    /// Both phones sign. In the app this happens in person, like meeting.
    pub fn create(parent: &Identity, child: &Identity, now: u64) -> Result<Self, SignError> {
        let body = GuardianBody {
            parent: parent.id(),
            child: child.id(),
            created_at: now,
        };
        let bytes = guardian_bytes(&body);
        Ok(GuardianCert {
            sig_parent: parent.sign(&bytes)?,
            sig_child: child.sign(&bytes)?,
            body,
        })
    }

    pub fn verify(&self) -> bool {
        let bytes = guardian_bytes(&self.body);
        self.body.parent != self.body.child
            && self.body.parent.verify(&bytes, &self.sig_parent)
            && self.body.child.verify(&bytes, &self.sig_child)
    }
}

fn guardian_bytes(body: &GuardianBody) -> Vec<u8> {
    postcard::to_allocvec(&(GUARDIAN_DOMAIN, body)).expect("serializes")
}

/// "`parent` approves `contact` for `child`", signed by the parent.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Approval {
    pub parent: PublicId,
    pub child: PublicId,
    pub contact: PublicId,
    pub sig: Signature,
}

impl Approval {
    pub fn new(parent: &Identity, child: PublicId, contact: PublicId) -> Result<Self, SignError> {
        let sig = parent.sign(&approval_bytes(parent.id(), child, contact))?;
        Ok(Approval {
            parent: parent.id(),
            child,
            contact,
            sig,
        })
    }

    pub fn verify(&self) -> bool {
        self.parent.verify(
            &approval_bytes(self.parent, self.child, self.contact),
            &self.sig,
        )
    }
}

fn approval_bytes(parent: PublicId, child: PublicId, contact: PublicId) -> Vec<u8> {
    postcard::to_allocvec(&(APPROVAL_DOMAIN, parent, child, contact)).expect("serializes")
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
