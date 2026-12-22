//! Recovery with words and friends (ADR 0069): the FFI surface the Android
//! app builds against. **Stubs.** Every command returns
//! [`FirlError::Failed`] with reason `"not built yet (ADR 0069)"`, and every
//! query returns "not set up", until the core behind them lands. The shapes
//! here are the contract; they may gain fields before the first release, but
//! not change meaning without a note in ADR 0069.
//!
//! Who calls what:
//! - Owner's phone: [`FirlNode::set_words_shape`], [`FirlNode::begin_words_setup`]
//!   (words shown once), [`FirlNode::enrol_friend`] (one friend, at a meeting,
//!   with the words typed in), [`FirlNode::finish_enrolment`],
//!   [`FirlNode::words_status`], [`FirlNode::recover_with_words`] (new phone).
//! - A friend's phone: [`FirlNode::attach_friend_key`] once at start, then
//!   [`FirlNode::share_requests`] shows what is waiting. The person taps
//!   "help" and the app calls [`FirlNode::answer_share_request`]; that call
//!   runs [`FriendKey::agree`], which must show the unlock prompt and wait
//!   for the person. This is the one place a key call may wait for a person.
//!   [`FirlNode::decline_share_request`] drops the request.
//!
//! Sans-IO rule: none of the words, salts, blinded points or shares cross
//! into this layer except as the arguments named above. Nothing here logs.

use crate::{FirlError, FirlNode, KeyError};
use std::sync::Arc;

/// The phone's second hardware key, for recovery (ADR 0069). A P-256 key that
/// is non-exportable, usable for ECDH, and needs a fresh unlock for every
/// operation (`BiometricPrompt` per use on Android). Implemented by the app.
///
/// Errors are [`KeyError`], as for [`crate::HardwareKey::sign`]. A key that was
/// lost (a reset phone, a changed lock) throws `KeyInvalidated`, and the app
/// then asks for a new setup.
#[uniffi::export(with_foreign)]
pub trait FriendKey: Send + Sync {
    /// Creates the key if there is none (StrongBox when the phone has it,
    /// else the TEE), requiring a per-use unlock, and returns its public key
    /// (SEC1). Called once, at a setup screen the person opened.
    fn create_key(&self) -> Result<Vec<u8>, KeyError>;
    /// The public key, SEC1, if the key exists and still works; no unlock.
    fn public_key(&self) -> Result<Vec<u8>, KeyError>;
    /// ECDH with the key: returns the x-coordinate of `k * point`, 32 bytes,
    /// big-endian. `point` is a SEC1 P-256 point (33 or 65 bytes). Requires a
    /// fresh unlock for this call; the app shows the prompt and may block until
    /// the person answers. Never call it from a background thread without the
    /// person having just asked for help.
    fn agree(&self, point: Vec<u8>) -> Result<Vec<u8>, KeyError>;
}

/// The shape of the owner's recovery, chosen in Settings (ADR 0069).
/// Release builds: `friends_chosen` 3 to 5, `word_count` 3 to 10. Dev builds
/// also accept 1 or 2 friends (ADR 0066, dev only; compiled out of release).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct WordsShape {
    /// How many friends hold a share (N).
    pub friends_chosen: u32,
    /// How many secret words (W).
    pub word_count: u32,
}

/// Where the words-and-friends recovery is on the owner's phone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum WordsState {
    /// No setup yet, or the last one was erased. No recovery.
    NotSetUp,
    /// Enrolment open: friends are added one at a time. Recovery needs
    /// `friends_needed` enrolled friends, so it isn't possible yet.
    Enrolling,
    /// Enrolment finished with enough friends: recovery works.
    Ready,
}

