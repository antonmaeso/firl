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
//!   "help" and the app calls [`FirlNode::answer_share_request`]: the core
//!   starts a [`FriendKey::start_op`] (the unlock prompt) and returns at once.
//!   The app reports the result with [`FirlNode::finish_key_op`]; no call
//!   blocks on the person.
//!   [`FirlNode::decline_share_request`] drops the request.
//!
//! Sans-IO rule: none of the words, salts, blinded points or shares cross
//! into this layer except as the arguments named above. Nothing here logs.

use crate::{run, FirlError, FirlNode, KeyError};
use std::sync::Arc;

/// The phone's second hardware key, for recovery (ADR 0069). P-256 keys in
/// the Keystore that need a fresh unlock for every operation (`BiometricPrompt`
/// per use on Android), implemented by the app.
///
/// Operations do not block. The core calls [`FriendKey::start_op`] and carries
/// on; the app shows the unlock prompt, and when the person has answered it
/// calls [`FirlNode::finish_key_op`] with the result. A request that gets no
/// answer times out in the core, and a repeated request is safe.
///
/// Errors are [`KeyError`], as for [`crate::HardwareKey::sign`]. A key that was
/// lost (a reset phone, a changed lock) is reported as `KeyInvalidated`, and
/// the app then asks for a new setup.
#[uniffi::export(with_foreign)]
pub trait FriendKey: Send + Sync {
    /// Creates the P-256 agreement key (for a friend's share) and the HMAC key
    /// (for the owner's own chip), if they don't exist. Both are non-exportable
    /// and need a per-use unlock. StrongBox when the phone has it, else the
    /// TEE. Called once, at a setup screen the person opened.
    fn create_keys(&self) -> Result<(), KeyError>;
    /// The agreement key's public point, SEC1, if it exists and still works.
    /// No unlock.
    fn public_key(&self) -> Result<Vec<u8>, KeyError>;
    /// Starts one operation with a fresh unlock and returns at once. The app
    /// answers later with [`FirlNode::finish_key_op`] carrying `request_id`.
    fn start_op(&self, request_id: String, op: KeyOp);
}

/// One operation on a [`FriendKey`].
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum KeyOp {
    /// ECDH: the x-coordinate of `k * point`, 32 bytes big-endian. `point` is
    /// a SEC1 P-256 point (33 or 65 bytes). Used on a friend's phone.
    Agree {
        /// A SEC1 P-256 point (33 or 65 bytes).
        point: Vec<u8>,
    },
    /// HMAC-SHA-256 of `input` under the owner's HMAC key. Used on the owner's
    /// phone, for the key that protects the secret (ADR 0069). `input` is the
    /// slow hash of the words and salt, never sent to a friend.
    Hmac {
        /// The bytes to authenticate.
        input: Vec<u8>,
    },
}

/// The answer to a [`KeyOp`], given to [`FirlNode::finish_key_op`].
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct KeyOpResult {
    /// The `request_id` the operation was started with.
    pub request_id: String,
    /// The output (empty if `error` is set).
    pub output: Vec<u8>,
    /// Why there is no output: `Cancelled` (the person dismissed the prompt),
    /// `NeedsAuth`, `KeyInvalidated`, `Unavailable`. `None` on success.
    pub error: Option<KeyError>,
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

/// Where a words recovery on a new phone is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum WordsRecoveryState {
    /// No recovery under way.
    NotStarted,
    /// Collecting friends' answers. Not enough yet.
    Collecting,
    /// Enough friends answered: finishing is possible.
    Ready,
    /// The move is signed and takes effect after 48 hours.
    Finished,
}

/// Progress of a words recovery (a query; holds no word).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct WordsRecoveryStatus {
    /// Where it is.
    pub state: WordsRecoveryState,
    /// Friends whose answers are saved.
    pub found: u32,
    /// Friends needed (K).
    pub needed: u32,
}

/// The answer to [`FirlNode::ask_friend_for_recovery`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum RecoveryAnswer {
    /// The friend's person hasn't unlocked yet: ask again.
    Waiting,
    /// The answer is saved; `found` is the new count.
    Found {
        /// Friends whose answers are saved now.
        found: u32,
    },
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

