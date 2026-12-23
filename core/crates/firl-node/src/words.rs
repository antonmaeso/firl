//! Recovery with words and friends (ADR 0069), the state this phone keeps.
//!
//! Two roles, kept apart:
//! - **Owner** (the phone whose key is protected): one [`OwnerSetup`] while
//!   setting up. It holds the secret only as ciphertext sealed under the
//!   chip's HMAC over the slow hash of the words (`sealed`), so restarts and
//!   days between friends are fine and a stolen phone needs the words too.
//!   Friends enrolled so far are recorded by key and index.
//! - **Friend** (a phone chosen to hold a share): a [`WordsShareCopy`] per
//!   owner: the salt, its index and `share XOR mask`, and nothing else.
//!
//! The arithmetic is in `firl_crypto::words_protocol`; this module only holds
//! the state and says which step is next. Nothing here touches the network.
//! Serialised state is saved by `persist` (the `me` table, key `words`).

/// Whether a typed word is one of the 2,048 words (ADR 0069), for the entry screens.
pub use firl_crypto::words::is_word;
pub use firl_protocol::records::WordsPurpose;

use firl_protocol::records::{
    Authority, ExchangeKind, KeyRotation, OlderSetup, Packet, RecoveryBody, RecoveryCert,
    RotationBody, WordsShareCopy,
};

/// The enrolment backstop: 30 days (ADR 0069, proposed default).
pub const ENROLMENT_BACKSTOP_SECS: u64 = 30 * 24 * 60 * 60;
use firl_types::PublicKey;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A friend enrolled in the current setup.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct EnrolledFriend {
    /// The friend's identity key.
    pub id: PublicKey,
    /// The exchange this friend's share was made with (per friend, ADR 0069).
    #[serde(default = "default_exchange")]
    pub kind: ExchangeKind,
    /// The friend's Shamir index (1 to 5).
    pub index: u8,
}

/// The owner's setup: the words-protected secret and who holds a share.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct OwnerSetup {
    /// The public salt of the setup.
    pub salt: [u8; 16],
    /// How many words the account uses (3 to 10).
    pub word_count: u8,
    /// How many friends hold a share (N, 3 to 5 in release).
    pub friends_chosen: u8,
    /// How many friends are needed (K, ADR 0050).
    pub friends_needed: u8,
    /// `nonce ‖ ciphertext ‖ tag` of the secret set, sealed under the chip key.
    pub sealed: Vec<u8>,
    /// Friends enrolled so far, in index order.
    pub enrolled: Vec<EnrolledFriend>,
    /// Unix seconds when enrolment ends on its own (the 30-day backstop).
    pub ends_at: u64,
    /// R = s·G (public; the RecoveryCert names it once enrolment finishes).
    pub recovery_key: PublicKey,
    /// Enrolment is over: the secret was erased (ADR 0069 step 5).
    pub finished: bool,
    /// The owner's words cert, signed during setup by the device key and by
    /// s (R's signature). Copied to each friend at enrolment; never published
    /// to ordinary contacts before K friends are in (ADR 0069).
    pub cert: Option<RecoveryCert>,
}

impl OwnerSetup {
    /// Enrolment is still open: the secret is still kept.
    pub fn enrolling(&self) -> bool {
        !self.finished
    }

    /// The next friend index to enrol, if there is room.
    pub fn next_index(&self) -> Option<u8> {
        if !self.enrolling() || self.enrolled.len() >= usize::from(self.friends_chosen) {
            return None;
        }
        Some(self.enrolled.len() as u8 + 1)
    }

    /// Records an enrolled friend. Refused if the friend is already in, the
    /// index isn't the next one, or the setup is closed.
    pub fn record(
        &mut self,
        friend: PublicKey,
        index: u8,
        kind: ExchangeKind,
    ) -> Result<(), WordsRefusal> {
        if self.next_index() != Some(index) {
            return Err(WordsRefusal::Closed);
        }
        if self.enrolled.iter().any(|f| f.id == friend) {
            return Err(WordsRefusal::AlreadyEnrolled);
        }
        self.enrolled.push(EnrolledFriend {
            id: friend,
            kind,
            index,
        });
        Ok(())
    }

    /// Recovery works: enough friends are enrolled.
    pub fn recoverable(&self) -> bool {
        self.enrolled.len() >= usize::from(self.friends_needed)
    }

    /// Ends enrolment: the sealed secret is erased from the phone.
    pub fn finish(&mut self) {
        self.finished = true;
        self.sealed.clear();
    }
}

/// Why a words step was refused. Carries no secret.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WordsRefusal {
    /// Enrolment is finished or the friend count is reached.
    Closed,
    /// This friend is already enrolled in the setup.
    AlreadyEnrolled,
}

/// How long a friend's request waits for its person's unlock before it is
/// dropped (requests are safe to repeat, so the owner asks again).
pub(crate) const REQUEST_LIFE_SECS: u64 = 10 * 60;

/// A chip operation the node is waiting for (the app runs it, then reports).
#[derive(Clone, Debug)]
pub(crate) enum KeyWait {
    /// Sealing a new setup: the chip HMAC over the slow hash of the words.
    Seal {
        /// The setup being made, without its sealed secret yet.
        setup: Box<OwnerSetup>,
        /// The secret set's bytes, to seal.
        secret: Vec<u8>,
        /// The Argon2id output the chip HMACs.
        hmac_input: Vec<u8>,
    },
    /// Saving the recovery under way: the chip HMAC seals its progress.
    Save,
    /// Resuming a recovery: the chip HMAC opens its saved progress.
    Open,
    /// Checking typed words against this setup: the chip HMAC opens the
    /// sealed secret, and only the answer is kept (in memory, no log).
    Check {
        /// The Argon2id output the chip HMACs.
        hmac_input: Vec<u8>,
    },
    /// Adding a friend: the chip HMAC, to open the sealed secret.
    Enrol {
        /// The friend being added.
        friend: PublicKey,
        /// The exchange for this friend (ADR 0069).
        kind: ExchangeKind,
        /// Their index.
        index: u8,
        /// The canonical words.
        words: Vec<u8>,
        /// The Argon2id output the chip HMACs.
        hmac_input: Vec<u8>,
    },
}

/// The one enrolment under way on this owner's phone, in memory only.
pub(crate) struct EnrolRun {
    /// The friend asked.
    pub friend: PublicKey,
    /// Their index.
    pub index: u8,
    /// The canonical words (kept only while the enrolment runs).
    pub words: Vec<u8>,
    /// The exchange (from the setup).
    pub kind: ExchangeKind,
    /// ECDH: the blinding and the point sent.
    pub blinding: Option<firl_crypto::words_protocol::Blinding>,
    /// RSA: the friend's key and this ask's blinding, once the key came.
    pub rsa: Option<RsaEnrolRun>,
    /// The friend's share, computed from the opened secret (32 bytes).
    pub share: [u8; 32],
    /// The friend's answer came and the copy was sent.
    pub answered: bool,
    /// The public salt of the setup.
    pub salt: [u8; 16],
}

/// The RSA side of an enrolment round: the friend's key, the blinding, and
/// the message `m` sent (ADR 0069).
pub(crate) struct RsaEnrolRun {
    /// The friend's public key for this owner, checked by `rsa_exchange`.
    pub key: firl_crypto::rsa_exchange::FriendKey,
    /// The blinding `r` for this ask (fresh per ask).
    pub blinding: firl_crypto::rsa_exchange::Blinding,
    /// `m = h * r^e mod n`, the message sent.
    pub m: [u8; 256],
}

/// The exchange of a friend when none is stored (before RSA existed).
fn default_exchange() -> ExchangeKind {
    ExchangeKind::Ecdh
}

/// Whether this build accepts `kind` (ADR 0069). A release build on Android
/// accepts RSA only, so a friend can't force the other kind; dev builds accept
/// both.
pub(crate) fn kind_allowed(kind: ExchangeKind) -> bool {
    cfg!(feature = "dev") || kind == ExchangeKind::Rsa
}

/// Why a friend's RSA key was refused for lack of attestation.
const NOT_ATTESTED: &str = "the friend's key isn't attested";
/// A friend on Android older than 11 can't be a recovery friend: the owner
/// should choose another friend (ADR 0069).
#[cfg(feature = "host")]
const TOO_OLD: &str = "this friend's phone is too old to be a recovery friend (Android 11 or later): choose another friend";

impl crate::node::Node {
    /// Owner side: the friend's RSA key must be attested before anything is
    /// blinded with it (ADR 0069). Dev builds skip the check, as for identity
    /// keys; every other build runs [`attest_friend_key`].
    pub(crate) fn check_friend_attestation(
        &self,
        owner: PublicKey,
        friend: PublicKey,
        salt: &[u8],
        n: &[u8],
        attestation: &[u8],
        now: u64,
    ) -> Result<(), NodeError> {
        if cfg!(feature = "dev") {
            return Ok(());
        }
        #[cfg(feature = "host")]
        let policy = self.words_rt.attest.as_ref();
        #[cfg(not(feature = "host"))]
        let policy: Option<&()> = None;
        attest_friend_key(policy, owner, friend, salt, n, attestation, now)
    }

    /// Sets the policy that checks friends' RSA keys (the app's own, ADR 0069).
    #[cfg(feature = "host")]
    pub fn words_set_attestation(&mut self, policy: firl_attest::Policy) {
        self.words_rt.attest = Some(policy);
    }
}

/// Checks that `attestation` proves the RSA key `n` is a decryption key in
/// the friend's hardware, made for this friend, this owner and this salt (ADR
/// 0069). Without a policy, or without the `host` feature, every key is
/// refused. Nothing is blinded with `n` until this passes.
#[cfg(feature = "host")]
pub(crate) fn attest_friend_key(
    policy: Option<&firl_attest::Policy>,
    owner: PublicKey,
    friend: PublicKey,
    salt: &[u8],
    n: &[u8],
    attestation: &[u8],
    now: u64,
) -> Result<(), NodeError> {
    let policy = policy.ok_or(NodeError::Recovery(NOT_ATTESTED))?;
    let challenge =
        firl_crypto::rsa_exchange::key_challenge(friend.as_bytes(), owner.as_bytes(), salt);
    firl_attest::verify_rsa_decrypt(
        policy,
        n,
        u64::from(firl_crypto::rsa_exchange::RSA_E),
        &challenge,
        attestation,
        now,
    )
    .map(|_| ())
    .map_err(attestation_error)
}

/// What the owner tells the person about a friend's key that fails its check.
/// A phone older than Android 11 gets its own message, so the owner can
/// choose another friend (ADR 0069).
#[cfg(feature = "host")]
fn attestation_error(refusal: firl_attest::Refusal) -> NodeError {
    match refusal {
        firl_attest::Refusal::OsTooOld => NodeError::Recovery(TOO_OLD),
        _ => NodeError::Recovery(NOT_ATTESTED),
    }
}

#[cfg(all(test, feature = "host"))]
mod attestation_error_tests {
    use super::*;

    /// A too-old friend gets the too-old error, and every other refusal the
    /// generic one. Either way the key is refused before anything is blinded
    /// or sent (the check runs first in each caller).
    #[test]
    fn a_too_old_phone_gets_its_own_error() {
        assert!(matches!(
            attestation_error(firl_attest::Refusal::OsTooOld),
            NodeError::Recovery(TOO_OLD)
        ));
        assert!(matches!(
            attestation_error(firl_attest::Refusal::Missing),
            NodeError::Recovery(NOT_ATTESTED)
        ));
        assert!(TOO_OLD.contains("Android 11"));
    }
}

/// Without the `host` feature there is no attestation check: every key is
/// refused.
#[cfg(not(feature = "host"))]
pub(crate) fn attest_friend_key(
    _policy: Option<&()>,
    _owner: PublicKey,
    _friend: PublicKey,
    _salt: &[u8],
    _n: &[u8],
    _attestation: &[u8],
    _now: u64,
) -> Result<(), NodeError> {
    Err(NodeError::Recovery(NOT_ATTESTED))
}

/// A friend's request waiting for this phone's unlock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FriendOp {
    /// Who asked.
    pub from: PublicKey,
    /// The owner the share belongs to.
    pub owner: PublicKey,
    /// Setting up or recovering.
    pub purpose: firl_protocol::records::WordsPurpose,
    /// The blinded point, as asked (`r * P`, or `m` for RSA).
    pub point: Vec<u8>,
    /// The exchange asked for.
    pub kind: ExchangeKind,
    /// The setup the ask is for (K222): which copy and key answer it.
    pub salt: [u8; 16],
    /// When the request arrived.
    pub since: u64,
}

/// In memory only (not saved): what is in progress, and answers to repeat.
#[derive(Default)]
pub(crate) struct WordsRuntime {
    /// The answer of the last typed-words check, until it is taken. In
    /// memory only: never saved, never logged.
    pub check_result: Option<bool>,
    /// How friends' RSA keys are checked (ADR 0069): the app's own policy,
    /// set when the node opens. Without one, a release build refuses every
    /// friend's key.
    #[cfg(feature = "host")]
    pub attest: Option<firl_attest::Policy>,
    /// Chip operations waiting for the app, by operation id.
    pub waits: BTreeMap<String, KeyWait>,
    /// The enrolment under way, if any.
    pub enrol: Option<EnrolRun>,
    /// Friend requests waiting for this phone's unlock, by request id.
    pub friend_ops: BTreeMap<String, FriendOp>,
    /// Answers already given, by (asker, point), repeated on the next ask.
    pub answers: BTreeMap<(PublicKey, Vec<u8>), Packet>,
    /// The exchange each friend's share uses, from its hold answer (per friend).
    /// Friend side: keys the app must make for enrolments (ADR 0069), by id.
    pub makes: BTreeMap<String, MakeRequest>,
    /// Until when the friend's help screen is open (a recovery is only
    /// answered then). Unix seconds; 0 when closed.
    pub help_until: u64,
    /// The one owner the help screen is for (the friend picks it). Nothing
    /// is answered for any other owner.
    pub help_owner: Option<PublicKey>,
    /// What the friends said about the recovery (new phone), by friend. Each
    /// is unproven: they must all agree before a recovery starts.
    pub hold_facts: BTreeMap<PublicKey, HoldFacts>,
    /// The previous setup each friend still keeps for the overlap (K222), as
    /// the friend named it in its hold answer. Unproven, like `hold_facts`.
    pub hold_older: BTreeMap<PublicKey, HoldFacts>,
    /// The recovery under way on this (new) phone, if any.
    pub recover: Option<RecoverRun>,
    /// Why the saved recovery couldn't be opened the last time it was tried.
    /// The chip answers in the background, so the screens read it here.
    pub saved_problem: Option<SavedProblem>,
}

