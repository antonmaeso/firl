//! Single-signer revocations and votes (PLAN.md §4): unfriend, approval
//! revocation, end of guardianship, and a vote to remove a group member.
//!
//! Revocations cancel the matching records **dated at or before** them. A
//! later record (meeting again, a fresh approval) counts again: that's how a
//! parent "approves again" (ADR 0009) and how friends can make up.

use super::{Approval, GroupId, GuardianCert, MetCert, RecordError};
use crate::{signing_bytes, Domain, ProtocolVersion, Record, RecordKind};
use firl_types::{PublicKey, Signature};
use serde::{Deserialize, Serialize};

/// A removal vote counts for this long after it was signed (7 days, ADR 0010).
pub const VOTE_LIFETIME_SECS: u64 = 7 * 24 * 60 * 60;

/// Version check, two different people, and `signer`'s signature over `bytes`.
fn check(
    version: ProtocolVersion,
    distinct: (PublicKey, PublicKey),
    what: &'static str,
    signer: &PublicKey,
    bytes: &[u8],
    sig: &Signature,
) -> Result<(), RecordError> {
    version.check().map_err(RecordError::Version)?;
    if distinct.0 == distinct.1 {
        return Err(RecordError::Malformed(what));
    }
    if !firl_crypto::is_valid(signer, bytes, sig) {
        return Err(RecordError::BadSignature);
    }
    Ok(())
}

/// "`by` unfriends `other`". One side is enough (ADR 0005); `by` leaves the
/// groups they share (enforced by the rules).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactRevocation {
    /// Protocol version (signed).
    pub version: ProtocolVersion,
    /// Who unfriends (and signs).
    pub by: PublicKey,
    /// The other person.
    pub other: PublicKey,
    /// When (unix seconds).
    pub created_at: u64,
    /// `by`'s signature.
    pub sig: Signature,
}

impl ContactRevocation {
    /// Builds and signs an unfriend with `by`'s key.
    pub fn sign<E>(
        by: PublicKey,
        other: PublicKey,
        created_at: u64,
        by_sign: impl FnOnce(&[u8]) -> Result<Signature, E>,
    ) -> Result<Self, E> {
        let mut r = ContactRevocation {
            version: ProtocolVersion::CURRENT,
            by,
            other,
            created_at,
            sig: Signature([0; 64]),
        };
        r.sig = by_sign(&r.signing_bytes())?;
        Ok(r)
    }

    /// The bytes `by` signs.
    pub fn signing_bytes(&self) -> Vec<u8> {
        signing_bytes(
            Domain::ContactRevocation,
            self.version,
            &(self.by, self.other, self.created_at),
        )
    }

    /// Version supported, two different people, `by`'s signature valid.
    pub fn verify(&self) -> Result<(), RecordError> {
        check(
            self.version,
            (self.by, self.other),
            "can't unfriend yourself",
            &self.by,
            &self.signing_bytes(),
            &self.sig,
        )
    }

    /// Does this unfriend cancel `cert`? Yes if the cert is between the same
    /// two people and they met at or before the unfriend.
    pub fn revokes(&self, cert: &MetCert) -> bool {
        cert.connects(self.by, self.other) && cert.body.met_at <= self.created_at
    }
}

impl Record for ContactRevocation {
    const KIND: RecordKind = RecordKind::ContactRevocation;
    fn version(&self) -> ProtocolVersion {
        self.version
    }
}

/// "`parent` withdraws approval of `contact` for `child`". The child leaves
/// every group containing that contact (ADR 0009, enforced by the rules).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalRevocation {
    /// Protocol version (signed).
    pub version: ProtocolVersion,
    /// The parent revoking (and signing).
    pub parent: PublicKey,
    /// The supervised child.
    pub child: PublicKey,
    /// The contact no longer approved.
    pub contact: PublicKey,
    /// When (unix seconds).
    pub created_at: u64,
    /// The parent's signature.
    pub sig: Signature,
}

impl ApprovalRevocation {
    /// Builds and signs a revocation with the parent's key.
    pub fn sign<E>(
        parent: PublicKey,
        child: PublicKey,
        contact: PublicKey,
        created_at: u64,
        parent_sign: impl FnOnce(&[u8]) -> Result<Signature, E>,
    ) -> Result<Self, E> {
        let mut r = ApprovalRevocation {
            version: ProtocolVersion::CURRENT,
            parent,
            child,
            contact,
            created_at,
            sig: Signature([0; 64]),
        };
        r.sig = parent_sign(&r.signing_bytes())?;
        Ok(r)
    }

    /// The bytes the parent signs.
    pub fn signing_bytes(&self) -> Vec<u8> {
        signing_bytes(
            Domain::ApprovalRevocation,
            self.version,
            &(self.parent, self.child, self.contact, self.created_at),
        )
    }

    /// Version supported, child and contact differ, parent's signature valid.
    pub fn verify(&self) -> Result<(), RecordError> {
        check(
            self.version,
            (self.child, self.contact),
            "child and contact are the same",
            &self.parent,
            &self.signing_bytes(),
            &self.sig,
        )
    }

