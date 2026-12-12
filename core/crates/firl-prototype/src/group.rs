//! One phone's copy of one group chat (a "replica").
//!
//! Every phone checks every message for itself. Nothing is trusted just because
//! another phone sent it:
//!
//! - the author's signature must be valid,
//! - the author must be a member (and not removed),
//! - an author's messages are applied in order 1, 2, 3, ... (later ones wait),
//! - an `Add` must prove the new person has met every current member,
//! - supervised children may only be grouped with parent-approved people.
//!
//! A message that can't be applied *yet* (author not added yet, or an earlier
//! number still missing) waits in `pending` until it can.

use crate::guardian::{Approval, GuardianCert, Supervision};
use crate::identity::{Identity, PublicId};
use crate::message::{Body, Envelope, GroupId};
use crate::metcert::{missing_meeting, MetCert};
use crate::sync::VersionVector;
use firl_ports::SignError;
use firl_protocol::{FrameError, VersionError};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reject {
    WrongGroup,
    BadSignature,
    /// The author signed two different messages with the same number.
    Equivocation {
        author: PublicId,
        seq: u64,
    },
    /// The "everyone has met everyone" rule is broken by this pair.
    HaveNotMet(PublicId, PublicId),
    /// `child` is supervised and no parent has approved `contact`.
    NotApprovedByParent {
        child: PublicId,
        contact: PublicId,
    },
    /// `Create` doesn't match the group id, or is malformed.
    BadCreate,
    AlreadyMember(PublicId),
    NotMember(PublicId),
    /// Message from a removed member, numbered after their cut-off.
    Removed {
        author: PublicId,
        seq: u64,
    },
    /// Our own device refused to sign the message (nothing was sent).
    SigningFailed(SignError),
    /// Written under a protocol version this phone can't handle.
    UnsupportedVersion(VersionError),
    /// The bytes received weren't a valid record (`firl_protocol::from_frame`).
    Malformed(FrameError),
}

#[derive(Debug, Clone)]
struct Member {
    /// `Some(n)`: removed; messages after `n` are refused.
    removed_after: Option<u64>,
}

pub struct Replica {
    pub group: GroupId,
    name: Option<String>,
    /// Applied messages: author -> seq -> message. Always 1..=n with no gaps.
    log: BTreeMap<PublicId, BTreeMap<u64, Envelope>>,
    /// Correctly signed, but not applicable yet.
    pending: Vec<Envelope>,
    members: BTreeMap<PublicId, Member>,
    /// Every valid MetCert seen in this group (from Create/Add).
    certs: Vec<MetCert>,
    /// Parent/child links and approvals seen in this group.
    guardians: Vec<GuardianCert>,
    approvals: Vec<Approval>,
    /// Messages that were checked and refused (kept for inspection/tests).
    pub rejected: Vec<(PublicId, u64, Reject)>,
}

impl Replica {
    /// An empty copy of a group, filled by receiving its messages.
    pub fn new(group: GroupId) -> Self {
        Replica {
            group,
            name: None,
            log: BTreeMap::new(),
            pending: Vec::new(),
            members: BTreeMap::new(),
            certs: Vec::new(),
            guardians: Vec::new(),
            approvals: Vec::new(),
            rejected: Vec::new(),
        }
    }