/// Why a saved recovery can't go on. It stays saved until the person starts
/// again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SavedProblem {
    /// An older version of firl saved it, in another format.
    OlderVersion,
    /// It doesn't open or decode, for example because this phone's key is new.
    Damaged,
}

/// What a friend said it holds for an owner (ADR 0069, recovery). Unproven
/// until the cert checks and the other friends agree. Two facts are the same
/// setup when the owner, salt, K, R and cert match: the exchange is each
/// friend's own (friends in one setup may use different exchanges, K222).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HoldFacts {
    /// The old key whose account is recovered.
    pub owner: PublicKey,
    /// The exchange the friend's copy of this setup uses (K222).
    pub kind: ExchangeKind,
    /// The setup's public salt.
    pub salt: [u8; 16],
    /// Friends needed (K).
    pub needed: u8,
    /// R = s·G.
    pub recovery_key: PublicKey,
    /// The owner's signed words cert, verified before the facts are kept.
    pub cert: RecoveryCert,
}

impl PartialEq for HoldFacts {
    fn eq(&self, other: &Self) -> bool {
        self.owner == other.owner
            && self.salt == other.salt
            && self.needed == other.needed
            && self.recovery_key == other.recovery_key
            && self.cert == other.cert
    }
}

impl Eq for HoldFacts {}

/// The most setups a recovery tracks at once: the newest and one older
/// (K222). Setups are told apart by their recovery key, which the owner's
/// signed cert names.
pub const MAX_SETUPS: usize = 2;

/// One setup a recovery tracks (K222): its facts, and per friend the
/// blinding (or RSA ask) and the share found. Pieces are never combined
/// across setups. In memory only, except the share found, which is sealed.
pub(crate) struct SetupRun {
    /// The facts this setup is about (owner, exchange, salt, K, R, cert).
    pub facts: HoldFacts,
    /// The blinding of each ask not yet answered, by friend (ECDH).
    pub blindings: BTreeMap<PublicKey, firl_crypto::words_protocol::Blinding>,
    /// RSA: per friend, the key, the blinding and the message of the ask pending.
    pub rsa: BTreeMap<PublicKey, RsaRecoverAsk>,
    /// The shares found so far, by friend: (Shamir index, share bytes).
    pub found: BTreeMap<PublicKey, (u8, [u8; 32])>,
}

/// A recovery under way on a new phone (ADR 0069, recovery mode).
pub(crate) struct RecoverRun {
    /// The canonical words typed in (kept only while the recovery runs).
    pub words: Vec<u8>,
    /// The setups tracked: at most `MAX_SETUPS` recovery keys, and for each
    /// key, the variants friends named (kept apart, never combined).
    pub setups: Vec<SetupRun>,
    /// The setup each friend's pending ask is for, so its answer is read
    /// against the same facts.
    pub asking: BTreeMap<PublicKey, HoldFacts>,
}

/// One RSA ask of a recovery, pending: the friend's key, the blinding and the
/// message sent (ADR 0069).
pub(crate) struct RsaRecoverAsk {
    /// The friend's public key for the owner, checked before use.
    pub key: firl_crypto::rsa_exchange::FriendKey,
    /// The blinding for this ask.
    pub blinding: firl_crypto::rsa_exchange::Blinding,
    /// `m = h * r^e mod n`, the message sent.
    pub m: [u8; 256],
}

/// A recovery's progress, sealed under the chip key (ADR 0069): it survives
/// a restart, and needs the words and the chip to open.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct RecoverSealed {
    /// `nonce ‖ ciphertext ‖ tag` of the saved progress, which holds the
    /// words. The chip key is unlocked by the person (not by the words), so
    /// a restart resumes with an unlock, not by retyping (ADR 0069).
    pub sealed: Vec<u8>,
}

/// The chip input that keys the saved recovery: the chip's HMAC over this
/// label, which needs the person's unlock.
pub(crate) const RECOVER_KEY_INPUT: &[u8] = b"firl/recovery-progress/v1";

/// What a sealed recovery holds, before it is sealed.
#[derive(Serialize, Deserialize)]
struct RecoverSaved {
    words: Vec<u8>,
    setups: Vec<SavedSetup>,
    holds: BTreeMap<PublicKey, HoldFacts>,
    older: BTreeMap<PublicKey, HoldFacts>,
}

/// The tag at the start of the sealed progress (K222). A saved recovery
/// without it was sealed by an older version of firl.
const SAVED_TAG: &[u8] = b"WRS1";

/// Shown for a saved recovery from an older version. It is not erased: the
/// person erases it by starting again.
const OLDER_FORMAT: &str = "This recovery was started in an older version of firl. Start it again.";

/// Shown for a saved recovery that is tagged but doesn't decode. It is not
/// erased: the person can start again.
const DAMAGED: &str = "The saved recovery is damaged. You can start it again.";

/// The plaintext to seal: the tag, then the progress.
fn seal_saved(saved: &RecoverSaved) -> Vec<u8> {
    let mut plain = SAVED_TAG.to_vec();
    plain.extend_from_slice(&firl_protocol::encode(saved));
    plain
}

/// Reads a sealed progress: an older version or damage is a clear error.
fn open_saved(plain: &[u8]) -> Result<RecoverSaved, NodeError> {
    let body = plain
        .strip_prefix(SAVED_TAG)
        .ok_or(NodeError::Recovery(OLDER_FORMAT))?;
    firl_protocol::decode_canonical(body).map_err(|_| NodeError::Recovery(DAMAGED))
}

/// One tracked setup as it is sealed: its facts and the shares found.
#[derive(Serialize, Deserialize)]
struct SavedSetup {
    facts: HoldFacts,
    found: BTreeMap<PublicKey, (u8, [u8; 32])>,
}

/// How far a recovery has got. Holds no secret.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WordsRecoveryProgress {
    /// Friends whose share has been unmasked so far ("N of K found").
    pub found: usize,
    /// Friends needed (K).
    pub needed: u8,
}

/// Where the owner's words-and-friends setup is (a query, holds no secret).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WordsProgress {
    /// Enrolment is over and the secret erased.
    pub finished: bool,
    /// Friends enrolled so far.
    pub enrolled: usize,
    /// Friends chosen (N).
    pub chosen: u8,
    /// Friends needed to recover (K).
    pub needed: u8,
    /// Secret words (W).
    pub words: u8,
    /// Enough friends are in for recovery (K).
    pub recoverable: bool,
}

/// Everything this phone keeps for words-and-friends recovery.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct WordsState {
    /// The owner's setup, if one is under way or finished (until erased).
    pub setup: Option<OwnerSetup>,
    /// Friend side: the share this phone holds for each owner.
    pub holds: BTreeMap<PublicKey, WordsShareCopy>,
    /// The new phone's recovery under way, sealed (none if not saved).
    pub recover: Option<RecoverSealed>,
    /// The new phone has started a recovery once (its first accepted start,
    /// made on a phone with no account). A later start, after a wrong-words
    /// cancel or a damaged save, is allowed even though friends met since are
    /// contacts (the app's "Start over", ant 23 Dec). Local only.
    #[serde(default)]
    pub recovery_started: bool,
    /// Friend side (RSA, ADR 0069): the RSA public key this phone made for
    /// each owner, with its attestation. Public; no secret is kept here.
    #[serde(default)]
    pub friend_keys: BTreeMap<PublicKey, FriendRsaKey>,
    /// Friend side: the key an owner's previous setup used, kept until the new
    /// setup's share is stored here (the coordinator's rule, ADR 0069).
    #[serde(default)]
    pub retired_keys: BTreeMap<PublicKey, FriendRsaKey>,
    /// Friend side: ids of keys the app must delete (retired keys, once the
    /// new setup's share is stored), until the app reports them deleted.
    #[serde(default)]
    pub to_delete: Vec<Vec<u8>>,
    /// Friend side (K222, ADR 0069 addendum): the share copy of an owner's
    /// previous setup, kept until `until` after the new setup's copy was
    /// stored here, with that setup's RSA key. So friends that still hold the
    /// old setup can answer a recovery during the overlap.
    #[serde(default)]
    pub overlap: BTreeMap<PublicKey, RetiredCopy>,
    /// The words move this phone signed at the end of a recovery, while its
    /// 48-hour wait runs (ADR 0069). Cleared when the wait is over.
    #[serde(default)]
    pub pending_move: Option<PendingMove>,
    /// The owner's setup before a replacement began. Kept until the new setup
    /// has K friends (its cert then takes over), so the old setup and its cert
    /// keep working while the new one is being enrolled. Cancelling the new
    /// setup puts it back.
    #[serde(default)]
    pub previous: Option<OwnerSetup>,
}

/// A words move this phone signed, waiting out its 48 hours.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingMove {
    /// When the move was signed (Unix seconds).
    pub created_at: u64,
    /// The old key the move takes away.
    pub old: PublicKey,
    /// The recovery key R that signed it.
    pub recovery: PublicKey,
    /// The old phone cancelled it (ADR 0069, item 3).
    pub cancelled: bool,
}

/// A friend's RSA public key for one owner, with the attestation chain made
/// with it (ADR 0069, WordsKey).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct FriendRsaKey {
    /// The modulus, 256 big-endian bytes.
    pub n: Vec<u8>,
    /// The attestation chain made with the key.
    pub attestation: Vec<u8>,
    /// The setup's salt the key was made for (empty if it wasn't made for one).
    #[serde(default)]
    pub salt: Vec<u8>,
    /// The key's opaque id (`rsa_exchange::key_id`); empty if not made for a setup.
    #[serde(default)]
    pub key_id: Vec<u8>,
}

/// A key the app must make for an enrolment (ADR 0069): the challenge it is
/// made with, and who asked. In memory only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MakeRequest {
    /// The owner whose setup it is for.
    pub owner: PublicKey,
    /// The setup's salt.
    pub salt: Vec<u8>,
}

/// How long a friend keeps the previous setup's copy after the owner's new
/// setup is stored here (K222): the overlap the owner's old setup gets too.
pub const OVERLAP_SECS: u64 = 48 * 60 * 60;

/// A previous setup's share copy, kept for the overlap (K222), with the RSA
/// key made for that setup (empty when the setup had none).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct RetiredCopy {
    /// The copy as it was held.
    pub copy: WordsShareCopy,
    /// When the copy and its key are erased (unix seconds).
    pub until: u64,
    /// The RSA key made for that setup, deleted with the copy.
    #[serde(default)]
    pub key: Option<FriendRsaKey>,
}

impl WordsState {
    /// Stores a friend's share for `owner`, replacing an older copy (a new
    /// setup by the owner replaces the old one). The older copy is kept for
    /// the overlap (K222), unless it is the same setup, with its RSA key.
    pub fn hold(
        &mut self,
        owner: PublicKey,
        copy: WordsShareCopy,
        now: u64,
        retired: Option<FriendRsaKey>,
    ) {
        if let Some(old) = self.holds.get(&owner).cloned() {
            if old.salt != copy.salt {
                self.overlap.insert(
                    owner,
                    RetiredCopy {
                        copy: old,
                        until: now.saturating_add(OVERLAP_SECS),
                        key: retired,
                    },
                );
            }
        }
        // The same setup as the kept copy: that copy is no longer needed.
        if self
            .overlap
            .get(&owner)
            .is_some_and(|p| p.copy.salt == copy.salt)
        {
            self.overlap.remove(&owner);
        }
        self.holds.insert(owner, copy);
    }

    /// Erases the previous copies whose overlap is over, and returns the
    /// RSA keys of those (for the caller to delete).
    pub fn expire(&mut self, now: u64) -> Vec<FriendRsaKey> {
        let gone: Vec<PublicKey> = self
            .overlap
            .iter()
            .filter(|(_, p)| now >= p.until)
            .map(|(o, _)| *o)
            .collect();
        gone.iter()
            .filter_map(|o| self.overlap.remove(o))
            .filter_map(|p| p.key)
            .collect()
    }

    /// The share held for `owner`, if any.
    pub fn held_for(&self, owner: &PublicKey) -> Option<&WordsShareCopy> {
        self.holds.get(owner)
    }

    /// The copy this phone holds for `owner` and setup `salt` (K222): the
    /// newest one, or the previous one while its overlap lasts (`now` before
    /// its erase time). Anything else is `None`.
    pub fn copy_for(
        &self,
        owner: &PublicKey,
        salt: &[u8; 16],
        now: u64,
    ) -> Option<&WordsShareCopy> {
        if let Some(c) = self.holds.get(owner).filter(|c| &c.salt == salt) {
            return Some(c);
        }
        self.overlap
            .get(owner)
            .filter(|p| now < p.until && &p.copy.salt == salt)
            .map(|p| &p.copy)
    }

    /// The RSA key made for setup `salt` of `owner` (K222), with the same
    /// rules as [`WordsState::copy_for`]. `None` if the setup has no key.
    pub fn key_for(&self, owner: &PublicKey, salt: &[u8; 16], now: u64) -> Option<&FriendRsaKey> {
        if self.holds.get(owner).is_some_and(|c| &c.salt == salt) {
            return self.friend_keys.get(owner);
        }
        self.overlap
            .get(owner)
            .filter(|p| now < p.until && &p.copy.salt == salt)
            .and_then(|p| p.key.as_ref())
    }
}

impl crate::node::Node {
    /// Friend side: stores the RSA key this phone made for `owner`, after
    /// checking the modulus (2048 bits, odd, e = 65537). Replaces an older key
    /// for the same owner. Refused keys are not stored.
    pub fn words_store_friend_key(
        &mut self,
        owner: PublicKey,
        n: Vec<u8>,
        attestation: Vec<u8>,
    ) -> Result<(), NodeError> {
        firl_crypto::rsa_exchange::friend_key(&n, firl_crypto::rsa_exchange::RSA_E)
            .map_err(|_| NodeError::Recovery(REFUSED_POINT))?;
        self.words.friend_keys.insert(
            owner,
            FriendRsaKey {
                n,
                attestation,
                salt: Vec::new(),
                key_id: Vec::new(),
            },
        );
        self.commit(Changes {
            words: true,
            ..Changes::default()
        })
    }

