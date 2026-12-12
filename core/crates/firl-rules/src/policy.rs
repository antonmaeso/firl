//! Policies: the rule sets every phone runs on every membership change
//! (ADR 0014). Each one answers "may these people be in a group together?".
//!
//! The policy engine runs [`standard_policies`] in order on every `Create`
//! and `Add`; the first refusal wins. Effects of leaving, votes and
//! revocations are applied by the group state itself (`crate::Group`).

use crate::reject::Reject;
use firl_protocol::records::{
    Approval, ApprovalRevocation, ContactRevocation, GuardianCert, GuardianshipEnd, MetCert,
};
use firl_types::PublicKey;

/// What a policy may look at when checking one action. Everything here is
/// derived from the group log, so every phone builds the same context.
///
/// **Every record in a `Context` has already had its signatures checked**
/// (the group drops invalid ones once per replay), so policies don't verify
/// again.
pub struct Context<'a> {
    /// MetCerts known to the group, plus any carried by the action.
    pub certs: &'a [MetCert],
    /// Guardian links known to the group, plus any carried by the action.
    pub guardians: &'a [GuardianCert],
    /// Parent approvals known to the group, plus any carried by the action.
    pub approvals: &'a [Approval],
    /// Unfriends that count against this action (not posted after it).
    pub unfriends: &'a [ContactRevocation],
    /// Approval revocations that count against this action.
    pub approval_revocations: &'a [ApprovalRevocation],
    /// Guardianship ends that happened before this action.
    pub guardianship_ends: &'a [GuardianshipEnd],
    /// Every guardian link anywhere in the log: used to check that a
    /// revocation's signer really is a parent of the child.
    pub all_guardians: &'a [GuardianCert],
    /// The action's time (its `sent_at`), for guardian end dates.
    pub now: u64,
}

impl Context<'_> {
    /// Have `x` and `y` met, by a valid MetCert that no unfriend cancels?
    pub fn have_met(&self, x: PublicKey, y: PublicKey) -> bool {
        self.certs
            .iter()
            .any(|c| c.connects(x, y) && !self.unfriends.iter().any(|r| r.revokes(c)))
    }

    /// Is `parent` a guardian of `child` by any valid link in the log?
    pub fn is_any_guardian(&self, parent: PublicKey, child: PublicKey) -> bool {
        self.all_guardians
            .iter()
            .any(|g| g.body.parent == parent && g.body.child == child)
    }

    /// `child`'s parents right now: valid links, before their end date, not
    /// ended by a `GuardianshipEnd`. Empty = not supervised.
    pub fn parents_of(&self, child: PublicKey) -> Vec<PublicKey> {
        let mut out: Vec<PublicKey> = self
            .guardians
            .iter()
            .filter(|g| {
                g.body.child == child
                    && g.is_active_at(self.now)
                    && !self.guardianship_ends.iter().any(|e| e.ends(g))
            })
            .map(|g| g.body.parent)
            .collect();
        out.sort();
        out.dedup();
        out
    }

    /// May `child` be grouped with `other`? Yes if `child` isn't supervised,
    /// `other` is one of their parents, or a parent approved `other` and no
    /// parent has revoked that approval since.
    pub fn approved_for(&self, child: PublicKey, other: PublicKey) -> bool {
        let parents = self.parents_of(child);
        parents.is_empty()
            || parents.contains(&other)
            || self.approvals.iter().any(|a| {
                a.child == child
                    && a.contact == other
                    && parents.contains(&a.parent)
                    && !self
                        .approval_revocations
                        .iter()
                        .any(|r| self.is_any_guardian(r.parent, child) && r.revokes(a))
            })
    }
}

/// One rule set. `existing` are the active members; `newcomers` are joining
/// (all members, for `Create`).
pub trait Policy {
    /// A short name for debugging.
    fn name(&self) -> &'static str;
    /// `Ok` if the group may have `existing` and `newcomers` together.
    fn check(
        &self,
        ctx: &Context<'_>,
        existing: &[PublicKey],
        newcomers: &[PublicKey],
    ) -> Result<(), Reject>;
}

/// "Everyone in a group has met everyone else" (the all-pairs rule).
pub struct MeetPolicy;

impl Policy for MeetPolicy {
    fn name(&self) -> &'static str {
        "meet"
    }

    fn check(
        &self,
        ctx: &Context<'_>,
        existing: &[PublicKey],
        newcomers: &[PublicKey],
    ) -> Result<(), Reject> {
        for (i, &n) in newcomers.iter().enumerate() {
            for &other in existing.iter().chain(&newcomers[i + 1..]) {
                if !ctx.have_met(n, other) {
                    return Err(Reject::HaveNotMet(n, other));
                }
            }
        }
        Ok(())
    }
}

/// "A supervised child is only grouped with people a parent approved", in
/// both directions (ADR 0009).
pub struct GuardianPolicy;

impl Policy for GuardianPolicy {
    fn name(&self) -> &'static str {
        "guardian"
    }

    fn check(
        &self,
        ctx: &Context<'_>,
        existing: &[PublicKey],
        newcomers: &[PublicKey],
    ) -> Result<(), Reject> {
        for (i, &n) in newcomers.iter().enumerate() {
            for &other in existing.iter().chain(&newcomers[i + 1..]) {
                for (child, contact) in [(n, other), (other, n)] {
                    if !ctx.approved_for(child, contact) {
                        return Err(Reject::NotApprovedByParent { child, contact });
                    }
                }
            }
        }
        Ok(())
    }
}

/// The policies every phone runs, in order. Never optional (consensus).
pub fn standard_policies() -> [&'static dyn Policy; 2] {
    [&MeetPolicy, &GuardianPolicy]
}
