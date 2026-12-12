//! Messages. Each one is signed by its author and numbered in the author's own
//! sequence (1, 2, 3, ...). That lets any phone pass on anyone's messages:
//! the signature proves who wrote them and that nobody changed them.

use crate::guardian::{Approval, GuardianCert};
use crate::identity::{Identity, PublicId};
use crate::metcert::MetCert;
use firl_crypto::Signature;
use firl_ports::SignError;
use serde::{Deserialize, Serialize};
use std::fmt;

const MSG_DOMAIN: &[u8] = b"firl/msg/v1";

/// A group's id: a hash of the founder's key, a random salt and the name.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct GroupId(pub [u8; 32]);

impl GroupId {
    pub fn derive(founder: PublicId, salt: &[u8; 16], name: &str) -> Self {
        let mut h = blake3::Hasher::new();
        h.update(b"firl/group/v1");
        h.update(founder.as_bytes());
        h.update(salt);
        h.update(name.as_bytes());
        GroupId(*h.finalize().as_bytes())
    }
}

impl fmt::Debug for GroupId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let hex: String = self.0[..4].iter().map(|b| format!("{b:02x}")).collect();
        write!(f, "GroupId({hex})")
    }
}

/// What a message says. Membership changes are messages too, so they sync
/// the same way as chat.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Body {
    /// Founder's first message: the group's name and starting members, plus
    /// MetCerts proving every pair of them has met. Supervised children
    /// bring their GuardianCerts and their parents' Approvals.
    Create {
        name: String,
        salt: [u8; 16],
        members: Vec<PublicId>,
        certs: Vec<MetCert>,
        guardians: Vec<GuardianCert>,
        approvals: Vec<Approval>,
    },
    /// A chat message.
    Text(String),
    /// Add someone. `certs` must show they've met every current member, and
    /// any parent approvals needed for supervised children.
    Add {
        member: PublicId,
        certs: Vec<MetCert>,
        guardians: Vec<GuardianCert>,
        approvals: Vec<Approval>,
    },
    /// Remove someone. Their messages numbered after `last_seq` are refused.
    Remove { member: PublicId, last_seq: u64 },
}

/// A signed message as it travels between phones.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Envelope {
    pub group: GroupId,
    pub author: PublicId,
    pub seq: u64,
    pub body: Body,
    pub sig: Signature,
}

impl Envelope {
    /// Signs a new message. Fails only if the author's device won't sign.
    pub fn new(author: &Identity, group: GroupId, seq: u64, body: Body) -> Result<Self, SignError> {
        let sig = author.sign(&signing_bytes(group, author.id(), seq, &body))?;
        Ok(Envelope {
            group,
            author: author.id(),
            seq,
            body,
            sig,
        })
    }

    /// The author really signed exactly this content.
    pub fn verify_sig(&self) -> bool {
        self.author.verify(
            &signing_bytes(self.group, self.author, self.seq, &self.body),
            &self.sig,
        )
    }
}

fn signing_bytes(group: GroupId, author: PublicId, seq: u64, body: &Body) -> Vec<u8> {
    postcard::to_allocvec(&(MSG_DOMAIN, group, author, seq, body)).expect("serializes")
}