    /// Friend side: the answer to a [`Packet::WordsKeyAsk`]. Enrolment is
    /// only for a contact who is the owner; recovery only while the help
    /// screen is open for a share this phone holds, as for a blinded ask.
    /// Recovery asks are only answered in a meeting (handle() refuses them).
    pub fn words_on_key_ask(
        &mut self,
        from: PublicKey,
        purpose: WordsPurpose,
        owner: PublicKey,
        salt: &[u8],
        now: u64,
    ) -> Packet {
        if purpose == WordsPurpose::Enrol {
            // Enrolment: only the owner, who is a contact, and a 16-byte salt.
            // The key must be made for this setup's salt: a stored key for
            // another setup is not answered; the app makes a new one first.
            if owner != from || !self.contacts.contains_key(&from) || salt.len() != 16 {
                return Packet::Refused;
            }
            if let Some(key) = self.words.friend_keys.get(&owner) {
                if key.salt == salt {
                    return Packet::WordsKey {
                        n: key.n.clone(),
                        attestation: key.attestation.clone(),
                    };
                }
            }
            let id = hex_id(&key_challenge_for(self.id(), owner, salt));
            self.words_rt.makes.insert(
                id,
                MakeRequest {
                    owner,
                    salt: salt.to_vec(),
                },
            );
            return Packet::WordsPending;
        }
        // Recovery: the key of the named setup (K222), only while the help
        // screen is open and a copy of that setup is held (newest or kept).
        let (allowed, key) = match purpose {
            WordsPurpose::Enrol => (false, self.words.friend_keys.get(&owner)),
            WordsPurpose::Recover => {
                let setup = <[u8; 16]>::try_from(salt).ok();
                let open =
                    self.words_rt.help_until >= now && self.words_rt.help_owner == Some(owner);
                match setup {
                    Some(s) if open && self.words.copy_for(&owner, &s, now).is_some() => {
                        (true, self.words.key_for(&owner, &s, now))
                    }
                    _ => (false, None),
                }
            }
        };
        match key {
            Some(key) if allowed => Packet::WordsKey {
                n: key.n.clone(),
                attestation: key.attestation.clone(),
            },
            _ => Packet::Refused,
        }
    }
}

use crate::driver::Driver;
use crate::identity::random_bytes;
use crate::node::{Node, NodeError};
use crate::persist::Changes;
use firl_crypto::words::{self, canonical_words, open_secret, seal_secret, secret_key, slow_hash};
use firl_crypto::words_protocol::{
    check_point, owner_blind, owner_finish_enrol, recovery_public_key, SecretSet,
};
use firl_protocol::records::recovery_friends_needed;

/// Friends chosen in release builds (ADR 0069).
pub const FRIENDS_CHOSEN: std::ops::RangeInclusive<u8> = 3..=5;

/// Whether a setup may choose this many friends (ADR 0069, ADR 0066): 3 to 5
/// in every build; 1 to 5 in dev builds only, where one or two friends
/// recover with K = the same number. Release builds refuse fewer than three.
pub fn friends_chosen_allowed(n: u8) -> bool {
    if cfg!(feature = "dev") {
        (1..=5).contains(&n)
    } else {
        FRIENDS_CHOSEN.contains(&n)
    }
}

/// Why a friend's answer or request was refused, as a note for the caller.
const REFUSED_POINT: &str = "the point doesn't check out";

/// The ECDH answer (32 bytes) from a friend's reply. Any other kind, or a
/// length that isn't 32, is refused.
fn ecdh_answer(kind: ExchangeKind, answer: &[u8]) -> Result<[u8; 32], NodeError> {
    if kind != ExchangeKind::Ecdh {
        return Err(NodeError::Recovery(REFUSED_POINT));
    }
    answer
        .try_into()
        .map_err(|_| NodeError::Recovery(REFUSED_POINT))
}

fn op_id() -> String {
    let b: [u8; 16] = random_bytes();
    b.iter().map(|x| format!("{x:02x}")).collect()
}

impl Node {
    /// Where the owner's setup is: `None` if there is none.
    pub fn words_progress(&self) -> Option<WordsProgress> {
        self.words.setup.as_ref().map(|s| WordsProgress {
            finished: s.finished,
            enrolled: s.enrolled.len(),
            chosen: s.friends_chosen,
            needed: s.friends_needed,
            words: s.word_count,
            recoverable: s.recoverable(),
        })
    }

    /// Is an earlier setup being replaced that recovery still works with?
    /// [`Node::words_cancel_setup`] goes back to it. Also true before the new
    /// setup is sealed, when [`Node::words_progress`] has nothing to show yet.
    pub fn words_replacing(&self) -> bool {
        self.words
            .previous
            .as_ref()
            .is_some_and(OwnerSetup::recoverable)
    }

    /// Whether this phone holds a friend's share for `owner`.
    pub fn words_holds(&self, owner: &PublicKey) -> bool {
        self.words.held_for(owner).is_some()
    }

    /// Begins a setup (ADR 0069 step 1): `word_count` secret words are made
    /// and returned for the person to write down; the secret is sealed once
    /// the chip has answered [`Node::words_key_done`]. Refused if friends are
    /// already enrolled under the last setup (a new setup then needs that
    /// setup finished or erased first).
    pub fn words_begin_setup(
        &mut self,
        friends_chosen: u8,
        word_count: u8,
        now: u64,
    ) -> Result<Vec<String>, NodeError> {
        if !friends_chosen_allowed(friends_chosen) {
            return Err(NodeError::Recovery("friends must be 3 to 5"));
        }
        if !(words::MIN_WORDS..=words::MAX_WORDS).contains(&usize::from(word_count)) {
            return Err(NodeError::Recovery("words must be 3 to 10"));
        }
        // A replacement is a new setup (ant, 2026-12-22). The old setup stays
        // in `previous` until the new one has K friends, so it keeps working.
        if let Some(old) = self.words.setup.take() {
            if self.words.previous.is_none() {
                self.words.previous = Some(old);
            }
        }
        let entropy: [u8; 16] = random_bytes();
        let words_list = words::words_from_entropy(&entropy, usize::from(word_count))
            .map_err(|_| NodeError::Recovery("could not make the words"))?;
        let word_bytes = canonical_words(&words_list)
            .map_err(|_| NodeError::Recovery("could not make the words"))?;
        let salt: [u8; 16] = random_bytes();
        // Dev builds with one or two friends: K is the number of friends (ADR 0066).
        let k = if cfg!(feature = "dev") && friends_chosen < 3 {
            usize::from(friends_chosen)
        } else {
            recovery_friends_needed(usize::from(friends_chosen))
        };
        let k = usize::from(
            u8::try_from(k).map_err(|_| NodeError::Recovery("friends must be 3 to 5"))?,
        );
        let mut draws = Vec::with_capacity(k);
        for _ in 0..k {
            loop {
                let d: [u8; 32] = random_bytes();
                if words::scalar_from_random(&d).is_some() {
                    draws.push(d);
                    break;
                }
            }
        }
        let set = SecretSet::from_random(&draws, k)
            .ok_or(NodeError::Recovery("could not make the secret"))?;
        let recovery_key = recovery_public_key(&set.s);
        // The owner's words cert: the device key and s sign it now, while s
        // is in memory. If either signing fails nothing is kept.
        let body = RecoveryBody {
            version: firl_protocol::ProtocolVersion::CURRENT,
            key: self.id(),
            recovery: Some(recovery_key),
            friends: Vec::new(),
            created_at: now,
        };
        let identity = self.identity.clone();
        let cert = RecoveryCert::sign(
            body,
            |b| identity.sign(b).map_err(NodeError::Sign),
            |b| {
                firl_crypto::words_protocol::sign_with_secret(&set.s, b)
                    .ok_or(NodeError::Recovery("could not sign the cert"))
            },
        )?;
        let hmac_input = slow_hash(&word_bytes, &salt)
            .map_err(|_| NodeError::Recovery("the slow hash failed"))?
            .to_vec();
        let setup = OwnerSetup {
            salt,
            word_count,
            friends_chosen,
            friends_needed: k as u8,
            sealed: Vec::new(),
            enrolled: Vec::new(),
            ends_at: now + ENROLMENT_BACKSTOP_SECS,
            recovery_key,
            finished: false,
            cert: Some(cert),
        };
        let id = op_id();
        self.words_rt.waits.insert(
            id,
            KeyWait::Seal {
                setup: Box::new(setup),
                secret: set.encode().to_vec(),
                hmac_input,
            },
        );
        // Until the seal is done, nothing is kept but the waiting operation.
        self.words.setup = None;
        Ok(words_list)
    }

    /// The chip operations to run, as (operation id, Argon2id output to HMAC).
    pub fn words_key_waits(&self) -> Vec<(String, Vec<u8>)> {
        self.words_rt
            .waits
            .iter()
            .map(|(id, w)| match w {
                KeyWait::Seal { hmac_input, .. }
                | KeyWait::Enrol { hmac_input, .. }
                | KeyWait::Check { hmac_input } => (id.clone(), hmac_input.clone()),
                KeyWait::Save | KeyWait::Open => (id.clone(), RECOVER_KEY_INPUT.to_vec()),
            })
            .collect()
    }

    /// The attestation challenge this phone's friend key for `owner` and `salt`
    /// is made with (ADR 0069). A query: no I/O.
    pub fn words_key_challenge(&self, owner: PublicKey, salt: &[u8]) -> [u8; 32] {
        key_challenge_for(self.id(), owner, salt)
    }

    /// Friend side: the keys the app must make now, for enrolments asked of
    /// this phone (ADR 0069). Each comes with the challenge to make it with.
    pub fn words_key_makes(&self) -> Vec<(String, [u8; 32], [u8; 32])> {
        self.words_rt
            .makes
            .iter()
            .map(|(id, m)| {
                let challenge = key_challenge_for(self.id(), m.owner, &m.salt);
                let key_id = firl_crypto::rsa_exchange::key_id(&challenge);
                (id.clone(), challenge, key_id)
            })
            .collect()
    }

    /// Queues a key id for deletion (empty ids are not keys made for a setup).
    /// Friend side: the salt of the share copy this phone holds for `owner`.
    pub fn words_holds_salt(&self, owner: &PublicKey) -> Option<Vec<u8>> {
        self.words.holds.get(owner).map(|c| c.salt.to_vec())
    }

    /// Friend side (K222): the salt of the previous setup's copy this phone
    /// still keeps for `owner`, if any, and when it is erased.
    pub fn words_overlap(&self, owner: &PublicKey) -> Option<(Vec<u8>, u64)> {
        self.words
            .overlap
            .get(owner)
            .map(|p| (p.copy.salt.to_vec(), p.until))
    }

    /// Erases the previous setups' copies whose overlap is over (K222). Runs
    /// on each stored copy; a query for tests and the app's step can call it too.
    pub fn words_expire_overlap(&mut self, now: u64) {
        self.expire_overlap(now);
    }

    /// Erases the previous setups' copies whose overlap is over (K222), and
    /// queues their RSA keys for deletion.
    pub(crate) fn expire_overlap(&mut self, now: u64) {
        for key in self.words.expire(now) {
            self.queue_delete(key.key_id);
        }
    }

    fn queue_delete(&mut self, key_id: Vec<u8>) {
        if !key_id.is_empty() && !self.words.to_delete.contains(&key_id) {
            self.words.to_delete.push(key_id);
        }
    }

    /// The opaque id of the friend key this phone holds for `owner` (ADR 0069).
    pub fn words_owner_key_id(&self, owner: PublicKey) -> Option<Vec<u8>> {
        self.words.friend_keys.get(&owner).map(|k| k.key_id.clone())
    }

    /// Friend side: ids of keys the app must delete now (ADR 0069). Each is
    /// deleted with `DeleteRsa` and reported with [`Node::words_key_deleted`].
    pub fn words_keys_to_delete(&self) -> Vec<Vec<u8>> {
        self.words.to_delete.clone()
    }

    /// Friend side: the app deleted the key with this id.
    pub fn words_key_deleted(&mut self, key_id: &[u8]) -> Result<(), NodeError> {
        self.words.to_delete.retain(|k| k != key_id);
        self.commit(Changes {
            words: true,
            ..Changes::default()
        })
    }

    /// Friend side: the app made the key for request `id`, with its attestation.
    /// The new key replaces the old one; the old one is kept until the new
    /// setup's share is stored here. A refused key is not stored.
    pub fn words_key_made(
        &mut self,
        id: &str,
        n: Vec<u8>,
        attestation: Vec<u8>,
    ) -> Result<(), NodeError> {
        let Some(make) = self.words_rt.makes.get(id).cloned() else {
            return Err(NodeError::Recovery("no key is being made for that"));
        };
        firl_crypto::rsa_exchange::friend_key(&n, firl_crypto::rsa_exchange::RSA_E)
            .map_err(|_| NodeError::Recovery(REFUSED_POINT))?;
        let challenge = key_challenge_for(self.id(), make.owner, &make.salt);
        let key_id = firl_crypto::rsa_exchange::key_id(&challenge).to_vec();
        self.words_rt.makes.remove(id);
        if let Some(old) = self.words.friend_keys.remove(&make.owner) {
            // An older retired key is superseded: the app deletes it now.
            if let Some(stale) = self.words.retired_keys.insert(make.owner, old) {
                self.queue_delete(stale.key_id);
            }
        }
        self.words.friend_keys.insert(
            make.owner,
            FriendRsaKey {
                n,
                attestation,
                salt: make.salt,
                key_id,
            },
        );
        self.commit(Changes {
            words: true,
            ..Changes::default()
        })
    }

    /// Owner side: ends enrolment early, with at least K friends enrolled
    /// (ADR 0069 step 5). Erases the sealed secret from this phone. Friends
    /// are also added until `friends_chosen`, when it ends by itself.
    pub fn words_end_enrolment(&mut self) -> Result<(), NodeError> {
        let setup = self
            .words
            .setup
            .as_mut()
            .ok_or(NodeError::Recovery("no setup"))?;
        if setup.finished {
            return Ok(());
        }
        if !setup.recoverable() {
            return Err(NodeError::Recovery(
                "recovery needs this many friends enrolled first",
            ));
        }
        setup.finish();
        self.publish_words_cert();
        self.commit(Changes {
            words: true,
            recovery: true,
            cert_owed: true,
            ..Changes::default()
        })
    }

    /// The owner's words cert becomes its recovery cert, and goes to every
    /// contact, as soon as K friends are enrolled (ADR 0069), even while
    /// enrolment is still open. Later friends don't change the cert. A new
    /// setup's cert replaces the old one here, and contacts apply it after
    /// their 48 hours (the cert-update rule); until then the old one works.
    fn publish_words_cert(&mut self) {
        let Some(setup) = self.words.setup.as_ref() else {
            return;
        };
        if !setup.recoverable() {
            return;
        }
        let Some(cert) = setup.cert.clone() else {
            return;
        };
        if self
            .my_recovery
            .as_ref()
            .is_some_and(|c| c.body.recovery == cert.body.recovery)
        {
            return;
        }
        self.my_recovery = Some(cert);
        self.cert_owed = self.contacts.keys().copied().collect();
        // The new setup has taken over: the old one is no longer needed here.
        self.words.previous = None;
    }

    /// Cancels a replacement setup that hasn't reached K friends: the new
    /// setup is dropped and the previous one (and its cert) is put back as it
    /// was. Refused when there is no previous setup to return to.
    pub fn words_cancel_setup(&mut self) -> Result<(), NodeError> {
        let Some(previous) = self.words.previous.take() else {
            return Err(NodeError::Recovery("no earlier setup to go back to"));
        };
        // A seal still in progress for the new setup must not land later.
        self.words_rt
            .waits
            .retain(|_, w| !matches!(w, KeyWait::Seal { .. }));
        self.words.setup = Some(previous);
        self.commit(Changes {
            words: true,
            ..Changes::default()
        })
    }