/// Progress of words-and-friends recovery on this phone. A query: no I/O.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct WordsStatus {
    /// Where it is.
    pub state: WordsState,
    /// The shape in force (or chosen for the next setup).
    pub shape: WordsShape,
    /// Friends enrolled so far in this setup.
    pub friends_enrolled: u32,
    /// Friends needed to recover (K, ADR 0050: 3 for N = 3 to 5).
    pub friends_needed: u32,
    /// Unix seconds when enrolment ends on its own (the 30-day backstop,
    /// proposed in ADR 0069), if it is open. `None` otherwise.
    pub enrolment_ends_at: Option<u64>,
}

/// A friend's request waiting for this phone's unlock (friend side).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ShareRequest {
    /// Opaque id, to pass to [`FirlNode::answer_share_request`].
    pub id: String,
    /// The name this phone shows for the person asking.
    pub asker_name: String,
    /// Setting up (enrolment) or recovering a phone.
    pub kind: ShareKind,
}

/// Why a friend's phone was asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ShareKind {
    /// The owner is adding this phone as a friend.
    Enrol,
    /// Someone is recovering the account with the words.
    Recover,
}

/// How far the words typed so far are (a screen shows this while typing).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct WordsEntryCheck {
    /// How many words the account uses.
    pub wanted: u32,
    /// Which words (from 1) aren't in the 2,048-word list.
    pub unknown: Vec<u32>,
    /// Exactly `wanted` words, all in the list.
    pub complete: bool,
}

/// Checks typed words one by one. Pure; no I/O.
#[uniffi::export]
pub fn check_secret_words(words: Vec<String>, wanted: u32) -> WordsEntryCheck {
    let unknown = words
        .iter()
        .enumerate()
        .filter(|(_, w)| !is_secret_word(w))
        .map(|(i, _)| (i + 1) as u32)
        .collect::<Vec<_>>();
    WordsEntryCheck {
        wanted,
        complete: words.len() == wanted as usize && unknown.is_empty(),
        unknown,
    }
}

/// Stub: the word list comes with the core (ADR 0069, 2,048 words). Until it
/// lands, every word is unknown, so nothing passes this check.
fn is_secret_word(_word: &str) -> bool {
    false
}

#[uniffi::export]
impl FirlNode {
    /// Gives this phone its friend key (the second port, ADR 0069). Call it
    /// once after opening. Local command; in memory. Until it is called,
    /// the phone can't answer friends' requests.
    ///
    /// Stub: does nothing yet.
    pub fn attach_friend_key(&self, key: Arc<dyn FriendKey>) {
        let _ = key;
    }

    /// Chooses how many friends hold a share and how many words the account
    /// uses (Settings). Only before a setup begins; a setup in progress keeps
    /// the shape it began with. Local command.
    ///
    /// Errors: `NotAllowed` (outside the range for this build: friends 3 to
    /// 5 and words 3 to 10 in release; dev builds also 1 and 2 friends),
    /// `Failed` (a setup is in progress).
    ///
    /// Stub: validates the range, then returns `Failed` (not built yet).
    pub fn set_words_shape(&self, shape: WordsShape) -> Result<(), FirlError> {
        let _ = shape;
        Err(not_built_yet())
    }

    /// Makes the secret words for a new setup and returns them once (ADR 0069
    /// step 1). The phone keeps no copy of the words. Until the first friend
    /// is enrolled, calling it again makes new words and drops the old
    /// setup. The person must confirm the words before the first enrolment.
    ///
    /// Local command. Errors: `RecoveryFailed` (the setup can't be begun now,
    /// e.g. a recovery is under way), `Failed`.
    ///
    /// Stub: returns `Failed`.
    pub fn begin_words_setup(&self) -> Result<Vec<String>, FirlError> {
        Err(not_built_yet())
    }

    /// The state of words-and-friends recovery on this phone. Query, in memory.
    ///
    /// Stub: always `NotSetUp` with the default shape (5 friends, 6 words).
    pub fn words_status(&self) -> WordsStatus {
        WordsStatus {
            state: WordsState::NotSetUp,
            shape: WordsShape {
                friends_chosen: 5,
                word_count: 6,
            },
            friends_enrolled: 0,
            friends_needed: 3,
            enrolment_ends_at: None,
        }
    }

