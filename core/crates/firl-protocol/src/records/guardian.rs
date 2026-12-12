//! Parent / child supervision records: `GuardianCert` and `Approval`.

use crate::{signing_bytes, Domain, ProtocolVersion, Record, RecordKind};
use firl_types::{PublicKey, Signature};
use serde::{Deserialize, Serialize};

/// The statement parent and child both sign.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuardianBody {
    /// Protocol version this link was made under (signed).
    pub version: ProtocolVersion,
    /// The supervising parent.
    pub parent: PublicKey,
    /// The supervised child.
    pub child: PublicKey,
    /// When the link was made (unix seconds).
    pub created_at: u64,
    /// Optional end date set at creation (unix seconds): from then on the
    /// child is unsupervised (PLAN.md §4 "guardianship ended").
    pub ends_at: Option<u64>,
}

impl GuardianBody {
    /// The bytes parent and child sign.
    pub fn signing_bytes(&self) -> Vec<u8> {
        signing_bytes(Domain::Guardian, self.version, self)
    }
}

/// "`parent` supervises `child`", signed by both (done in person).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GuardianCert {
    /// What was signed.
    pub body: GuardianBody,
    /// The parent's signature.
    pub sig_parent: Signature,
    /// The child's signature.
    pub sig_child: Signature,
}

impl GuardianCert {
    /// Builds the link; `parent_sign` and `child_sign` sign with each phone's
    /// key. In the app this happens in person, like meeting.
    pub fn sign<E>(
        body: GuardianBody,
        parent_sign: impl FnOnce(&[u8]) -> Result<Signature, E>,
        child_sign: impl FnOnce(&[u8]) -> Result<Signature, E>,
    ) -> Result<Self, E> {
        let bytes = body.signing_bytes();
        Ok(GuardianCert {
            sig_parent: parent_sign(&bytes)?,
            sig_child: child_sign(&bytes)?,
            body,
        })
    }

    /// Supported version, two different people, both signatures valid.
    pub fn verify(&self) -> bool {
        let bytes = self.body.signing_bytes();
        self.body.version.is_supported()
            && self.body.parent != self.body.child
            && firl_crypto::is_valid(&self.body.parent, &bytes, &self.sig_parent)
            && firl_crypto::is_valid(&self.body.child, &bytes, &self.sig_child)
            && self
                .body
                .ends_at
                .is_none_or(|end| end > self.body.created_at)
    }

    /// Is the link in force at time `t` (before its end date, if any)?
    /// A `GuardianshipEnd` record can end it earlier.
    pub fn is_active_at(&self, t: u64) -> bool {
        self.body.ends_at.is_none_or(|end| t < end)
    }
}

impl Record for GuardianCert {
    const KIND: RecordKind = RecordKind::GuardianCert;
    fn version(&self) -> ProtocolVersion {
        self.body.version
    }
}

/// "`parent` approves `contact` for `child`", signed by the parent.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Approval {
    /// Protocol version this approval was made under (signed).
    pub version: ProtocolVersion,
    /// The approving parent.
    pub parent: PublicKey,
    /// The supervised child.
    pub child: PublicKey,
    /// The contact being approved.
    pub contact: PublicKey,
    /// When (unix seconds). An `ApprovalRevocation` cancels approvals made
    /// at or before it; a later approval counts again.
    pub created_at: u64,
    /// The parent's signature.
    pub sig: Signature,
}

impl Approval {
    /// Builds and signs an approval with the parent's key.
    pub fn sign<E>(
        parent: PublicKey,
        child: PublicKey,
        contact: PublicKey,
        created_at: u64,
        parent_sign: impl FnOnce(&[u8]) -> Result<Signature, E>,
    ) -> Result<Self, E> {
        let mut a = Approval {
            version: ProtocolVersion::CURRENT,
            parent,
            child,
            contact,
            created_at,
            sig: Signature([0; 64]),
        };
        a.sig = parent_sign(&a.signing_bytes())?;
        Ok(a)
    }

    /// The bytes the parent signs.
    pub fn signing_bytes(&self) -> Vec<u8> {
        signing_bytes(
            Domain::Approval,
            self.version,
            &(self.parent, self.child, self.contact, self.created_at),
        )
    }

    /// Supported version and a valid parent signature.
    pub fn verify(&self) -> bool {
        self.version.is_supported()
            && firl_crypto::is_valid(&self.parent, &self.signing_bytes(), &self.sig)
    }
}

impl Record for Approval {
    const KIND: RecordKind = RecordKind::Approval;
    fn version(&self) -> ProtocolVersion {
        self.version
    }
}