    /// Friend side: the app couldn't make the key for request `id` (declined,
    /// or the key failed). The owner asks again later.
    pub fn words_key_make_failed(&mut self, id: &str) {
        self.words_rt.makes.remove(id);
    }

    /// The chip's HMAC for a waiting operation: seals the new setup, or opens
    /// the sealed secret for an enrolment and starts the blinded exchange.
    pub fn words_key_done(&mut self, id: &str, hmac: &[u8]) -> Result<(), NodeError> {
        let Ok(hmac) = <[u8; 32]>::try_from(hmac) else {
            return Err(NodeError::Recovery(
                "the chip's answer has the wrong length",
            ));
        };
        let Some(wait) = self.words_rt.waits.remove(id) else {
            return Err(NodeError::Recovery("no such operation"));
        };
        let key = secret_key(&hmac);
        match wait {
            KeyWait::Save => {
                let run = self
                    .words_rt
                    .recover
                    .as_ref()
                    .ok_or(NodeError::Recovery("no recovery under way"))?;
                let saved = RecoverSaved {
                    words: run.words.clone(),
                    setups: run
                        .setups
                        .iter()
                        .map(|s| SavedSetup {
                            facts: s.facts.clone(),
                            found: s.found.clone(),
                        })
                        .collect(),
                    holds: self.words_rt.hold_facts.clone(),
                    older: self.words_rt.hold_older.clone(),
                };
                let plain = seal_saved(&saved);
                let nonce: [u8; 12] = random_bytes();
                let sealed = seal_secret(&key, &nonce, &plain)
                    .map_err(|_| NodeError::Recovery("could not seal the recovery"))?;
                self.words.recover = Some(RecoverSealed { sealed });
                self.commit(Changes {
                    words: true,
                    ..Changes::default()
                })
            }
            KeyWait::Open => {
                let sealed = self
                    .words
                    .recover
                    .clone()
                    .ok_or(NodeError::Recovery("no saved recovery"))?;
                let opened = open_secret(&key, &sealed.sealed)
                    .ok_or(NodeError::Recovery("the words don't open this recovery"))
                    .and_then(|plain| open_saved(&plain));
                self.words_rt.saved_problem = opened.as_ref().err().map(|e| match e {
                    NodeError::Recovery(OLDER_FORMAT) => SavedProblem::OlderVersion,
                    _ => SavedProblem::Damaged,
                });
                let saved = opened?;
                self.words_rt.hold_facts = saved.holds;
                self.words_rt.hold_older = saved.older;
                self.words_rt.recover = Some(RecoverRun {
                    words: saved.words,
                    setups: saved
                        .setups
                        .into_iter()
                        .map(|s| SetupRun {
                            facts: s.facts,
                            blindings: BTreeMap::new(),
                            rsa: BTreeMap::new(),
                            found: s.found,
                        })
                        .collect(),
                    asking: BTreeMap::new(),
                });
                Ok(())
            }
            KeyWait::Seal {
                mut setup, secret, ..
            } => {
                let nonce: [u8; 12] = random_bytes();
                setup.sealed = seal_secret(&key, &nonce, &secret)
                    .map_err(|_| NodeError::Recovery("could not seal the secret"))?;
                self.words.setup = Some(*setup);
                self.commit(Changes {
                    words: true,
                    ..Changes::default()
                })
            }
            KeyWait::Check { .. } => {
                let fits = self
                    .words
                    .setup
                    .as_ref()
                    .is_some_and(|setup| open_secret(&key, &setup.sealed).is_some());
                self.words_rt.check_result = Some(fits);
                Ok(())
            }
            KeyWait::Enrol {
                friend,
                kind,
                index,
                words: word_bytes,
                ..
            } => {
                let setup = self
                    .words
                    .setup
                    .as_ref()
                    .ok_or(NodeError::Recovery("no setup"))?;
                let plain = open_secret(&key, &setup.sealed)
                    .ok_or(NodeError::Recovery("the words don't open this setup"))?;
                let set = SecretSet::decode(&plain, usize::from(setup.friends_needed))
                    .ok_or(NodeError::Recovery("the secret is damaged"))?;
                let salt = setup.salt;
                let (_, share) = set.share(index);
                let share = firl_crypto::words::share_bytes(&share);
                let blinding = match kind {
                    ExchangeKind::Ecdh => Some(loop {
                        let r: [u8; 32] = random_bytes();
                        if let Some(b) = owner_blind(&word_bytes, &salt, &r) {
                            break b;
                        }
                    }),
                    // RSA waits for the friend's key first (WordsKeyAsk).
                    ExchangeKind::Rsa => None,
                };
                self.words_rt.enrol = Some(EnrolRun {
                    friend,
                    index,
                    words: word_bytes,
                    kind,
                    blinding,
                    rsa: None,
                    share,
                    answered: false,
                    salt,
                });
                Ok(())
            }
        }
    }

    /// Enrols a friend with the RSA exchange (the Android exchange, ADR 0069).
    pub fn words_enrol_rsa(
        &mut self,
        friend: PublicKey,
        words_list: &[String],
    ) -> Result<String, NodeError> {
        self.words_enrol(friend, words_list, ExchangeKind::Rsa)
    }

    /// Starts enrolling `friend` with the words typed in (ADR 0069 step 3).
    /// Returns the chip operation id to run; the blinded exchange starts once
    /// [`Node::words_key_done`] has the HMAC. One enrolment runs at a time.
    pub fn words_enrol(
        &mut self,
        friend: PublicKey,
        words_list: &[String],
        kind: ExchangeKind,
    ) -> Result<String, NodeError> {
        if !kind_allowed(kind) {
            return Err(NodeError::Recovery("this build doesn't use that exchange"));
        }
        if !self.contacts.contains_key(&friend) {
            return Err(NodeError::NotAContact);
        }
        if self.words_rt.enrol.is_some()
            || self
                .words_rt
                .waits
                .values()
                .any(|w| matches!(w, KeyWait::Enrol { .. }))
        {
            return Err(NodeError::Recovery("an enrolment is already under way"));
        }
        let setup = self
            .words
            .setup
            .as_ref()
            .ok_or(NodeError::Recovery("no setup"))?;
        let index = setup
            .next_index()
            .ok_or(NodeError::Recovery("enrolment is closed"))?;
        if setup.enrolled.iter().any(|f| f.id == friend) {
            return Err(NodeError::Recovery("already enrolled"));
        }
        if words_list.len() != usize::from(setup.word_count) {
            return Err(NodeError::Recovery("wrong number of words"));
        }
        let word_bytes = canonical_words(words_list)
            .map_err(|_| NodeError::Recovery("not the words of this setup"))?;
        let hmac_input = slow_hash(&word_bytes, &setup.salt)
            .map_err(|_| NodeError::Recovery("the slow hash failed"))?
            .to_vec();
        let id = op_id();
        self.words_rt.waits.insert(
            id.clone(),
            KeyWait::Enrol {
                friend,
                kind,
                index,
                words: word_bytes.to_vec(),
                hmac_input,
            },
        );
        Ok(id)
    }

    /// Owner: whether this phone has a setup of its own (for the check).
    pub fn words_has_setup(&self) -> bool {
        self.words.setup.is_some()
    }

    /// Owner: starts checking typed words against this phone's setup. Checks
    /// the count and the word list; the chip's answer comes back through
    /// [`Node::words_check_result`]. Nothing is sent and nothing is saved.
    pub fn words_check_begin(&mut self, words_list: &[String]) -> Result<String, NodeError> {
        let setup = self
            .words
            .setup
            .as_ref()
            .ok_or(NodeError::Recovery("no setup"))?;
        if words_list.len() != usize::from(setup.word_count) {
            return Err(NodeError::Recovery("wrong number of words"));
        }
        let word_bytes = canonical_words(words_list)
            .map_err(|_| NodeError::Recovery("not the words of this setup"))?;
        let hmac_input = slow_hash(&word_bytes, &setup.salt)
            .map_err(|_| NodeError::Recovery("the slow hash failed"))?
            .to_vec();
        let id = op_id();
        self.words_rt
            .waits
            .insert(id.clone(), KeyWait::Check { hmac_input });
        Ok(id)
    }

    /// Owner: the answer of the last check, if the chip ran. Taking it clears
    /// any check still waiting, so nothing is left behind. `None` if the
    /// chip hasn't answered (the person hasn't unlocked).
    pub fn words_check_result(&mut self) -> Option<bool> {
        let result = self.words_rt.check_result.take()?;
        self.words_check_cancel();
        Some(result)
    }

    /// Owner: drops any typed-words check still waiting for the chip.
    pub fn words_check_cancel(&mut self) {
        self.words_rt
            .waits
            .retain(|_, w| !matches!(w, KeyWait::Check { .. }));
    }

    /// Recovery: asks the chip to seal the recovery under way (its progress,
    /// the words included). Returns the chip operation to run.
    pub fn words_recovery_save_wait(&mut self) -> Result<String, NodeError> {
        if self.words_rt.recover.is_none() {
            return Err(NodeError::Recovery("no recovery under way"));
        }
        let id = op_id();
        self.words_rt.waits.insert(id.clone(), KeyWait::Save);
        Ok(id)
    }

    /// Recovery: asks the chip to open the saved recovery (after a restart).
    /// The person unlocks; the words are not typed again. Returns the chip
    /// operation to run.
    pub fn words_recovery_resume_wait(&mut self) -> Result<String, NodeError> {
        if self.words.recover.is_none() {
            return Err(NodeError::Recovery("no saved recovery"));
        }
        self.words_rt.saved_problem = None;
        let id = op_id();
        self.words_rt.waits.insert(id.clone(), KeyWait::Open);
        Ok(id)
    }

    /// The asks to send now: the enrolment's blinded point to its friend.
    /// The friend's RSA key for an RSA enrolment: checked (modulus and
    /// attestation) before anything is blinded with it. Refusals leave the
    /// enrolment as it was.
    pub fn words_on_key(
        &mut self,
        from: PublicKey,
        n: Vec<u8>,
        attestation: Vec<u8>,
        now: u64,
    ) -> Result<(), NodeError> {
        let salt = {
            let Some(run) = self.words_rt.enrol.as_ref() else {
                return Err(NodeError::Recovery("no enrolment under way"));
            };
            if run.friend != from
                || run.answered
                || run.kind != ExchangeKind::Rsa
                || run.rsa.is_some()
            {
                return Err(NodeError::Recovery("the key isn't expected"));
            }
            run.salt
        };
        let key = firl_crypto::rsa_exchange::friend_key(&n, firl_crypto::rsa_exchange::RSA_E)
            .map_err(|_| NodeError::Recovery(REFUSED_POINT))?;
        let owner = self.id();
        self.check_friend_attestation(owner, from, &salt, &n, &attestation, now)?;
        let random: [u8; 64] = random_bytes();
        let blinding = firl_crypto::rsa_exchange::blinding(&random, &key)
            .map_err(|_| NodeError::Recovery(REFUSED_POINT))?;
        let Some(run) = self.words_rt.enrol.as_mut() else {
            return Err(NodeError::Recovery("no enrolment under way"));
        };
        let m = firl_crypto::rsa_exchange::blind(&run.words, &run.salt, &key, &blinding)
            .map_err(|_| NodeError::Recovery(REFUSED_POINT))?;
        run.rsa = Some(RsaEnrolRun { key, blinding, m });
        Ok(())
    }

    /// The enrolment's next request: the key (RSA) or the blinded ask.
    pub fn words_asks(&self) -> Vec<(PublicKey, Packet)> {
        let Some(run) = &self.words_rt.enrol else {
            return Vec::new();
        };
        if run.answered {
            return Vec::new();
        }
        let packet = match (run.kind, &run.blinding, &run.rsa) {
            (ExchangeKind::Ecdh, Some(blinding), _) => Packet::WordsAsk {
                purpose: WordsPurpose::Enrol,
                owner: self.id(),
                kind: ExchangeKind::Ecdh,
                point: blinding.point.to_vec(),
                salt: run.salt,
            },
            (ExchangeKind::Rsa, _, None) => Packet::WordsKeyAsk {
                purpose: WordsPurpose::Enrol,
                owner: self.id(),
                salt: run.salt.to_vec(),
            },
            (ExchangeKind::Rsa, _, Some(rsa)) => Packet::WordsAsk {
                purpose: WordsPurpose::Enrol,
                owner: self.id(),
                kind: ExchangeKind::Rsa,
                point: rsa.m.to_vec(),
                salt: run.salt,
            },
            _ => return Vec::new(),
        };
        vec![(run.friend, packet)]
    }

    /// A friend's answer to the enrolment ask. `Pending` means ask again
    /// later. With the answer, returns the copy to send (`WordsStore`).
    pub fn words_on_answer(
        &mut self,
        from: PublicKey,
        answer: Packet,
    ) -> Result<Option<(PublicKey, Packet)>, NodeError> {
        let Some((needed, recovery_key, cert)) = self
            .words
            .setup
            .as_ref()
            .map(|s| (s.friends_needed, s.recovery_key, s.cert.clone()))
        else {
            return Ok(None);
        };
        let Some(run) = self.words_rt.enrol.as_mut() else {
            return Ok(None);
        };
        if run.friend != from || run.answered {
            return Ok(None);
        }
        match answer {
            Packet::WordsPending => Ok(None),
            Packet::WordsAnswer {
                kind: ExchangeKind::Rsa,
                answer,
                ..
            } => {
                let y: [u8; 256] = answer
                    .as_slice()
                    .try_into()
                    .map_err(|_| NodeError::Recovery(REFUSED_POINT))?;
                let rsa = run
                    .rsa
                    .as_ref()
                    .ok_or(NodeError::Recovery("no key for this friend"))?;
                let x = firl_crypto::rsa_exchange::unblind(&rsa.key, &rsa.m, &y, &rsa.blinding)
                    .map_err(|_| NodeError::Recovery(REFUSED_POINT))?;
                let mask = firl_crypto::rsa_exchange::mask_rsa(&run.words, &x, run.index);
                let masked = words::xor32(&mask, &run.share);
                run.answered = true;
                Ok(Some((
                    from,
                    Packet::WordsStore(WordsShareCopy {
                        salt: run.salt,
                        index: run.index,
                        masked,
                        needed,
                        kind: ExchangeKind::Rsa,
                        recovery_key,
                        cert,
                    }),
                )))
            }
            Packet::WordsAnswer { kind, answer, .. } => {
                let x = ecdh_answer(kind, &answer)?;
                let blinding = run
                    .blinding
                    .as_ref()
                    .ok_or(NodeError::Recovery("no blinding for this friend"))?;
                let share = firl_crypto::words::share_from_bytes(&run.share)
                    .ok_or(NodeError::Recovery("the share is damaged"))?;
                let masked = match owner_finish_enrol(&run.words, blinding, &x, run.index, &share) {
                    Ok(m) => m,
                    Err(_) => {
                        self.words_rt.enrol = None;
                        return Err(NodeError::Recovery(REFUSED_POINT));
                    }
                };
                run.answered = true;
                Ok(Some((
                    from,
                    Packet::WordsStore(WordsShareCopy {
                        salt: run.salt,
                        index: run.index,
                        masked,
                        needed,
                        kind: ExchangeKind::Ecdh,
                        recovery_key,
                        cert,
                    }),
                )))
            }
            _ => Err(NodeError::Recovery("the friend refused")),
        }
    }

