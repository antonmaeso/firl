//! Key changes: `KeyRotation` ("my old key is replaced by this new one") and
//! `KeyRevocation` ("this key is dead"). PLAN.md §3.5 and §4, ADR 0008.

use super::RecordError;
use crate::{signing_bytes, Domain, ProtocolVersion, Record, RecordKind};
use firl_types::{PublicKey, Signature};
use serde::{Deserialize, Serialize};

/// Social recovery (and social revocation) only takes effect this long after
/// it was signed, so the old key can cancel it (48 hours).
pub const SOCIAL_RECOVERY_DELAY_SECS: u64 = 48 * 60 * 60;

/// The fewest recovery friends a person can choose, and the fewest who must
/// co-sign however many were chosen (see [`recovery_friends_needed`]).
pub const MIN_RECOVERY_FRIENDS: usize = 3;

/// How many of `chosen` recovery friends must co-sign a social recovery or
/// revocation: more than half of them, and never fewer than
/// [`MIN_RECOVERY_FRIENDS`] (K70, ADR 0050). 3 of 3, 4 or 5; 4 of 6 or 7;
/// 5 of 8 or 9; and so on. The rules apply it with the friends list of the
/// key's recovery cert, which the record itself doesn't carry.
///
/// Dev builds only: a number set with [`dev_vouches::set`] replaces this
/// (ADR 0066); release builds don't have it.
pub fn recovery_friends_needed(chosen: usize) -> usize {
    #[cfg(feature = "dev")]
    if let Some(n) = dev_vouches::needed() {
        return n;
    }
    let majority = chosen / 2 + 1;
    if majority > MIN_RECOVERY_FRIENDS {
        majority
    } else {
        MIN_RECOVERY_FRIENDS
    }
}

/// The fewest recovery friends a person can choose and a key change needs:
/// [`MIN_RECOVERY_FRIENDS`], or in a dev build the number set with
/// [`dev_vouches::set`] (ADR 0066).
pub fn min_recovery_friends() -> usize {
    #[cfg(feature = "dev")]
    if let Some(n) = dev_vouches::needed() {
        return n;
    }
    MIN_RECOVERY_FRIENDS
}

/// Dev builds only (ADR 0066): fewer friends than the rules' 3 vouch for a
/// new phone, so Three Amigos recovery can be tried with one or two phones.
/// Every phone in a test must set the same number: a phone that didn't
/// refuses the move. Release builds never contain this.
#[cfg(feature = "dev")]
pub mod dev_vouches {
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEEDED: AtomicUsize = AtomicUsize::new(0);

    /// How many friends must vouch from now on: 1 to 3; anything else goes
    /// back to the rules (a majority of the chosen friends, at least 3).
    pub fn set(n: usize) {
        let n = if (1..super::MIN_RECOVERY_FRIENDS).contains(&n) {
            n
        } else {
            0
        };
        NEEDED.store(n, Ordering::Relaxed);
    }

    /// The number set, if fewer than the rules need.
    pub fn needed() -> Option<usize> {
        match NEEDED.load(Ordering::Relaxed) {
            0 => None,
            n => Some(n),
        }
    }
}

/// Version 3 ends the 24-word `Authority::RecoveryKey` path (ADR 0069, part 7):
/// its variant number stays reserved so that version 1 and 2 logs still
/// replay exactly, but a version 3 record that uses it is refused.
fn check_recovery_key_ended(
    version: ProtocolVersion,
    authority: &Authority,
) -> Result<(), RecordError> {
    if version >= ProtocolVersion(3) && matches!(authority, Authority::RecoveryKey(_)) {
        return Err(RecordError::Malformed(
            "the 24-word recovery path ended in version 3 (ADR 0069)",
        ));
    }
    Ok(())
}