    /// Enrols one friend, at the meeting, with the words typed in (ADR 0069
    /// step 3). Both phones must be in touch. The phones run the blinded
    /// exchange with the friend's key (the friend's person unlocks it), then
    /// the friend keeps its salt, index and masked share, and nothing else.
    /// The words never leave this phone. Friends are added one at a time.
    ///
    /// Network command: waits for the friend's answer, up to the usual
    /// meeting time. Errors: `NotFound` (not a contact), `NotAllowed` (already
    /// enrolled, or the contact isn't this owner's chosen friend), `RecoveryFailed`
    /// (the words don't match this setup, or enrolment is closed), `Failed`
    /// (the friend's key answered badly or was declined).
    ///
    /// Stub: returns `Failed`.
    pub async fn enrol_friend(
        &self,
        contact_id: String,
        words: Vec<String>,
    ) -> Result<(), FirlError> {
        let _ = (contact_id, words);
        Err(not_built_yet())
    }

    /// Ends enrolment: erases the secret and the polynomial from this phone,
    /// and publishes R in the RecoveryCert (ADR 0069 step 5). Needs at least
    /// `friends_needed` friends enrolled. The person can call it early (with
    /// 3 or more); it ends by itself at `friends_chosen`, or at the backstop.
    ///
    /// Network command. Errors: `RecoveryFailed` (fewer than the needed number
    /// enrolled), `Failed`.
    ///
    /// Stub: returns `Failed`.
    pub async fn finish_enrolment(&self) -> Result<(), FirlError> {
        Err(not_built_yet())
    }

    /// Requests this phone's friends are answering or waiting on (friend
    /// side). Query, in memory; nothing is answered yet.
    ///
    /// Stub: always empty.
    pub fn share_requests(&self) -> Vec<ShareRequest> {
        Vec::new()
    }

    /// Answers a request after the person asked for help: runs
    /// [`FriendKey::agree`] (the unlock prompt), then sends the answer to the
    /// asker. Returns once the answer is sent. Network command.
    ///
    /// Errors: `NotFound` (no such request, or it expired), `Failed` (the unlock
    /// was cancelled, or the key is gone; the app shows which).
    ///
    /// Stub: returns `Failed`.
    pub async fn answer_share_request(&self, id: String) -> Result<(), FirlError> {
        let _ = id;
        Err(not_built_yet())
    }

    /// Drops a request without answering. Local command.
    ///
    /// Stub: does nothing.
    pub fn decline_share_request(&self, id: String) {
        let _ = id;
    }

    /// Recovers the account on a new phone with the words (ADR 0069,
    /// Recovery steps 1 to 4). Takes the salt from a friend's copy, asks each
    /// friend the person meets for its share (each friend unlocks), rebuilds
    /// the secret, checks it against R from the signed RecoveryCert, and signs
    /// the move. The move takes effect after 48 hours unless the old phone
    /// cancels. Network command; it waits for `friends_needed` answers.
    ///
    /// Errors: `RecoveryFailed` (the words don't match, too few friends
    /// answered, or no RecoveryCert can be read), `Failed`.
    ///
    /// Stub: returns `Failed`.
    pub async fn recover_with_words(&self, words: Vec<String>) -> Result<(), FirlError> {
        let _ = words;
        Err(not_built_yet())
    }
}

#[cfg(feature = "dev")]
#[uniffi::export]
impl FirlNode {
    /// **Dev only** (ADR 0066): from now on `n` friends (1 or 2) are enough to
    /// recover with words, for test phones only. Compiled out of release
    /// builds (`scripts/check-release-apk.sh` checks it). Local command.
    ///
    /// Stub: returns `Failed`.
    pub fn set_dev_friends_needed(&self, n: u32) -> Result<(), FirlError> {
        let _ = n;
        Err(not_built_yet())
    }
}

fn not_built_yet() -> FirlError {
    FirlError::Failed {
        reason: "not built yet (ADR 0069)".into(),
    }
}