    /// The friend stored its copy (`Ack`): the enrolment is recorded, and the
    /// secret is erased once the last friend is in (ADR 0069 step 5).
    pub fn words_on_stored(&mut self, from: PublicKey) -> Result<(), NodeError> {
        let Some(run) = self.words_rt.enrol.take() else {
            return Ok(());
        };
        if run.friend != from || !run.answered {
            self.words_rt.enrol = Some(run);
            return Ok(());
        }
        let setup = self
            .words
            .setup
            .as_mut()
            .ok_or(NodeError::Recovery("no setup"))?;
        setup
            .record(from, run.index, run.kind)
            .map_err(|_| NodeError::Recovery("could not record the friend"))?;
        if setup.next_index().is_none() {
            setup.finish();
        }
        self.publish_words_cert();
        self.commit(Changes {
            words: true,
            recovery: true,
            cert_owed: true,
            ..Changes::default()
        })
    }

    /// Friend side: an ask arrived. Returns the packet to send back.
    // The ask's fields come off the wire one by one (ADR 0069, K222 salt).
    #[allow(clippy::too_many_arguments)]
    pub fn words_on_ask(
        &mut self,
        from: PublicKey,
        purpose: WordsPurpose,
        owner: PublicKey,
        kind: ExchangeKind,
        point: Vec<u8>,
        salt: [u8; 16],
        now: u64,
    ) -> Result<Packet, NodeError> {
        // A point is checked for its exchange: ECDH a curve point; RSA a
        // message below the modulus of the setup it is asked for (ADR 0069,
        // K222): this friend's key for that setup, if it holds one.
        let rsa_key = match purpose {
            WordsPurpose::Enrol => self.words.friend_keys.get(&owner),
            WordsPurpose::Recover => self.words.key_for(&owner, &salt, now),
        };
        let point_ok = match kind {
            ExchangeKind::Ecdh => check_point(&point).is_ok(),
            ExchangeKind::Rsa => rsa_key.is_some_and(|k| {
                firl_crypto::rsa_exchange::friend_key(&k.n, firl_crypto::rsa_exchange::RSA_E)
                    .is_ok_and(|key| firl_crypto::rsa_exchange::check_message(&key, &point).is_ok())
            }),
        };
        if !point_ok {
            return Ok(Packet::Refused);
        }
        match purpose {
            WordsPurpose::Enrol => {
                // Only a contact who is the owner, and only for its own share.
                if owner != from || !self.contacts.contains_key(&from) {
                    return Ok(Packet::Refused);
                }
            }
            WordsPurpose::Recover => {
                // Only while the person has the help screen open (ADR 0069),
                // and only for a copy this phone holds for that setup (K222):
                // the newest, or the previous one within its 48 hours.
                if self.words_rt.help_until < now
                    || self.words_rt.help_owner != Some(owner)
                    || self.words.copy_for(&owner, &salt, now).is_none()
                {
                    return Ok(Packet::Refused);
                }
            }
        }
        self.words_rt
            .friend_ops
            .retain(|_, op| now.saturating_sub(op.since) < REQUEST_LIFE_SECS);
        if let Some(answer) = self.words_rt.answers.get(&(from, point.clone())) {
            return Ok(answer.clone());
        }
        if self
            .words_rt
            .friend_ops
            .values()
            .any(|op| op.from == from && op.point == point)
        {
            return Ok(Packet::WordsPending);
        }
        self.words_rt.friend_ops.insert(
            op_id(),
            FriendOp {
                from,
                owner,
                purpose,
                point,
                kind,
                salt,
                since: now,
            },
        );
        Ok(Packet::WordsPending)
    }

    /// Requests waiting for this phone's unlock: (request id, asker, purpose).
    pub fn words_friend_requests(&self) -> Vec<(String, PublicKey, WordsPurpose)> {
        self.words_rt
            .friend_ops
            .iter()
            .map(|(id, op)| (id.clone(), op.from, op.purpose))
            .collect()
    }

    /// The point to run the ECDH on, for a waiting request.
    pub fn words_agree_point(&self, id: &str) -> Option<Vec<u8>> {
        self.words_rt
            .friend_ops
            .get(id)
            .filter(|op| op.kind == ExchangeKind::Ecdh)
            .map(|op| op.point.clone())
    }

    /// For a waiting RSA request: the message `m` and this friend's modulus
    /// for the owner, which the chip decrypts with.
    pub fn words_rsa_request(&self, id: &str) -> Option<(Vec<u8>, Vec<u8>, Vec<u8>)> {
        let op = self.words_rt.friend_ops.get(id)?;
        if op.kind != ExchangeKind::Rsa {
            return None;
        }
        let key = match op.purpose {
            WordsPurpose::Enrol => self.words.friend_keys.get(&op.owner)?,
            WordsPurpose::Recover => self.words.key_for(&op.owner, &op.salt, op.since)?,
        };
        Some((op.point.clone(), key.n.clone(), key.key_id.clone()))
    }

    /// The RSA chip's answer `y = m^d mod n` for a waiting RSA request. The
    /// reply is kept for the asker's next ask, as for ECDH.
    pub fn words_rsa_done(&mut self, id: &str, y: [u8; 256]) -> Result<(), NodeError> {
        let Some(op) = self.words_rt.friend_ops.remove(id) else {
            return Err(NodeError::Recovery("no such request"));
        };
        if op.kind != ExchangeKind::Rsa {
            return Err(NodeError::Recovery("the request isn't an RSA one"));
        }
        let stored = match op.purpose {
            WordsPurpose::Recover => self.words.copy_for(&op.owner, &op.salt, op.since).cloned(),
            WordsPurpose::Enrol => None,
        };
        self.words_rt.answers.insert(
            (op.from, op.point),
            Packet::WordsAnswer {
                kind: ExchangeKind::Rsa,
                answer: y.to_vec(),
                stored,
            },
        );
        Ok(())
    }

    /// Friend side: the person declines request `id` (ADR 0069). The request
    /// is dropped, and the asker's next ask for the same point gets an
    /// explicit `Refused`, so the owner learns it at once and nothing is left
    /// waiting.
    pub fn words_decline_request(&mut self, id: &str) -> Result<(), NodeError> {
        let Some(op) = self.words_rt.friend_ops.remove(id) else {
            return Err(NodeError::Recovery("no such request"));
        };
        self.words_rt
            .answers
            .insert((op.from, op.point), Packet::Refused);
        Ok(())
    }

    /// The chip's answer `x(k * point)` for a request: the reply is kept, so
    /// the asker's next ask gets it.
    pub fn words_agree_done(&mut self, id: &str, x: [u8; 32]) -> Result<(), NodeError> {
        let Some(op) = self.words_rt.friend_ops.remove(id) else {
            return Err(NodeError::Recovery("no such request"));
        };
        if op.kind != ExchangeKind::Ecdh {
            return Err(NodeError::Recovery("the request isn't an ECDH one"));
        }
        let stored = match op.purpose {
            WordsPurpose::Recover => self.words.copy_for(&op.owner, &op.salt, op.since).cloned(),
            WordsPurpose::Enrol => None,
        };
        self.words_rt.answers.insert(
            (op.from, op.point),
            Packet::WordsAnswer {
                kind: ExchangeKind::Ecdh,
                answer: x.to_vec(),
                stored,
            },
        );
        Ok(())
    }

    /// Friend side: the owner's copy arrives. Kept, replacing an older one
    /// from the same owner.
    pub fn words_on_store(
        &mut self,
        from: PublicKey,
        copy: WordsShareCopy,
        now: u64,
    ) -> Result<Packet, NodeError> {
        if !self.contacts.contains_key(&from) || !(1..=5).contains(&copy.index) {
            return Ok(Packet::Refused);
        }
        // The new setup's share is stored. The previous setup's RSA key goes
        // with its copy after the overlap (K222). With no copy of the previous
        // setup kept, it goes at once, as before.
        let current = self.words.friend_keys.get(&from).map(|k| k.salt.clone());
        let new_setup = current.as_deref() == Some(&copy.salt[..]);
        let kept_old = self
            .words
            .holds
            .get(&from)
            .is_some_and(|old| old.salt != copy.salt);
        let retired = if new_setup {
            self.words.retired_keys.remove(&from)
        } else {
            None
        };
        if kept_old {
            self.words.hold(from, copy, now, retired);
        } else {
            if let Some(retired) = retired {
                self.queue_delete(retired.key_id);
            }
            self.words.hold(from, copy, now, None);
        }
        self.expire_overlap(now);
        self.commit(Changes {
            words: true,
            ..Changes::default()
        })?;
        Ok(Packet::Ack)
    }

    /// Opens the help screen for `owner` until `until` (unix seconds): a
    /// recovery is only answered for that owner, and only while it is open.
    pub fn words_open_help(&mut self, owner: PublicKey, until: u64) {
        self.words_rt.help_owner = Some(owner);
        self.words_rt.help_until = until;
    }

    /// Closes the help screen.
    pub fn words_close_help(&mut self) {
        self.words_rt.help_owner = None;
        self.words_rt.help_until = 0;
    }

    /// Friend side: a new phone asks what this phone holds for the owner the
    /// help screen picked. Refused (and no other owner named) unless the help
    /// screen is open and something is held for that owner.
    ///
    /// `salt` names the setup asked about (K222). `None` is the newest copy,
    /// and the answer also names the previous setup if its copy is still kept.
    /// `Some(s)` is the copy for setup `s`, while that copy is the newest or
    /// kept and its 48 hours have not passed. Anything else is refused.
    pub fn words_on_hold_ask(&self, from: PublicKey, salt: Option<[u8; 16]>, now: u64) -> Packet {
        if !self.contacts.contains_key(&from) || self.words_rt.help_until < now {
            return Packet::Refused;
        }
        let Some(owner) = self.words_rt.help_owner else {
            return Packet::Refused;
        };
        let newest = self.words.held_for(&owner);
        let kept = self
            .words
            .overlap
            .get(&owner)
            .filter(|p| now < p.until)
            .map(|p| &p.copy);
        let answer = |copy: &WordsShareCopy, older: Option<OlderSetup>| Packet::WordsHoldAnswer {
            owner,
            kind: copy.kind,
            salt: copy.salt,
            needed: copy.needed,
            recovery_key: copy.recovery_key,
            cert: copy.cert.clone(),
            older,
        };
        match salt {
            None => match newest {
                Some(copy) => {
                    let older = kept.map(|k| OlderSetup {
                        salt: k.salt,
                        needed: k.needed,
                        kind: k.kind,
                        recovery_key: k.recovery_key,
                        cert: k.cert.clone(),
                    });
                    answer(copy, older)
                }
                None => Packet::Refused,
            },
            Some(s) => match (newest.filter(|c| c.salt == s), kept.filter(|c| c.salt == s)) {
                (Some(copy), _) | (None, Some(copy)) => answer(copy, None),
                (None, None) => Packet::Refused,
            },
        }
    }
}

impl Node {
    /// The new phone: what a friend said it holds (the hold step, ADR 0069).
    /// Each answer is kept as an unproven fact, per friend. The first one
    /// that passes becomes the recovery's agreed facts; a later one that
    /// disagrees is refused and not kept (a friend with a different copy
    /// must be met again).
    pub fn words_on_hold_answer(
        &mut self,
        from: PublicKey,
        answer: Packet,
    ) -> Result<HoldFacts, NodeError> {
        let Packet::WordsHoldAnswer {
            owner,
            kind,
            salt,
            needed,
            recovery_key,
            cert,
            older,
        } = answer
        else {
            return Err(NodeError::Recovery(
                "the friend holds nothing for that owner",
            ));
        };
        // The cert must check, name this owner and R, and have no friends list.
        let cert = cert.ok_or(NodeError::Recovery("the friend sent no cert"))?;
        cert.verify()
            .map_err(|_| NodeError::Recovery("the friend's cert doesn't check"))?;
        if cert.body.key != owner
            || cert.body.recovery != Some(recovery_key)
            || !cert.body.friends.is_empty()
        {
            return Err(NodeError::Recovery(
                "the friend's cert names something else",
            ));
        }
        // K is 3 or more in release builds (ADR 0069); dev builds allow less.
        let floor = if cfg!(feature = "dev") { 1 } else { 3 };
        if !(floor..=5).contains(&needed) {
            return Err(NodeError::Recovery("the friend's K is out of range"));
        }
        if !kind_allowed(kind) {
            return Err(NodeError::Recovery("this build doesn't use that exchange"));
        }
        let facts = HoldFacts {
            owner,
            kind,
            salt,
            needed,
            recovery_key,
            cert,
        };
        // A friend whose facts differ from the others' is kept apart (K222):
        // it is its own setup, and its pieces are never combined with another's.
        // A setup that doesn't fit the tracked ones refuses this friend only.
        let older = older.and_then(|o| check_older(&o, owner, salt).ok());
        if let Some(run) = self.words_rt.recover.as_mut() {
            track(run, &facts)?;
            if let Some(old) = &older {
                let _ = track(run, old);
            }
        }
        self.words_rt.hold_facts.insert(from, facts.clone());
        self.words_rt.hold_older.remove(&from);
        if let Some(old) = older {
            self.words_rt.hold_older.insert(from, old);
        }
        Ok(facts)
    }

    /// The previous setup a friend keeps for the overlap, as it named it in
    /// its hold answer (K222). Unproven, like the newest facts.
    pub fn words_hold_older(&self, friend: &PublicKey) -> Option<&HoldFacts> {
        self.words_rt.hold_older.get(friend)
    }

    /// Does this phone have an account: a contact, a group, a chat waiting
    /// for its members, or a removed contact (ADR 0069, ant 22 Dec)?
    pub fn holds_account(&self) -> bool {
        !self.contacts.is_empty()
            || !self.groups.is_empty()
            || !self.waiting.is_empty()
            || !self.removed.is_empty()
    }