    /// Starts a new group. Fails unless every pair of `members` has met (and
    /// supervised children's parents approved everyone).
    /// `members` should include the founder.
    pub fn create(
        founder: &Identity,
        name: &str,
        mut members: Vec<PublicId>,
        certs: Vec<MetCert>,
        guardians: Vec<GuardianCert>,
        approvals: Vec<Approval>,
    ) -> Result<Replica, Reject> {
        if !members.contains(&founder.id()) {
            members.push(founder.id());
        }
        members.sort();
        members.dedup();
        if let Some((x, y)) = missing_meeting(&members, &certs) {
            return Err(Reject::HaveNotMet(x, y));
        }
        let sup = Supervision {
            guardians: &guardians,
            approvals: &approvals,
        };
        if let Some((child, contact)) = sup.missing_approval(&members) {
            return Err(Reject::NotApprovedByParent { child, contact });
        }
        let certs = relevant_certs(&members, certs);
        let (guardians, approvals) = relevant_supervision(&members, guardians, approvals);
        let salt: [u8; 16] = crate::identity::random_bytes();
        let group = GroupId::derive(founder.id(), &salt, name);
        let env = founder
            .envelope(
                group,
                1,
                Body::Create {
                    name: name.to_string(),
                    salt,
                    members,
                    certs,
                    guardians,
                    approvals,
                },
            )
            .map_err(Reject::SigningFailed)?;
        let mut replica = Replica::new(group);
        replica.insert(env)?;
        Ok(replica)
    }

    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// Writes a new message as `me`, applies it locally and returns it so it
    /// can be sent to others.
    pub fn compose(&mut self, me: &Identity, body: Body) -> Result<Envelope, Reject> {
        if !self.is_active(me.id()) {
            return Err(Reject::NotMember(me.id()));
        }
        let seq = self.last_seq(me.id()) + 1;
        let env = me
            .envelope(self.group, seq, body)
            .map_err(Reject::SigningFailed)?;
        self.insert(env.clone())?;
        Ok(env)
    }

    /// Proposes adding `member`, who supplies their MetCerts (and, if
    /// relevant, guardian links and parent approvals). Checked locally first,
    /// so you find out right away if a rule would be broken.
    pub fn add(
        &mut self,
        me: &Identity,
        member: PublicId,
        certs: Vec<MetCert>,
        guardians: Vec<GuardianCert>,
        approvals: Vec<Approval>,
    ) -> Result<Envelope, Reject> {
        if self.is_active(member) {
            return Err(Reject::AlreadyMember(member));
        }
        let mut everyone = self.active_members();
        everyone.push(member);
        let mut all = certs;
        all.extend(self.certs.iter().cloned());
        if let Some(pair) = missing_meeting(&everyone, &all) {
            return Err(Reject::HaveNotMet(pair.0, pair.1));
        }
        let mut all_g = guardians;
        all_g.extend(self.guardians.iter().cloned());
        let mut all_a = approvals;
        all_a.extend(self.approvals.iter().cloned());
        let sup = Supervision {
            guardians: &all_g,
            approvals: &all_a,
        };
        if let Some((child, contact)) = sup.missing_approval(&everyone) {
            return Err(Reject::NotApprovedByParent { child, contact });
        }
        let certs = relevant_certs(&everyone, all)
            .into_iter()
            .filter(|c| c.body.a == member || c.body.b == member)
            .collect();
        let (guardians, approvals) = relevant_supervision(&everyone, all_g, all_a);
        self.compose(
            me,
            Body::Add {
                member,
                certs,
                guardians,
                approvals,
            },
        )
    }

    /// Receives a message (from sync, Bluetooth, anywhere).
    ///
    /// `Ok(())` means it was stored: applied now, or pending until it can be.
    /// Duplicates are fine and ignored. If this message is checked and
    /// refused, the reason is returned (and recorded in `rejected`).
    pub fn insert(&mut self, env: Envelope) -> Result<(), Reject> {
        if env.group != self.group {
            return Err(Reject::WrongGroup);
        }
        env.version.check().map_err(Reject::UnsupportedVersion)?;
        if !env.verify_sig() {
            return Err(Reject::BadSignature);
        }
        // Already have this exact message? Same number but different content?
        let existing = self
            .log
            .get(&env.author)
            .and_then(|m| m.get(&env.seq))
            .or_else(|| {
                self.pending
                    .iter()
                    .find(|p| p.author == env.author && p.seq == env.seq)
            });
        if let Some(existing) = existing {
            return if existing.sig == env.sig {
                Ok(())
            } else {
                Err(Reject::Equivocation {
                    author: env.author,
                    seq: env.seq,
                })
            };
        }

        let (author, seq) = (env.author, env.seq);
        let rejected_before = self.rejected.len();
        self.pending.push(env);
        self.apply_pending();
        match self.rejected[rejected_before..]
            .iter()
            .find(|(a, s, _)| *a == author && *s == seq)
        {
            Some((_, _, reason)) => Err(reason.clone()),
            None => Ok(()),
        }
    }