/// Who vouches for a key change. The record proves these keys signed; the
/// rules check they have that power for this key (the recovery key is the
/// one registered for it, the friends are enough of its chosen friends, the
/// parent has a guardian link to it).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Authority {
    /// The key itself (its owner still has the phone).
    Device,
    /// The owner's recovery key (printed QR / 24 words).
    RecoveryKey(PublicKey),
    /// At least [`MIN_RECOVERY_FRIENDS`] recovery friends (the rules ask for
    /// [`recovery_friends_needed`] of the chosen ones), listed in
    /// strictly increasing order (so each appears once, and the list has one
    /// encoding). Takes effect after [`SOCIAL_RECOVERY_DELAY_SECS`].
    Friends(Vec<PublicKey>),
    /// A parent of a supervised child.
    Parent(PublicKey),
    /// The recovery key `R` of the key's cert, signing a move made with the
    /// words and K friends' phones (ADR 0069). Takes effect after
    /// [`SOCIAL_RECOVERY_DELAY_SECS`], like `Friends`, and the old key can
    /// cancel it. Protocol version 3.
    Words(PublicKey),
}

impl Authority {
    /// The keys whose signatures the record must carry, in order.
    /// `subject` is the key being rotated or revoked.
    fn signers(&self, subject: PublicKey) -> Vec<PublicKey> {
        match self {
            Authority::Device => vec![subject],
            Authority::RecoveryKey(k) | Authority::Parent(k) | Authority::Words(k) => vec![*k],
            Authority::Friends(ks) => ks.clone(),
        }
    }

    /// How long after signing the change takes effect.
    pub fn delay_secs(&self) -> u64 {
        match self {
            Authority::Friends(_) | Authority::Words(_) => SOCIAL_RECOVERY_DELAY_SECS,
            _ => 0,
        }
    }

    /// Shape rules that don't need context. `involved` are the keys the
    /// record is about; an authority can't be one of them (except `Device`).
    fn check_shape(&self, involved: &[PublicKey]) -> Result<(), RecordError> {
        let outsiders = match self {
            Authority::Device => return Ok(()),
            Authority::RecoveryKey(k) | Authority::Parent(k) | Authority::Words(k) => {
                std::slice::from_ref(k)
            }
            Authority::Friends(ks) => {
                if ks.len() < min_recovery_friends() {
                    return Err(RecordError::Malformed("too few recovery friends"));
                }
                if !ks.windows(2).all(|w| w[0] < w[1]) {
                    return Err(RecordError::Malformed(
                        "recovery friends must be sorted and distinct",
                    ));
                }
                ks.as_slice()
            }
        };
        if outsiders.iter().any(|k| involved.contains(k)) {
            return Err(RecordError::Malformed("an authority vouches for itself"));
        }
        Ok(())
    }
}

/// Checks `sigs` are, in order, `signers`' signatures over `bytes`.
fn check_sigs(signers: &[PublicKey], sigs: &[Signature], bytes: &[u8]) -> Result<(), RecordError> {
    if signers.len() != sigs.len() {
        return Err(RecordError::Malformed("wrong number of signatures"));
    }
    for (k, s) in signers.iter().zip(sigs) {
        if !firl_crypto::is_valid(k, bytes, s) {
            return Err(RecordError::BadSignature);
        }
    }
    Ok(())
}

/// Signs `bytes` with each of `signers` in order.
fn sign_all<E>(
    signers: &[PublicKey],
    bytes: &[u8],
    mut sign_as: impl FnMut(PublicKey, &[u8]) -> Result<Signature, E>,
) -> Result<Vec<Signature>, E> {
    signers.iter().map(|k| sign_as(*k, bytes)).collect()
}

/// "`old` is replaced by `new`", vouched for by `authority`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RotationBody {
    /// Protocol version (signed).
    pub version: ProtocolVersion,
    /// The key being replaced; it is revoked by the same record.
    pub old: PublicKey,
    /// The new phone's key. It takes over the old key's contacts and groups.
    pub new: PublicKey,
    /// When it was signed (unix seconds).
    pub created_at: u64,
    /// Who vouches for the move.
    pub authority: Authority,
}

impl RotationBody {
    /// The bytes every signer (authority and new key) signs.
    pub fn signing_bytes(&self) -> Vec<u8> {
        signing_bytes(Domain::KeyRotation, self.version, self)
    }
}

/// A signed key rotation (a new phone, after recovery).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyRotation {
    /// What was signed.
    pub body: RotationBody,
    /// The authority's signatures, in the order of its keys.
    pub authority_sigs: Vec<Signature>,
    /// The new key's signature: proves the new phone holds that key.
    pub new_key_sig: Signature,
}