    /// Recovery mode (ADR 0069): starts recovering with the words typed in.
    /// The words come first; the facts (owner, salt, K, R) arrive at each
    /// meeting, and asks go only to friends whose facts agree. One recovery at
    /// a time.
    pub fn words_recovery_begin(&mut self, words_list: &[String]) -> Result<(), NodeError> {
        if self.words_rt.recover.is_some() {
            return Err(NodeError::Recovery("a recovery is already under way"));
        }
        // A recovery starts on a new phone or after an app reset (ant, 22 Dec):
        // a phone with an account keeps it. A recovery already under way (saved
        // before a restart) isn't refused, since its friends meet this phone.
        let started_before = self.words.recovery_started;
        if self.words.recover.is_none() && !started_before && self.holds_account() {
            return Err(NodeError::Recovery(
                "this phone already has contacts, chats or groups: a recovery starts on a new phone or after an app reset",
            ));
        }
        if !(words::MIN_WORDS..=words::MAX_WORDS).contains(&words_list.len()) {
            return Err(NodeError::Recovery("words must be 3 to 10"));
        }
        let words = canonical_words(words_list)
            .map_err(|_| NodeError::Recovery("could not read the words"))?;
        if !started_before {
            self.words.recovery_started = true;
            self.commit(Changes {
                words: true,
                ..Changes::default()
            })?;
        }
        // Starting again erases a saved recovery: it may be from an older
        // version, and the person chose to start over.
        self.words_rt.saved_problem = None;
        if self.words.recover.is_some() {
            self.words.recover = None;
            self.commit(Changes {
                words: true,
                ..Changes::default()
            })?;
        }
        let mut run = RecoverRun {
            words: words.to_vec(),
            setups: Vec::new(),
            asking: BTreeMap::new(),
        };
        // Facts that arrived before the words (friends met earlier) are tracked now.
        for facts in self
            .words_rt
            .hold_facts
            .values()
            .chain(self.words_rt.hold_older.values())
        {
            let _ = track(&mut run, facts);
        }
        self.words_rt.recover = Some(run);
        Ok(())
    }

    /// How far the recovery is ("N of K found"), or `None` if none runs. `K`
    /// is 0 until a friend's facts are in.
    pub fn words_recovery_progress(&self) -> Option<WordsRecoveryProgress> {
        self.words_rt.recover.as_ref().map(progress_of)
    }

    /// The ask to send `friend` for its share: a fresh blinding per ask, kept
    /// while the friend is pending. Only for a friend whose facts agree.
    pub fn words_recovery_ask(&mut self, friend: PublicKey) -> Result<Option<Packet>, NodeError> {
        let newest = self.words_rt.hold_facts.get(&friend).cloned();
        let older = self.words_rt.hold_older.get(&friend).cloned();
        let run = self
            .words_rt
            .recover
            .as_mut()
            .ok_or(NodeError::Recovery("no recovery under way"))?;
        // The friend's own facts for a setup, newest first.
        let mine = |s: &SetupRun| {
            newest
                .clone()
                .filter(|f| *f == s.facts)
                .or_else(|| older.clone().filter(|f| *f == s.facts))
        };
        let members = run.setups.iter().filter(|s| mine(s).is_some()).count();
        if members == 0 {
            return Err(NodeError::Recovery("this friend has not agreed the facts"));
        }
        // The first setup this friend is part of, whose share is not in yet.
        let Some(idx) = run
            .setups
            .iter()
            .position(|s| mine(s).is_some() && !s.found.contains_key(&friend))
        else {
            // Every setup this friend is part of has its share in already.
            return Ok(None);
        };
        let theirs = mine(&run.setups[idx]).ok_or(NodeError::Recovery("not a member"))?;
        let facts = run.setups[idx].facts.clone();
        run.asking.insert(friend, theirs.clone());
        if theirs.kind == ExchangeKind::Rsa {
            // RSA: the friend's key for this setup first (WordsKeyAsk), then the blinded ask.
            let setup = &run.setups[idx];
            return Ok(Some(match setup.rsa.get(&friend) {
                Some(ask) => Packet::WordsAsk {
                    purpose: WordsPurpose::Recover,
                    owner: facts.owner,
                    kind: ExchangeKind::Rsa,
                    point: ask.m.to_vec(),
                    salt: facts.salt,
                },
                None => Packet::WordsKeyAsk {
                    purpose: WordsPurpose::Recover,
                    owner: facts.owner,
                    salt: facts.salt.to_vec(),
                },
            }));
        }
        // Keep the blinding while the friend is pending, so a repeat ask asks
        // for the same point and gets the same answer.
        if !run.setups[idx].blindings.contains_key(&friend) {
            let blinding = loop {
                let r: [u8; 32] = random_bytes();
                if let Some(b) =
                    firl_crypto::words_protocol::owner_blind(&run.words, &facts.salt, &r)
                {
                    break b;
                }
            };
            run.setups[idx].blindings.insert(friend, blinding);
        }
        let point = run.setups[idx].blindings[&friend].point.to_vec();
        Ok(Some(Packet::WordsAsk {
            purpose: WordsPurpose::Recover,
            owner: facts.owner,
            kind: ExchangeKind::Ecdh,
            point,
            salt: facts.salt,
        }))
    }

    /// The friend's RSA key for a recovery, checked (modulus, then attestation)
    /// before anything is blinded with it. The friend must agree with the
    /// facts, and not be found already.
    pub fn words_recovery_on_key(
        &mut self,
        from: PublicKey,
        n: Vec<u8>,
        attestation: Vec<u8>,
        now: u64,
    ) -> Result<(), NodeError> {
        let facts = self
            .words_rt
            .recover
            .as_ref()
            .and_then(|r| r.asking.get(&from).cloned())
            .ok_or(NodeError::Recovery("this friend has not been asked"))?;
        let agreed_ok = facts.kind == ExchangeKind::Rsa
            && (self.words_rt.hold_facts.get(&from) == Some(&facts)
                || self.words_rt.hold_older.get(&from) == Some(&facts));
        if !agreed_ok {
            return Err(NodeError::Recovery("this friend has not agreed the facts"));
        }
        let key = firl_crypto::rsa_exchange::friend_key(&n, firl_crypto::rsa_exchange::RSA_E)
            .map_err(|_| NodeError::Recovery(REFUSED_POINT))?;
        self.check_friend_attestation(facts.owner, from, &facts.salt, &n, &attestation, now)?;
        let random: [u8; 64] = random_bytes();
        let blinding = firl_crypto::rsa_exchange::blinding(&random, &key)
            .map_err(|_| NodeError::Recovery(REFUSED_POINT))?;
        let run = self
            .words_rt
            .recover
            .as_mut()
            .ok_or(NodeError::Recovery("no recovery under way"))?;
        let idx = setup_index(run, &facts)?;
        let m = firl_crypto::rsa_exchange::blind(&run.words, &facts.salt, &key, &blinding)
            .map_err(|_| NodeError::Recovery(REFUSED_POINT))?;
        run.setups[idx]
            .rsa
            .insert(from, RsaRecoverAsk { key, blinding, m });
        Ok(())
    }

    /// A friend's answer to a recovery ask. `WordsPending` keeps the ask open;
    /// an answer with the friend's copy adds its share once unmasked. A copy
    /// that doesn't fit the agreed facts, or repeats an index, is refused.
    pub fn words_recovery_on_answer(
        &mut self,
        from: PublicKey,
        answer: Packet,
    ) -> Result<WordsRecoveryProgress, NodeError> {
        let run = self
            .words_rt
            .recover
            .as_mut()
            .ok_or(NodeError::Recovery("no recovery under way"))?;
        let facts = run
            .asking
            .get(&from)
            .cloned()
            .ok_or(NodeError::Recovery("this friend has not been asked"))?;
        let idx = setup_index(run, &facts)?;
        let setup = &mut run.setups[idx];
        let fits = |copy: &WordsShareCopy,
                    kind: ExchangeKind,
                    found: &BTreeMap<PublicKey, (u8, [u8; 32])>| {
            copy.kind == kind
                && copy.salt == facts.salt
                && copy.recovery_key == facts.recovery_key
                && copy.needed == facts.needed
                && (1..=5).contains(&copy.index)
                && !found.values().any(|(i, _)| *i == copy.index)
        };
        if facts.kind == ExchangeKind::Rsa {
            match answer {
                Packet::WordsPending => return Ok(progress_of(run)),
                Packet::WordsAnswer {
                    kind: ExchangeKind::Rsa,
                    answer,
                    stored,
                } => {
                    let ask = setup
                        .rsa
                        .remove(&from)
                        .ok_or(NodeError::Recovery("no RSA ask for this friend"))?;
                    let y: [u8; 256] = answer
                        .as_slice()
                        .try_into()
                        .map_err(|_| NodeError::Recovery(REFUSED_POINT))?;
                    let x = firl_crypto::rsa_exchange::unblind(&ask.key, &ask.m, &y, &ask.blinding)
                        .map_err(|_| NodeError::Recovery(REFUSED_POINT))?;
                    let copy = stored.ok_or(NodeError::Recovery("the friend holds no share"))?;
                    if !fits(&copy, ExchangeKind::Rsa, &setup.found) {
                        return Err(NodeError::Recovery("the friend's copy doesn't fit"));
                    }
                    let mask = firl_crypto::rsa_exchange::mask_rsa(&run.words, &x, copy.index);
                    let share = words::xor32(&copy.masked, &mask);
                    setup.found.insert(from, (copy.index, share));
                }
                _ => return Err(NodeError::Recovery("the friend refused")),
            }
            return Ok(progress_of(run));
        }
        let Some(blinding) = setup.blindings.remove(&from) else {
            return Ok(progress_of(run));
        };
        match answer {
            Packet::WordsPending => {
                setup.blindings.insert(from, blinding);
            }
            Packet::WordsAnswer {
                kind,
                answer,
                stored,
            } => {
                let x = ecdh_answer(kind, &answer)?;
                let Some(copy) = stored else {
                    return Err(NodeError::Recovery("the friend holds no share"));
                };
                if !fits(&copy, ExchangeKind::Ecdh, &setup.found) {
                    return Err(NodeError::Recovery("the friend's copy doesn't fit"));
                }
                let share = firl_crypto::words_protocol::owner_unmask(
                    &run.words,
                    &blinding,
                    &x,
                    copy.index,
                    &copy.masked,
                )
                .map_err(|_| NodeError::Recovery(REFUSED_POINT))?
                .ok_or(NodeError::Recovery(REFUSED_POINT))?;
                setup
                    .found
                    .insert(from, (copy.index, words::share_bytes(&share)));
            }
            _ => return Err(NodeError::Recovery("the friend refused")),
        }
        Ok(progress_of(run))
    }

    /// Finishes the recovery once K shares are in: rebuilds the secret and
    /// checks it against R. The recovery is erased either way (a wrong try
    /// needs new meetings, ADR 0069). Returns the secret's 32 bytes and the
    /// owner's words cert, for the signed move (not built yet).
    pub(crate) fn words_recovery_finish(&mut self) -> Result<([u8; 32], RecoveryCert), NodeError> {
        let run = self
            .words_rt
            .recover
            .take()
            .ok_or(NodeError::Recovery("no recovery under way"))?;
        self.words_rt.hold_facts.clear();
        self.words_rt.hold_older.clear();
        self.words.recover = None;
        self.commit(Changes {
            words: true,
            ..Changes::default()
        })?;
        if run.setups.is_empty() {
            return Err(NodeError::Recovery("no friend has said what it holds yet"));
        }
        // Each setup that has K shares is tried, newest first. Shares from
        // different setups are never combined.
        let mut order: Vec<&SetupRun> = run.setups.iter().collect();
        order.sort_by_key(|s| std::cmp::Reverse(s.facts.cert.body.created_at));
        let mut last = NodeError::Recovery("not enough friends yet");
        for setup in order {
            let needed = usize::from(setup.facts.needed);
            if setup.found.len() < needed {
                continue;
            }
            let mut shares = Vec::with_capacity(setup.found.len());
            for (index, bytes) in setup.found.values() {
                let share = words::share_from_bytes(bytes)
                    .ok_or(NodeError::Recovery("a share is damaged"))?;
                shares.push((*index, share));
            }
            match firl_crypto::words_protocol::rebuild_secret(
                &shares,
                needed,
                &setup.facts.recovery_key,
            ) {
                Some(s) => return Ok((words::share_bytes(&s), setup.facts.cert.clone())),
                None => last = NodeError::Recovery("the words or the friends' shares don't match"),
            }
        }
        Err(last)
    }

    /// Finishes the recovery and makes the signed move (ADR 0069): the
    /// words' R signs it (`Authority::Words`), and this phone's new key
    /// signs too. The move takes effect after 48 hours, and the
    /// old key's holders can cancel it until then. The move is kept in
    /// `my_moves` with the owner's words cert, and the secret is erased.
    pub fn words_recovery_move(&mut self, now: u64) -> Result<KeyRotation, NodeError> {
        let (s_bytes, cert) = self.words_recovery_finish()?;
        let old_key = cert.body.key;
        let s = words::share_from_bytes(&s_bytes)
            .ok_or(NodeError::Recovery("the secret is damaged"))?;
        let r = cert
            .body
            .recovery
            .ok_or(NodeError::Recovery("the cert names no recovery key"))?;
        let body = RotationBody {
            version: firl_protocol::ProtocolVersion::CURRENT,
            old: cert.body.key,
            new: self.id(),
            created_at: now,
            authority: Authority::Words(r),
        };
        let identity = self.identity.clone();
        let rotation = KeyRotation::sign(body, |key, bytes| {
            if key == r {
                firl_crypto::words_protocol::sign_with_secret(&s, bytes)
                    .ok_or(NodeError::Recovery("could not sign the move"))
            } else {
                // The new key signs as well, as for any move (recovery.rs).
                identity.sign(bytes).map_err(NodeError::Sign)
            }
        })?;
        rotation
            .verify()
            .map_err(|_| NodeError::Recovery("the move doesn't check"))?;
        self.my_moves.push(firl_protocol::records::CarriedMove {
            rotation: rotation.clone(),
            old_cert: Some(cert),
        });
        self.words.pending_move = Some(PendingMove {
            created_at: now,
            old: old_key,
            recovery: r,
            cancelled: false,
        });
        // The recovery is done: this phone is the recovered one now, with
        // contacts, so a later start is refused (the mark is for a start over).
        self.words.recovery_started = false;
        self.commit(Changes {
            recovery: true,
            words: true,
            ..Changes::default()
        })?;
        Ok(rotation)
    }

    /// The words move this phone signed, while its 48 hours run: when they end
    /// (Unix seconds), and whether the old phone cancelled it. `None` once the
    /// wait is over, or if no move was signed. A query.
    pub fn words_pending_move(&self, now: u64) -> Option<(u64, bool)> {
        let p = self.words.pending_move.as_ref()?;
        let ends = p
            .created_at
            .saturating_add(firl_protocol::records::SOCIAL_RECOVERY_DELAY_SECS);
        (now < ends).then_some((ends, p.cancelled))
    }

