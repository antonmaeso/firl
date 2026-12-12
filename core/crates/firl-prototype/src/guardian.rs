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

use crate::identity::Identity;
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