    /// Applies everything in `pending` that can be applied, repeatedly, since
    /// applying one message (e.g. an Add) can unblock others.
    fn apply_pending(&mut self) {
        loop {
            let mut progressed = false;
            let mut i = 0;
            while i < self.pending.len() {
                match self.check(&self.pending[i]) {
                    Check::Wait => i += 1,
                    Check::Apply => {
                        let env = self.pending.swap_remove(i);
                        self.apply(env);
                        progressed = true;
                    }
                    Check::Reject(reason) => {
                        let env = self.pending.swap_remove(i);
                        self.rejected.push((env.author, env.seq, reason));
                        progressed = true;
                    }
                }
            }
            if !progressed {
                break;
            }
        }
    }

    fn check(&self, env: &Envelope) -> Check {
        // Nothing can be applied before the group's Create message.
        if self.name.is_none() {
            return match &env.body {
                Body::Create {
                    name,
                    salt,
                    members,
                    certs,
                    guardians,
                    approvals,
                } => {
                    let sup = Supervision {
                        guardians,
                        approvals,
                    };
                    if env.seq != 1
                        || GroupId::derive(env.author, salt, name) != self.group
                        || !members.contains(&env.author)
                    {
                        Check::Reject(Reject::BadCreate)
                    } else if let Some((x, y)) = missing_meeting(members, certs) {
                        Check::Reject(Reject::HaveNotMet(x, y))
                    } else if let Some((child, contact)) = sup.missing_approval(members) {
                        Check::Reject(Reject::NotApprovedByParent { child, contact })
                    } else {
                        Check::Apply
                    }
                }
                _ => Check::Wait,
            };
        }
        if matches!(env.body, Body::Create { .. }) {
            return Check::Reject(Reject::BadCreate);
        }

        // Is the author allowed to post this message?
        match self.members.get(&env.author) {
            None => return Check::Wait, // maybe their Add hasn't arrived yet
            Some(Member {
                removed_after: Some(last),
            }) if env.seq > *last => {
                return Check::Reject(Reject::Removed {
                    author: env.author,
                    seq: env.seq,
                });
            }
            Some(_) => {}
        }
        // Apply each author's messages strictly in order.
        if env.seq != self.last_seq(env.author) + 1 {
            return Check::Wait;
        }

        match &env.body {
            Body::Create { .. } => unreachable!(),
            Body::Text(_) => Check::Apply,
            Body::Add {
                member,
                certs,
                guardians,
                approvals,
            } => {
                if self.is_active(*member) {
                    return Check::Reject(Reject::AlreadyMember(*member));
                }
                let all_g: Vec<GuardianCert> = guardians
                    .iter()
                    .chain(self.guardians.iter())
                    .cloned()
                    .collect();
                let all_a: Vec<Approval> = approvals
                    .iter()
                    .chain(self.approvals.iter())
                    .cloned()
                    .collect();
                let sup = Supervision {
                    guardians: &all_g,
                    approvals: &all_a,
                };
                // The key rule: the new person must have met every member.
                for existing in self.active_members() {
                    let met = certs
                        .iter()
                        .chain(self.certs.iter())
                        .any(|c| c.connects(*member, existing) && c.verify());
                    if !met {
                        return Check::Reject(Reject::HaveNotMet(*member, existing));
                    }
                    // The parent rule, checked in both directions.
                    if let Some((child, contact)) = sup.missing_approval(&[*member, existing]) {
                        return Check::Reject(Reject::NotApprovedByParent { child, contact });
                    }
                }
                Check::Apply
            }
            Body::Remove { member, .. } => {
                if self.is_active(*member) {
                    Check::Apply
                } else {
                    Check::Reject(Reject::NotMember(*member))
                }
            }
        }
    }