    /// The words-move slot this phone looks at for a cancel of its own
    /// pending move (ADR 0069). `None` when no move waits.
    pub fn pending_words_slot(&self) -> Option<firl_ports::Slot> {
        let p = self.words.pending_move.as_ref()?;
        Some(crate::directory::words_move_slot(&p.old, &p.recovery))
    }

    /// What was found in the pending move's words slot: when the old phone
    /// cancelled the move, it is marked cancelled (ADR 0069, item 3). Returns
    /// whether it is cancelled. A cancel is checked, not trusted by its slot.
    pub fn on_pending_words_found(
        &mut self,
        found: &[(firl_ports::Slot, Vec<Vec<u8>>)],
    ) -> Result<bool, NodeError> {
        let Some(p) = self.words.pending_move.clone() else {
            return Ok(false);
        };
        if p.cancelled {
            return Ok(true);
        }
        let effective = p
            .created_at
            .saturating_add(firl_protocol::records::SOCIAL_RECOVERY_DELAY_SECS);
        let cancelled = found.iter().any(|(slot, values)| {
            crate::directory::open_words_cancels(&p.old, &p.recovery, slot, values)
                .iter()
                .any(|c| c.cancels(p.old, p.created_at, effective))
        });
        if cancelled {
            if let Some(m) = self.words.pending_move.as_mut() {
                m.cancelled = true;
            }
            self.commit(Changes {
                words: true,
                ..Changes::default()
            })?;
        }
        Ok(cancelled)
    }

    /// Why the last try to open the saved recovery failed, if it did.
    pub fn words_saved_problem(&self) -> Option<SavedProblem> {
        self.words_rt.saved_problem
    }

    /// Cancels the recovery and erases what it kept.
    pub fn words_recovery_cancel(&mut self) {
        self.words_rt.recover = None;
        self.words_rt.saved_problem = None;
        self.words_rt.hold_facts.clear();
        self.words_rt.hold_older.clear();
        self.words.recover = None;
        // The erased state is saved too (a restart must not bring it back).
        let _ = self.commit(Changes {
            words: true,
            ..Changes::default()
        });
    }

    /// Checks a finished recovery: the shares must rebuild the secret that R
    /// names. The recovery is erased either way. The signed move that follows
    /// is not built yet (it will use the secret from `words_recovery_finish`).
    pub fn words_recovery_check(&mut self) -> Result<(), NodeError> {
        self.words_recovery_finish().map(|_| ())
    }

    /// The public salt and R of this phone's setup, if one exists. Both are
    /// public: the friends' copies carry the salt, and the cert names R.
    pub fn words_recovery_facts(&self) -> Option<(PublicKey, [u8; 16])> {
        self.words.setup.as_ref().map(|s| (s.recovery_key, s.salt))
    }
}

impl<T: firl_ports::Transport> Driver<T> {
    /// Recovery, the hold step, inside the confirmed meeting (ADR 0069): asks
    /// the other phone what it holds for the owner its help screen picked.
    /// The answer is an unproven fact.
    pub async fn words_meeting_hold(&self) -> Result<HoldFacts, NodeError> {
        let ask = Packet::WordsHoldAsk { salt: None };
        let (friend, answer) = self.words_meeting_send(ask).await?;
        self.node().words_on_hold_answer(friend, answer)
    }

    /// Recovery, the blinded ask, inside the confirmed meeting: asks the
    /// other phone for its share. Safe to repeat; a friend that hasn't
    /// unlocked yet leaves the count as it was.
    pub async fn words_meeting_ask(&self) -> Result<WordsRecoveryProgress, NodeError> {
        let friend = self
            .node()
            .words_meeting_peer(self.now())
            .ok_or(NodeError::Meet("no confirmed meeting"))?;
        // At most one ask per setup this friend is part of, and a key before
        // each RSA ask. A pending answer ends this meeting's asks: the friend
        // answers later.
        let mut asked = 0;
        for _ in 0..(2 * crate::words::MAX_SETUPS + 2) {
            let Some(ask) = self.node().words_recovery_ask(friend)? else {
                break;
            };
            asked += 1;
            let key_ask = matches!(ask, Packet::WordsKeyAsk { .. });
            let (_, answer) = self.words_meeting_send(ask).await?;
            if key_ask {
                return match answer {
                    Packet::WordsKey { n, attestation } => {
                        self.node()
                            .words_recovery_on_key(friend, n, attestation, self.now())?;
                        continue;
                    }
                    _ => Err(NodeError::Recovery("the friend gave no key")),
                };
            }
            if matches!(answer, Packet::WordsPending) {
                break;
            }
            self.node().words_recovery_on_answer(friend, answer)?;
        }
        if asked == 0 {
            return Err(NodeError::Recovery("this friend's share is already in"));
        }
        self.node()
            .words_recovery_progress()
            .ok_or(NodeError::Recovery("no recovery under way"))
    }

    /// Recovery: seals the recovery under way with `chip` (the app's unlock).
    pub fn words_recovery_save(&self, chip: &dyn Fn(&[u8]) -> [u8; 32]) -> Result<(), NodeError> {
        let _ = self.node().words_recovery_save_wait()?;
        self.words_run_keys(chip)
    }

    /// Recovery: resumes a saved recovery with the words and `chip`.
    pub fn words_recovery_resume(&self, chip: &dyn Fn(&[u8]) -> [u8; 32]) -> Result<(), NodeError> {
        let _ = self.node().words_recovery_resume_wait()?;
        self.words_run_keys(chip)
    }

    /// One words request on the confirmed meeting, and its answer.
    async fn words_meeting_send(&self, packet: Packet) -> Result<(PublicKey, Packet), NodeError> {
        let (peer, to, frame) = self.node().words_meeting_frame(&packet, self.now())?;
        let reply = self.meeting_request(&to, frame).await?;
        let answer = self.node().words_meeting_reply(&reply, self.now())?;
        Ok((peer, answer))
    }
}

/// Tracks a setup in a recovery (K222). At most `MAX_SETUPS` recovery keys:
/// a setup with a new key takes a free slot, or pushes out the oldest tracked
/// key if its cert is newer. Certs are signed by the owner, so a friend can't
/// push out a real setup with a made-up date. Another salt under a tracked
/// key is kept apart as its own setup: never combined with the others.
fn track(run: &mut RecoverRun, facts: &HoldFacts) -> Result<(), NodeError> {
    if run.setups.iter().any(|s| s.facts == *facts) {
        return Ok(());
    }
    let mut keys: Vec<PublicKey> = Vec::new();
    for s in &run.setups {
        if !keys.contains(&s.facts.recovery_key) {
            keys.push(s.facts.recovery_key);
        }
    }
    if !keys.contains(&facts.recovery_key) && keys.len() >= MAX_SETUPS {
        let newest_at = |key: &PublicKey| {
            run.setups
                .iter()
                .filter(|s| s.facts.recovery_key == *key)
                .map(|s| s.facts.cert.body.created_at)
                .max()
                .unwrap_or(0)
        };
        let oldest = keys
            .iter()
            .min_by_key(|k| newest_at(k))
            .copied()
            .ok_or(NodeError::Recovery("no setup to replace"))?;
        if facts.cert.body.created_at <= newest_at(&oldest) {
            return Err(NodeError::Recovery("two setups are already tracked"));
        }
        run.setups.retain(|s| s.facts.recovery_key != oldest);
    }
    run.setups.push(SetupRun {
        facts: facts.clone(),
        blindings: BTreeMap::new(),
        rsa: BTreeMap::new(),
        found: BTreeMap::new(),
    });
    Ok(())
}

/// The progress of a recovery: the setup with the most shares found.
fn progress_of(run: &RecoverRun) -> WordsRecoveryProgress {
    let best = run.setups.iter().max_by_key(|s| s.found.len());
    WordsRecoveryProgress {
        found: best.map_or(0, |s| s.found.len()),
        needed: best.map_or(0, |s| s.facts.needed),
    }
}

/// The index of the tracked setup with these facts.
fn setup_index(run: &RecoverRun, facts: &HoldFacts) -> Result<usize, NodeError> {
    run.setups
        .iter()
        .position(|s| s.facts == *facts)
        .ok_or(NodeError::Recovery("that setup is not tracked"))
}

/// Checks the previous setup a friend names in its hold answer (K222): the
/// cert must check, name the owner and the setup's R, and have no friends
/// list; K must be in range; the salt must differ from the newest one's.
fn check_older(
    older: &OlderSetup,
    owner: PublicKey,
    newest_salt: [u8; 16],
) -> Result<HoldFacts, NodeError> {
    let cert = older
        .cert
        .clone()
        .ok_or(NodeError::Recovery("the older setup has no cert"))?;
    cert.verify()
        .map_err(|_| NodeError::Recovery("the older cert doesn't check"))?;
    if cert.body.key != owner
        || cert.body.recovery != Some(older.recovery_key)
        || !cert.body.friends.is_empty()
        || older.salt == newest_salt
    {
        return Err(NodeError::Recovery("the older cert names something else"));
    }
    let floor = if cfg!(feature = "dev") { 1 } else { 3 };
    if !(floor..=5).contains(&older.needed) || !kind_allowed(older.kind) {
        return Err(NodeError::Recovery(
            "the older setup's K or exchange is refused",
        ));
    }
    Ok(HoldFacts {
        owner,
        kind: older.kind,
        salt: older.salt,
        needed: older.needed,
        recovery_key: older.recovery_key,
        cert,
    })
}

/// A friend's chip: the ECDH answer for a point, after the person's unlock.
pub type FriendChip<'a> = &'a dyn Fn(&[u8]) -> Result<[u8; 32], NodeError>;

/// The friend's RSA chip: `m` and the modulus `n` in, `m^d mod n` out.
pub type RsaFriendChip<'a> = &'a dyn Fn(&[u8], &[u8]) -> Result<[u8; 256], NodeError>;

/// What the owner's driver did in one enrolment step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnrolStep {
    /// The friend's copy is stored and the enrolment is recorded.
    Stored,
    /// The friend hasn't answered yet (its person hasn't unlocked): ask again.
    Waiting,
}

impl<T: firl_ports::Transport> Driver<T> {
    /// Runs every chip operation the node is waiting for, with `chip`
    /// standing for the phone's HMAC key (the app does this with a
    /// `KeyOp::Hmac`, after the person's unlock).
    pub fn words_run_keys(&self, chip: &dyn Fn(&[u8]) -> [u8; 32]) -> Result<(), NodeError> {
        let waits = self.node().words_key_waits();
        for (id, input) in waits {
            let out = chip(&input);
            self.node().words_key_done(&id, &out)?;
        }
        Ok(())
    }

    /// Starts a setup: the words come back for the person to write down, and
    /// the secret is sealed with the chip's HMAC once `chip` answers.
    pub fn words_setup(
        &self,
        friends_chosen: u8,
        word_count: u8,
        now: u64,
        chip: &dyn Fn(&[u8]) -> [u8; 32],
    ) -> Result<Vec<String>, NodeError> {
        let words = self
            .node()
            .words_begin_setup(friends_chosen, word_count, now)?;
        self.words_run_keys(chip)?;
        Ok(words)
    }

    /// Starts enrolling `friend` with the words typed in. The chip's HMAC opens
    /// the secret; then [`Driver::words_enrol_step`] runs the exchange.
    pub fn words_enrol_start(
        &self,
        friend: PublicKey,
        words: &[String],
        kind: ExchangeKind,
        chip: &dyn Fn(&[u8]) -> [u8; 32],
    ) -> Result<(), NodeError> {
        let op = self.node().words_enrol(friend, words, kind)?;
        let waits = self.node().words_key_waits();
        for (id, input) in waits {
            if id == op {
                let out = chip(&input);
                self.node().words_key_done(&id, &out)?;
            }
        }
        Ok(())
    }

    /// Owner: checks typed words against this phone's own setup, with the
    /// chip (the person's unlock). `Some(fits)`, or `None` if the chip didn't
    /// answer. Leaves nothing behind.
    pub fn words_check_fit(
        &self,
        words: &[String],
        chip: &dyn Fn(&[u8]) -> [u8; 32],
    ) -> Result<Option<bool>, NodeError> {
        let begun = self.node().words_check_begin(words);
        let id = match begun {
            Ok(id) => id,
            // Wrong count or a word outside the list: they don't fit.
            Err(_) if self.node().words_has_setup() => return Ok(Some(false)),
            Err(e) => return Err(e),
        };
        // A separate binding: the node guard must be gone before the chip
        // result is handed back to the node.
        let waits = self.node().words_key_waits();
        for (wid, input) in waits {
            if wid == id {
                let out = chip(&input);
                self.node().words_key_done(&wid, &out)?;
            }
        }
        let result = self.node().words_check_result();
        if result.is_none() {
            self.node().words_check_cancel();
        }
        Ok(result)
    }

    /// One round of the enrolment: asks the friend, and when the answer is
    /// there, sends its copy and records it. `Waiting` if the friend hasn't
    /// answered yet.
    pub async fn words_enrol_step(&self) -> Result<EnrolStep, NodeError> {
        let Some((to, ask)) = self.node().words_asks().into_iter().next() else {
            return Ok(EnrolStep::Stored);
        };
        let key_ask = matches!(ask, Packet::WordsKeyAsk { .. });
        let Some(answer) = self.ask(to, ask).await else {
            return Ok(EnrolStep::Waiting);
        };
        if key_ask {
            return match answer {
                Packet::WordsKey { n, attestation } => {
                    self.node().words_on_key(to, n, attestation, self.now())?;
                    Ok(EnrolStep::Waiting)
                }
                // The friend's phone is making its key (ADR 0069): ask again.
                Packet::WordsPending => Ok(EnrolStep::Waiting),
                _ => Err(NodeError::Recovery("the friend gave no key")),
            };
        }
        let next = self.node().words_on_answer(to, answer)?;
        match next {
            None => Ok(EnrolStep::Waiting),
            Some((friend, store)) => {
                if !matches!(self.ask(friend, store).await, Some(Packet::Ack)) {
                    return Err(NodeError::Recovery("the friend didn't store its share"));
                }
                self.node().words_on_stored(friend)?;
                Ok(EnrolStep::Stored)
            }
        }
    }

    /// Friend side: answers every waiting RSA request with the chip's decryption
    /// `y = m^d mod n` (`chip` gets `m` and the modulus `n`).
    pub fn words_serve_rsa(&self, chip: RsaFriendChip<'_>) -> Result<usize, NodeError> {
        let requests = self.node().words_friend_requests();
        let mut done = 0;
        for (id, _, _) in requests {
            let Some((m, n, _)) = self.node().words_rsa_request(&id) else {
                continue;
            };
            let y = chip(&m, &n)?;
            self.node().words_rsa_done(&id, y)?;
            done += 1;
        }
        Ok(done)
    }