    /// Does this cancel `approval`? Yes for the same child and contact,
    /// approved at or before this revocation, **by any parent**: when
    /// guardians disagree, the revocation wins (PLAN.md §4 "revocations
    /// win"). Whether `parent` is really a guardian is checked by the rules.
    pub fn revokes(&self, approval: &Approval) -> bool {
        approval.child == self.child
            && approval.contact == self.contact
            && approval.created_at <= self.created_at
    }
}

impl Record for ApprovalRevocation {
    const KIND: RecordKind = RecordKind::ApprovalRevocation;
    fn version(&self) -> ProtocolVersion {
        self.version
    }
}

/// "`parent` stops supervising `child`" (e.g. the child grew up).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuardianshipEnd {
    /// Protocol version (signed).
    pub version: ProtocolVersion,
    /// The parent ending the link (and signing).
    pub parent: PublicKey,
    /// The child.
    pub child: PublicKey,
    /// When (unix seconds).
    pub created_at: u64,
    /// The parent's signature.
    pub sig: Signature,
}

impl GuardianshipEnd {
    /// Builds and signs the end with the parent's key.
    pub fn sign<E>(
        parent: PublicKey,
        child: PublicKey,
        created_at: u64,
        parent_sign: impl FnOnce(&[u8]) -> Result<Signature, E>,
    ) -> Result<Self, E> {
        let mut r = GuardianshipEnd {
            version: ProtocolVersion::CURRENT,
            parent,
            child,
            created_at,
            sig: Signature([0; 64]),
        };
        r.sig = parent_sign(&r.signing_bytes())?;
        Ok(r)
    }

    /// The bytes the parent signs.
    pub fn signing_bytes(&self) -> Vec<u8> {
        signing_bytes(
            Domain::GuardianshipEnd,
            self.version,
            &(self.parent, self.child, self.created_at),
        )
    }

    /// Version supported, two different people, parent's signature valid.
    pub fn verify(&self) -> Result<(), RecordError> {
        check(
            self.version,
            (self.parent, self.child),
            "parent and child are the same",
            &self.parent,
            &self.signing_bytes(),
            &self.sig,
        )
    }

    /// Does this end `link`? Yes for the same parent and child, linked at or
    /// before this record. (Another parent's link to the child is unaffected.)
    pub fn ends(&self, link: &GuardianCert) -> bool {
        link.body.parent == self.parent
            && link.body.child == self.child
            && link.body.created_at <= self.created_at
    }
}

impl Record for GuardianshipEnd {
    const KIND: RecordKind = RecordKind::GuardianshipEnd;
    fn version(&self) -> ProtocolVersion {
        self.version
    }
}

/// "`voter` votes to remove `target` from `group`". Removal happens once
/// more than half of the other members have live votes (ADR 0010, enforced
/// by the rules). Votes expire after [`VOTE_LIFETIME_SECS`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemovalVote {
    /// Protocol version (signed).
    pub version: ProtocolVersion,
    /// The group.
    pub group: GroupId,
    /// Who votes (and signs).
    pub voter: PublicKey,
    /// Who they vote to remove.
    pub target: PublicKey,
    /// When (unix seconds).
    pub created_at: u64,
    /// The voter's signature.
    pub sig: Signature,
}

impl RemovalVote {
    /// Builds and signs a vote with the voter's key.
    pub fn sign<E>(
        group: GroupId,
        voter: PublicKey,
        target: PublicKey,
        created_at: u64,
        voter_sign: impl FnOnce(&[u8]) -> Result<Signature, E>,
    ) -> Result<Self, E> {
        let mut v = RemovalVote {
            version: ProtocolVersion::CURRENT,
            group,
            voter,
            target,
            created_at,
            sig: Signature([0; 64]),
        };
        v.sig = voter_sign(&v.signing_bytes())?;
        Ok(v)
    }

    /// The bytes the voter signs.
    pub fn signing_bytes(&self) -> Vec<u8> {
        signing_bytes(
            Domain::RemovalVote,
            self.version,
            &(self.group, self.voter, self.target, self.created_at),
        )
    }

    /// Version supported, not a vote against yourself (just leave), voter's
    /// signature valid.
    pub fn verify(&self) -> Result<(), RecordError> {
        check(
            self.version,
            (self.voter, self.target),
            "can't vote to remove yourself",
            &self.voter,
            &self.signing_bytes(),
            &self.sig,
        )
    }

    /// The first time the vote no longer counts.
    pub fn expires_at(&self) -> u64 {
        self.created_at.saturating_add(VOTE_LIFETIME_SECS)
    }

    /// Does the vote count at time `t`? From when it was made until it
    /// expires. The rules use another record's time for `t` (e.g. the vote
    /// that completes the majority), never the phone's clock, so every phone
    /// gets the same answer.
    pub fn is_live_at(&self, t: u64) -> bool {
        self.created_at <= t && t < self.expires_at()
    }
}

impl Record for RemovalVote {
    const KIND: RecordKind = RecordKind::RemovalVote;
    fn version(&self) -> ProtocolVersion {
        self.version
    }
}