impl KeyRotation {
    /// Signs a rotation. `sign_as(key, bytes)` signs with the named key: the
    /// authority's keys, then the new key.
    pub fn sign<E>(
        body: RotationBody,
        mut sign_as: impl FnMut(PublicKey, &[u8]) -> Result<Signature, E>,
    ) -> Result<Self, E> {
        let bytes = body.signing_bytes();
        let authority_sigs = sign_all(&body.authority.signers(body.old), &bytes, &mut sign_as)?;
        let new_key_sig = sign_as(body.new, &bytes)?;
        Ok(KeyRotation {
            body,
            authority_sigs,
            new_key_sig,
        })
    }

    /// Version supported, shape valid (the new key is a real, different
    /// key; the authority isn't one of them; enough distinct friends), and
    /// every signature valid.
    pub fn verify(&self) -> Result<(), RecordError> {
        let b = &self.body;
        b.version.check().map_err(RecordError::Version)?;
        check_recovery_key_ended(b.version, &b.authority)?;
        if b.old == b.new {
            return Err(RecordError::Malformed("old and new key are the same"));
        }
        if firl_crypto::parse_public_key(b.new.as_bytes()) != Ok(b.new) {
            return Err(RecordError::Malformed("new key is not a valid P-256 key"));
        }
        b.authority.check_shape(&[b.old, b.new])?;
        let bytes = b.signing_bytes();
        check_sigs(&b.authority.signers(b.old), &self.authority_sigs, &bytes)?;
        if !firl_crypto::is_valid(&b.new, &bytes, &self.new_key_sig) {
            return Err(RecordError::BadSignature);
        }
        Ok(())
    }

    /// When the rotation takes effect: at once, or 48 h later for friends.
    pub fn effective_at(&self) -> u64 {
        self.body
            .created_at
            .saturating_add(self.body.authority.delay_secs())
    }

    /// Has it taken effect at time `t`?
    pub fn is_effective_at(&self, t: u64) -> bool {
        t >= self.effective_at()
    }
}

impl Record for KeyRotation {
    const KIND: RecordKind = RecordKind::KeyRotation;
    fn version(&self) -> ProtocolVersion {
        self.body.version
    }
}

/// "`key` is dead", vouched for by `authority`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RevocationBody {
    /// Protocol version (signed).
    pub version: ProtocolVersion,
    /// The key that must no longer be trusted.
    pub key: PublicKey,
    /// When it was signed (unix seconds).
    pub created_at: u64,
    /// Who vouches for it.
    pub authority: Authority,
}

impl RevocationBody {
    /// The bytes every authority signer signs.
    pub fn signing_bytes(&self) -> Vec<u8> {
        signing_bytes(Domain::KeyRevocation, self.version, self)
    }
}

/// A signed key revocation (stolen phone, deleted identity).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyRevocation {
    /// What was signed.
    pub body: RevocationBody,
    /// The authority's signatures, in the order of its keys.
    pub sigs: Vec<Signature>,
}

impl KeyRevocation {
    /// Signs a revocation; `sign_as(key, bytes)` signs with the named key.
    pub fn sign<E>(
        body: RevocationBody,
        mut sign_as: impl FnMut(PublicKey, &[u8]) -> Result<Signature, E>,
    ) -> Result<Self, E> {
        let bytes = body.signing_bytes();
        let sigs = sign_all(&body.authority.signers(body.key), &bytes, &mut sign_as)?;
        Ok(KeyRevocation { body, sigs })
    }

    /// Version supported, authority shape valid, every signature valid.
    pub fn verify(&self) -> Result<(), RecordError> {
        let b = &self.body;
        b.version.check().map_err(RecordError::Version)?;
        check_recovery_key_ended(b.version, &b.authority)?;
        b.authority.check_shape(&[b.key])?;
        check_sigs(&b.authority.signers(b.key), &self.sigs, &b.signing_bytes())
    }

    /// When the revocation takes effect: at once, or 48 h later for friends.
    pub fn effective_at(&self) -> u64 {
        self.body
            .created_at
            .saturating_add(self.body.authority.delay_secs())
    }

    /// Has it taken effect at time `t`?
    pub fn is_effective_at(&self, t: u64) -> bool {
        t >= self.effective_at()
    }
}

impl Record for KeyRevocation {
    const KIND: RecordKind = RecordKind::KeyRevocation;
    fn version(&self) -> ProtocolVersion {
        self.body.version
    }
}