    /// Friend side: answers every waiting ECDH request with the chip's agreement.
    pub fn words_serve(&self, chip: FriendChip<'_>) -> Result<usize, NodeError> {
        let requests = self.node().words_friend_requests();
        let mut done = 0;
        for (id, _, _) in requests {
            let Some(point) = self.node().words_agree_point(&id) else {
                continue;
            };
            let x = chip(&point)?;
            self.node().words_agree_done(&id, x)?;
            done += 1;
        }
        Ok(done)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use firl_protocol::records::ExchangeKind;

    /// A distinct valid key per `n` (multiples of the generator).
    fn key(n: u8) -> PublicKey {
        firl_crypto::words_protocol::recovery_public_key(&p256::Scalar::from(u64::from(n) + 1))
    }

    fn setup(n: u8, k: u8) -> OwnerSetup {
        OwnerSetup {
            cert: None,
            salt: [1; 16],
            word_count: 6,
            friends_chosen: n,
            friends_needed: k,
            sealed: vec![0; 60],
            enrolled: Vec::new(),
            ends_at: 1_000,
            recovery_key: key(9),
            finished: false,
        }
    }

    #[test]
    fn friends_are_enrolled_one_at_a_time_in_index_order() {
        let mut s = setup(5, 3);
        assert_eq!(s.next_index(), Some(1));
        assert_eq!(
            s.record(key(1), 2, ExchangeKind::Ecdh),
            Err(WordsRefusal::Closed),
            "index 2 before 1"
        );
        s.record(key(1), 1, ExchangeKind::Ecdh).unwrap();
        assert_eq!(
            s.record(key(1), 2, ExchangeKind::Ecdh),
            Err(WordsRefusal::AlreadyEnrolled)
        );
        s.record(key(2), 2, ExchangeKind::Ecdh).unwrap();
        assert!(!s.recoverable());
        s.record(key(3), 3, ExchangeKind::Ecdh).unwrap();
        assert!(s.recoverable(), "three of five is enough");
        assert_eq!(s.next_index(), Some(4), "enrolment stays open until five");
    }

    #[test]
    fn enrolment_closes_at_the_chosen_number_and_when_finished() {
        let mut s = setup(3, 3);
        for i in 1..=3 {
            s.record(key(i), i, ExchangeKind::Ecdh).unwrap();
        }
        assert_eq!(s.next_index(), None, "three chosen, all enrolled");
        let mut t = setup(5, 3);
        t.finish();
        assert_eq!(t.next_index(), None, "finished");
        assert!(t.sealed.is_empty(), "the sealed secret is erased");
        assert!(!t.enrolling());
    }

    #[test]
    fn the_holder_keeps_one_share_per_owner() {
        let mut st = WordsState::default();
        let copy = WordsShareCopy {
            salt: [2; 16],
            index: 1,
            masked: [3; 32],
            needed: 3,
            kind: ExchangeKind::Ecdh,
            recovery_key: key(9),
            cert: None,
        };
        st.hold(key(1), copy.clone(), 0, None);
        assert_eq!(st.held_for(&key(1)), Some(&copy));
        assert!(st.held_for(&key(2)).is_none());
        let bytes = firl_protocol::encode(&st);
        let back: WordsState = firl_protocol::decode_canonical(&bytes).unwrap();
        assert_eq!(back, st);
    }
}

#[cfg(test)]
mod signer_tests {
    use super::*;
    use crate::identity::Identity;
    use firl_ports::{DeviceSigner, MemoryStore, SignError, SoftwareSigner};
    use std::sync::Arc;

    /// A device key that needs the person to unlock before it signs.
    struct Refuses {
        key: PublicKey,
        answer: SignError,
    }

    impl DeviceSigner for Refuses {
        fn public_key(&self) -> PublicKey {
            self.key
        }
        fn sign(&self, _msg: &[u8]) -> Result<firl_types::Signature, SignError> {
            Err(self.answer)
        }
    }

    fn refusing_node(answer: SignError) -> Node {
        let key = SoftwareSigner::generate().public_key();
        let identity = Identity::new(Arc::new(SoftwareSigner::generate()));
        let mut n = Node::create(
            identity,
            Box::new(MemoryStore::new()),
            Node::new_pickle_key(),
            1_800_000_000,
        )
        .unwrap();
        // The phone works until it needs the person's unlock to sign.
        n.identity = Identity::new(Arc::new(Refuses { key, answer }));
        n
    }

    #[test]
    fn a_setup_that_needs_an_unlock_fails_and_leaves_nothing_behind() {
        for answer in [SignError::NeedsAuth, SignError::Cancelled] {
            let mut n = refusing_node(answer);
            let err = n.words_begin_setup(3, 6, 1_800_000_000).unwrap_err();
            assert_eq!(err, NodeError::Sign(answer), "the app gets the reason");
            assert!(n.words_progress().is_none(), "no setup kept");
            assert!(n.words_key_waits().is_empty(), "no chip operation kept");
        }
    }

    #[test]
    fn a_failed_setup_keeps_an_earlier_setup() {
        let mut n = refusing_node(SignError::NeedsAuth);
        let before = n.words_progress();
        let _ = n.words_begin_setup(3, 6, 1_800_000_000);
        assert_eq!(n.words_progress(), before);
    }
}

#[cfg(test)]
mod answer_kind_tests {
    use super::*;

    #[test]
    fn an_ecdh_answer_must_be_32_bytes_and_of_the_ecdh_kind() {
        assert_eq!(ecdh_answer(ExchangeKind::Ecdh, &[7; 32]).unwrap(), [7; 32]);
        assert!(ecdh_answer(ExchangeKind::Ecdh, &[7; 31]).is_err());
        assert!(ecdh_answer(ExchangeKind::Ecdh, &[7; 256]).is_err());
        assert!(ecdh_answer(ExchangeKind::Rsa, &[7; 32]).is_err());
    }
}

#[cfg(test)]
mod kind_policy_tests {
    use super::kind_allowed;
    use firl_protocol::records::ExchangeKind;

    #[test]
    fn rsa_is_always_accepted_and_ecdh_only_in_dev_builds() {
        assert!(kind_allowed(ExchangeKind::Rsa));
        assert_eq!(kind_allowed(ExchangeKind::Ecdh), cfg!(feature = "dev"));
    }
}

#[cfg(test)]
mod attestation_gate_tests {
    use super::attest_friend_key;

    /// A 2048-bit modulus with 65537 dividing (p - 1) for its factor p (here
    /// 131075 = 2 * 65537 + 1), so e divides the totient: the case the
    /// attestation keeps out (ADR 0069). Not a real key; the refusal must come
    /// from the missing attestation, whatever the modulus looks like.
    const E_DIVIDES_TOTIENT_N: &str = "8000c000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000b7a4e69fbcbf";

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn a_key_is_refused_before_anything_is_blinded_when_no_policy_is_set() {
        let key = |n: u64| firl_crypto::words_protocol::recovery_public_key(&p256::Scalar::from(n));
        let (owner, friend) = (key(1), key(2));
        let n = hex(E_DIVIDES_TOTIENT_N);
        assert!(
            firl_crypto::rsa_exchange::friend_key(&n, firl_crypto::rsa_exchange::RSA_E).is_ok()
        );
        #[cfg(feature = "host")]
        let none = None;
        #[cfg(not(feature = "host"))]
        let none: Option<&()> = None;
        assert!(attest_friend_key(none, owner, friend, &[0; 16], &n, &[], 0).is_err());
    }
}

/// The attestation challenge of a friend's RSA key for `owner` and `salt`
/// (ADR 0069), made with the friend's own identity key `friend`.
fn key_challenge_for(friend: PublicKey, owner: PublicKey, salt: &[u8]) -> [u8; 32] {
    firl_crypto::rsa_exchange::key_challenge(friend.as_bytes(), owner.as_bytes(), salt)
}

/// A request id from a challenge: its hex.
fn hex_id(challenge: &[u8; 32]) -> String {
    challenge.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod settings_tests {
    use super::friends_chosen_allowed;

    /// Release builds choose 3 to 5 friends, and refuse one or two (ADR 0069,
    /// ADR 0066). Dev builds also allow one or two.
    #[test]
    fn release_refuses_one_or_two_friends_and_dev_allows_them() {
        assert!(!friends_chosen_allowed(0));
        assert!(!friends_chosen_allowed(6));
        for n in 3..=5 {
            assert!(friends_chosen_allowed(n));
        }
        for n in [1, 2] {
            assert_eq!(friends_chosen_allowed(n), cfg!(feature = "dev"));
        }
    }
}

#[cfg(test)]
mod setup_tracking {
    //! K222 (step 3): which setups a recovery tracks. Certs here are
    //! unsigned: `track` only looks at their fields (the owner's signature is
    //! checked when a hold answer arrives, in `words_on_hold_answer`).
    use super::*;
    use firl_protocol::records::{RecoveryBody, RecoveryCert};
    use firl_types::Signature;

    fn key(n: u8) -> PublicKey {
        let mut b = [2u8; firl_types::PUBLIC_KEY_LEN];
        b[1] = n;
        PublicKey(b)
    }

    fn facts(recovery: u8, salt: u8, created_at: u64, kind: ExchangeKind) -> HoldFacts {
        HoldFacts {
            owner: key(200),
            kind,
            salt: [salt; 16],
            needed: 3,
            recovery_key: key(recovery),
            cert: RecoveryCert {
                body: RecoveryBody {
                    version: firl_protocol::ProtocolVersion::CURRENT,
                    key: key(200),
                    recovery: Some(key(recovery)),
                    friends: Vec::new(),
                    created_at,
                },
                sig_key: Signature([0; 64]),
                sig_recovery: None,
            },
        }
    }

    fn run() -> RecoverRun {
        RecoverRun {
            words: Vec::new(),
            setups: Vec::new(),
            asking: BTreeMap::new(),
        }
    }

    fn tracked_keys(run: &RecoverRun) -> Vec<u8> {
        let mut ks: Vec<u8> = run
            .setups
            .iter()
            .map(|s| s.facts.recovery_key.0[1])
            .collect();
        ks.sort_unstable();
        ks.dedup();
        ks
    }

    #[test]
    fn two_setups_at_most_and_the_newest_two_are_kept() {
        let mut r = run();
        track(&mut r, &facts(1, 1, 100, ExchangeKind::Ecdh)).unwrap();
        track(&mut r, &facts(2, 2, 200, ExchangeKind::Ecdh)).unwrap();
        assert_eq!(tracked_keys(&r), vec![1, 2]);
        // A newer setup pushes out the oldest tracked key.
        track(&mut r, &facts(3, 3, 300, ExchangeKind::Ecdh)).unwrap();
        assert_eq!(tracked_keys(&r), vec![2, 3]);
        // An older one than both kept is refused; nothing is pushed out.
        assert!(track(&mut r, &facts(4, 4, 50, ExchangeKind::Ecdh)).is_err());
        assert_eq!(tracked_keys(&r), vec![2, 3]);
    }

    #[test]
    fn a_stale_friend_cannot_push_out_the_setup_the_others_hold() {
        // The honest friends hold the newest setup (key 2) and the one before
        // it (key 1). A friend that holds an older real setup (key 0, cert
        // created earlier) can't take a slot from them.
        let mut r = run();
        track(&mut r, &facts(1, 1, 200, ExchangeKind::Ecdh)).unwrap();
        track(&mut r, &facts(2, 2, 300, ExchangeKind::Ecdh)).unwrap();
        assert!(track(&mut r, &facts(0, 9, 100, ExchangeKind::Ecdh)).is_err());
        assert_eq!(tracked_keys(&r), vec![1, 2]);
    }

    #[test]
    fn a_made_up_salt_for_a_tracked_key_is_kept_apart_and_takes_no_slot() {
        // A liar's salt for the newest key sits beside the honest one: both are
        // tracked as separate setups, and the older key still gets its slot.
        let mut r = run();
        track(&mut r, &facts(2, 2, 300, ExchangeKind::Ecdh)).unwrap();
        track(&mut r, &facts(2, 77, 300, ExchangeKind::Ecdh)).unwrap();
        track(&mut r, &facts(1, 1, 200, ExchangeKind::Ecdh)).unwrap();
        assert_eq!(tracked_keys(&r), vec![1, 2]);
        assert_eq!(r.setups.len(), 3);
        // Their shares are kept apart: each setup has its own found map.
        assert!(r.setups.iter().all(|s| s.found.is_empty()));
    }

    #[test]
    fn the_same_setup_named_twice_is_tracked_once() {
        let mut r = run();
        let f = facts(1, 1, 100, ExchangeKind::Ecdh);
        track(&mut r, &f).unwrap();
        track(&mut r, &f).unwrap();
        assert_eq!(r.setups.len(), 1);
    }

    #[test]
    fn progress_reports_the_setup_with_most_shares() {
        let mut r = run();
        track(&mut r, &facts(1, 1, 100, ExchangeKind::Ecdh)).unwrap();
        track(&mut r, &facts(2, 2, 200, ExchangeKind::Ecdh)).unwrap();
        r.setups[1].found.insert(key(9), (1, [0; 32]));
        let p = progress_of(&r);
        assert_eq!((p.found, p.needed), (1, 3));
    }
}

#[cfg(test)]
mod saved_format {
    //! The sealed progress format (K222): the current one reads back; an older
    //! one and a damaged one give their own clear errors.
    use super::*;

    fn saved() -> RecoverSaved {
        RecoverSaved {
            words: vec![1, 2, 3],
            setups: Vec::new(),
            holds: BTreeMap::new(),
            older: BTreeMap::new(),
        }
    }

    #[test]
    fn the_current_format_reads_back() {
        let back = open_saved(&seal_saved(&saved())).expect("reads back");
        assert_eq!(back.words, vec![1, 2, 3]);
    }

    #[test]
    fn an_older_format_says_to_start_again() {
        // The older format had no tag: the bytes start with the encoding itself.
        let old = firl_protocol::encode(&saved());
        match open_saved(&old) {
            Err(NodeError::Recovery(msg)) => assert_eq!(msg, OLDER_FORMAT),
            _ => panic!("an older format should be named as one"),
        }
    }

    #[test]
    fn damage_says_it_is_damaged_and_offers_to_start_again() {
        let mut plain = SAVED_TAG.to_vec();
        plain.extend_from_slice(&[0xff, 0x00, 0x13]);
        match open_saved(&plain) {
            Err(NodeError::Recovery(msg)) => assert_eq!(msg, DAMAGED),
            _ => panic!("damage should be named as damage"),
        }
    }
}