    fn apply(&mut self, env: Envelope) {
        match &env.body {
            Body::Create {
                name,
                members,
                certs,
                guardians,
                approvals,
                ..
            } => {
                self.name = Some(name.clone());
                for m in members {
                    self.members.insert(
                        *m,
                        Member {
                            removed_after: None,
                        },
                    );
                }
                self.certs
                    .extend(certs.iter().filter(|c| c.verify()).cloned());
                self.guardians
                    .extend(guardians.iter().filter(|g| g.verify()).cloned());
                self.approvals
                    .extend(approvals.iter().filter(|a| a.verify()).cloned());
            }
            Body::Add {
                member,
                certs,
                guardians,
                approvals,
            } => {
                self.members.insert(
                    *member,
                    Member {
                        removed_after: None,
                    },
                );
                self.certs
                    .extend(certs.iter().filter(|c| c.verify()).cloned());
                self.guardians
                    .extend(guardians.iter().filter(|g| g.verify()).cloned());
                self.approvals
                    .extend(approvals.iter().filter(|a| a.verify()).cloned());
            }
            Body::Remove { member, last_seq } => {
                self.members.insert(
                    *member,
                    Member {
                        removed_after: Some(*last_seq),
                    },
                );
            }
            Body::Text(_) => {}
        }
        self.log.entry(env.author).or_default().insert(env.seq, env);
    }

    // ---------- queries ----------

    pub fn is_active(&self, id: PublicId) -> bool {
        matches!(
            self.members.get(&id),
            Some(Member {
                removed_after: None
            })
        )
    }

    pub fn active_members(&self) -> Vec<PublicId> {
        self.members
            .iter()
            .filter(|(_, m)| m.removed_after.is_none())
            .map(|(id, _)| *id)
            .collect()
    }

    /// Highest message number applied from `author` (0 if none).
    pub fn last_seq(&self, author: PublicId) -> u64 {
        self.log
            .get(&author)
            .and_then(|m| m.keys().next_back().copied())
            .unwrap_or(0)
    }

    /// "What I have": the highest number from each author.
    pub fn version_vector(&self) -> VersionVector {
        VersionVector(self.log.keys().map(|a| (*a, self.last_seq(*a))).collect())
    }

    /// Messages `from..=to` by `author` (only ones this phone has applied).
    pub fn range(&self, author: PublicId, from: u64, to: u64) -> Vec<Envelope> {
        self.log
            .get(&author)
            .map(|m| m.range(from..=to).map(|(_, e)| e.clone()).collect())
            .unwrap_or_default()
    }

    /// All chat texts as (author, seq, text), sorted by author then number.
    pub fn texts(&self) -> Vec<(PublicId, u64, String)> {
        self.log
            .values()
            .flat_map(|m| m.values())
            .filter_map(|e| match &e.body {
                Body::Text(t) => Some((e.author, e.seq, t.clone())),
                _ => None,
            })
            .collect()
    }

    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }
}

enum Check {
    Apply,
    Wait,
    Reject(Reject),
}

/// Keeps only valid guardian links and approvals that concern `members`.
fn relevant_supervision(
    members: &[PublicId],
    guardians: Vec<GuardianCert>,
    approvals: Vec<Approval>,
) -> (Vec<GuardianCert>, Vec<Approval>) {
    let mut g: Vec<GuardianCert> = Vec::new();
    for x in guardians {
        if members.contains(&x.body.child) && x.verify() && !g.iter().any(|o| o.body == x.body) {
            g.push(x);
        }
    }
    let mut a: Vec<Approval> = Vec::new();
    for x in approvals {
        let inside = members.contains(&x.child) && members.contains(&x.contact);
        let dup = a.iter().any(|o| o.sig == x.sig);
        if inside && !dup && x.verify() {
            a.push(x);
        }
    }
    (g, a)
}

/// Keeps only valid certs between pairs of `members`.
fn relevant_certs(members: &[PublicId], certs: Vec<MetCert>) -> Vec<MetCert> {
    let mut out: Vec<MetCert> = Vec::new();
    for c in certs {
        let inside = members.contains(&c.body.a) && members.contains(&c.body.b);
        let dup = out.iter().any(|o| o.body == c.body);
        if inside && !dup && c.verify() {
            out.push(c);
        }
    }
    out
}