/// How long the friend's help screen stays open (ADR 0069), in seconds.
const HELP_SECS: u64 = 10 * 60;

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
        *lock_key(&self.friend_key) = Some(key);
    }

    /// The app's answer to a [`FriendKey::start_op`]. Local command; the
    /// core matches `request_id` to the waiting operation. An answer for an
    /// unknown or timed-out request is ignored.
    ///
    /// Stub: does nothing.
    pub fn finish_key_op(&self, result: KeyOpResult) {
        let mut node = self.phone.node();
        // An answer for a friend's request (ECDH), or for the owner's chip
        // (HMAC). A failed operation keeps its wait: the app may ask again.
        let Some(output) = result.error.is_none().then_some(result.output) else {
            return;
        };
        if node.words_agree_point(&result.request_id).is_some() {
            if let Ok(x) = <[u8; 32]>::try_from(output.as_slice()) {
                let _ = node.words_agree_done(&result.request_id, x);
            }
        } else {
            let _ = node.words_key_done(&result.request_id, &output);
        }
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

    /// Opens this phone's help screen for the owner the person picked, for
    /// ten minutes (friend side, ADR 0069). A recovery is answered only for
    /// that owner, and only while the screen is open. Local command.
    ///
    /// Errors: `NotFound` (the owner isn't a contact of this phone).
    pub fn open_help_for(&self, owner_id: String) -> Result<(), FirlError> {
        let owner = self.contact(&owner_id)?;
        let now = (firl_node::driver::system_clock())();
        self.phone.node().words_open_help(owner, now + HELP_SECS);
        Ok(())
    }

    /// Closes the help screen: nothing is answered until it is opened again.
    /// Local command.
    pub fn close_help(&self) {
        self.phone.node().words_close_help();
    }

    /// Requests this phone's friends are answering or waiting on (friend
    /// side), queued until the person unlocks. Query, in memory.
    pub fn share_requests(&self) -> Vec<ShareRequest> {
        let node = self.phone.node();
        node.words_friend_requests()
            .into_iter()
            .map(|(id, from, purpose)| ShareRequest {
                id,
                asker_name: node.name_of(from).unwrap_or_default().to_string(),
                kind: match purpose {
                    firl_node::words::WordsPurpose::Enrol => ShareKind::Enrol,
                    firl_node::words::WordsPurpose::Recover => ShareKind::Recover,
                },
            })
            .collect()
    }

    /// Answers a request after the person asked for help: starts the ECDH
    /// [`KeyOp::Agree`] on the friend key (the unlock prompt). Returns at
    /// once; the answer goes to the asker when the app reports the result with
    /// [`FirlNode::finish_key_op`]. Local command.
    ///
    /// Errors: `NotFound` (no such request, or it expired), `Failed` (no
    /// friend key attached, or the key is gone; the app shows which).
    ///
    /// Stub: returns `Failed`.
    pub fn answer_share_request(&self, id: String) -> Result<(), FirlError> {
        let point = self
            .phone
            .node()
            .words_agree_point(&id)
            .ok_or(FirlError::NotFound)?;
        let key = lock_key(&self.friend_key)
            .clone()
            .ok_or(FirlError::Failed {
                reason: "no friend key attached".into(),
            })?;
        key.start_op(id, KeyOp::Agree { point });
        Ok(())
    }

    /// Drops a request without answering. Local command.
    ///
    /// Stub: does nothing.
    pub fn decline_share_request(&self, id: String) {
        let _ = id;
    }

    /// Starts a words recovery on a new phone (ADR 0069, recovery mode). The
    /// words are kept on this phone only sealed under a chip key that needs an
    /// unlock, and erased on finish or cancel. Friends are then met one at a
    /// time, over as long as needed. Local command after the chip key.
    ///
    /// Errors: `RecoveryFailed` (a recovery is already under way, or the words
    /// aren't this account's shape), `Failed`.
    ///
    /// Stub: returns `Failed`.
    pub fn start_words_recovery(&self, words: Vec<String>) -> Result<(), FirlError> {
        self.phone.node().words_recovery_begin(&words)?;
        Ok(())
    }

    /// Where the words recovery is, for the screens: how many friends have
    /// answered out of how many are needed. Query, in memory. Names of the
    /// friends are not given: the screens show only counts.
    ///
    /// Stub: always `NotStarted`.
    pub fn words_recovery_status(&self) -> WordsRecoveryStatus {
        match self.phone.node().words_recovery_progress() {
            None => WordsRecoveryStatus {
                state: WordsRecoveryState::NotStarted,
                found: 0,
                needed: 0,
            },
            Some(p) => WordsRecoveryStatus {
                state: if p.needed > 0 && p.found >= usize::from(p.needed) {
                    WordsRecoveryState::Ready
                } else {
                    WordsRecoveryState::Collecting
                },
                found: p.found as u32,
                needed: u32::from(p.needed),
            },
        }
    }

    /// Recovery, inside the confirmed meeting with a friend: asks what the
    /// friend holds (the hold step). Run it after both have confirmed, within
    /// five minutes. Network command.
    ///
    /// Errors: `MeetingFailed` (no confirmed meeting, or time ran out),
    /// `RecoveryFailed` (the facts don't agree with the friends so far),
    /// `Failed`.
    pub async fn recovery_hold_in_meeting(&self) -> Result<(), FirlError> {
        let phone = self.phone.clone();
        run(async move {
            phone.words_meeting_hold().await?;
            Ok(())
        })
        .await
    }

    /// Recovery, inside the confirmed meeting with a friend: asks for its
    /// share, after its person unlocks. Returns `Waiting` while the friend
    /// hasn't answered (ask again in the same meeting), and `Found` once the
    /// share is in. Network command.
    ///
    /// Errors: as [`FirlNode::recovery_hold_in_meeting`].
    pub async fn recovery_ask_in_meeting(&self) -> Result<RecoveryAnswer, FirlError> {
        let phone = self.phone.clone();
        run(async move {
            let before = phone
                .node()
                .words_recovery_progress()
                .map_or(0, |p| p.found);
            let p = phone.words_meeting_ask().await?;
            Ok(if p.found > before {
                RecoveryAnswer::Found {
                    found: p.found as u32,
                }
            } else {
                RecoveryAnswer::Waiting
            })
        })
        .await
    }

    /// Asks one friend (met in person) for its copy and its share, after its
    /// person unlocks. Returns `Waiting` while the friend hasn't answered, and
    /// `Found` once its answer is saved. The saved answer is kept sealed until
    /// finish or cancel, so a restart doesn't lose it. Network command.
    ///
    /// Errors: `NotFound` (not a contact), `NotAllowed` (already found, or this
    /// friend holds no share for this account), `RecoveryFailed` (no recovery
    /// under way, or the friend refused), `Failed`.
    ///
    /// Stub: returns `Failed`.
    pub async fn ask_friend_for_recovery(
        &self,
        contact_id: String,
    ) -> Result<RecoveryAnswer, FirlError> {
        let _ = contact_id;
        Err(not_built_yet())
    }

    /// Finishes the words recovery once enough friends answered: rebuilds the
    /// secret, checks it against R (from the friends' copies of the
    /// RecoveryCert), erases the saved answers, and signs the move. It takes
    /// effect after 48 hours unless the old phone cancels. Network command.
    ///
    /// Errors: `RecoveryFailed` (fewer friends than needed; or the words don't
    /// match. Then the person meets the friends again, since a corrected word
    /// needs new answers, ADR 0069), `Failed`.
    ///
    /// Stub: returns `Failed`.
    pub async fn finish_words_recovery(&self) -> Result<(), FirlError> {
        let phone = self.phone.clone();
        run(async move {
            let now = (firl_node::driver::system_clock())();
            phone.node().words_recovery_move(now)?;
            Ok(())
        })
        .await
    }

    /// Saves the recovery under way, sealed under the owner's chip key (the
    /// person unlocks). Call it after each answer. Local command after the
    /// friend key.
    ///
    /// Errors: `RecoveryFailed` (no recovery under way), `Failed`, `UnlockNeeded`
    /// (surfaced when the chip answers; see `finish_key_op`).
    pub fn save_words_recovery(&self) -> Result<(), FirlError> {
        self.phone.node().words_recovery_save_wait()?;
        self.start_owner_ops()
    }

    /// Resumes a saved recovery after a restart, with the person's unlock:
    /// the words are not typed again. Local command after the friend key.
    ///
    /// Errors: `RecoveryFailed` (nothing saved), `Failed`.
    pub fn resume_words_recovery(&self) -> Result<(), FirlError> {
        self.phone.node().words_recovery_resume_wait()?;
        self.start_owner_ops()
    }

    /// Cancels the words recovery: erases the sealed words and the saved
    /// answers. Local command.
    pub fn cancel_words_recovery(&self) {
        self.phone.node().words_recovery_cancel();
    }
}

impl FirlNode {
    /// Starts the chip operations the node is waiting for: the owner's HMAC
    /// (sealing or opening the recovery), with the friend key's prompt.
    fn start_owner_ops(&self) -> Result<(), FirlError> {
        let key = lock_key(&self.friend_key)
            .clone()
            .ok_or(FirlError::Failed {
                reason: "no friend key attached".into(),
            })?;
        for (id, input) in self.phone.node().words_key_waits() {
            key.start_op(id, KeyOp::Hmac { input });
        }
        Ok(())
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

/// The friend key slot, whatever state a panicked holder left it in.
fn lock_key(
    slot: &std::sync::Mutex<Option<Arc<dyn FriendKey>>>,
) -> std::sync::MutexGuard<'_, Option<Arc<dyn FriendKey>>> {
    slot.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
