//! Recovery with words and friends (ADR 0069): the FFI surface the Android
//! app builds against. Built: the owner's setup (shape, words, enrolment,
//! finish, status), the friend's key making and answers, and the challenge
//! (tested in `tests/enrolment.rs`). Still stubs, returning `Failed` with
//! "not built yet (ADR 0069)": the new phone's recovery calls (ask a friend,
//! finish) and the dev-only friend count. The shapes here are the contract;
//! they may gain fields before the first release, but not change meaning
//! without a note in ADR 0069.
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

use crate::{now, run, FirlError, FirlNode, KeyError};
use firl_node::words::EnrolStep;
use std::sync::Arc;
use std::time::Duration;

/// How long enrolment waits for the owner's chip and the friend's answer.
const ENROL_WAIT: Duration = Duration::from_secs(120);
/// How often the chip's answer and the friend's answer are checked.
const CHIP_POLL: Duration = Duration::from_millis(100);
const ASK_POLL: Duration = Duration::from_millis(500);

/// The request id a key deletion is started with.
fn delete_op_id(key_id: &[u8]) -> String {
    let hex: String = key_id.iter().map(|b| format!("{b:02x}")).collect();
    format!("delete-{hex}")
}

/// The key id of a deletion request's id, if `id` is one.
fn delete_key_id(id: &str) -> Option<Vec<u8>> {
    let hex = id.strip_prefix("delete-")?;
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok())
        .collect()
}

fn lock_shape(
    slot: &std::sync::Mutex<Option<WordsShape>>,
) -> std::sync::MutexGuard<'_, Option<WordsShape>> {
    slot.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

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
    /// RSA: `message^d mod n` for a friend's request, 256 bytes big-endian
    /// (ADR 0069). `message` comes from the owner's blinded ask. Used on a
    /// friend's phone, under an unlock per use.
    RsaDecrypt {
        /// The blinded message, 256 bytes.
        message: Vec<u8>,
        /// The key to use: the friend's key for this owner's setup (opaque).
        key_id: Vec<u8>,
    },
    /// Makes this phone's RSA key for an enrolment (ADR 0069), with the
    /// attestation challenge set when the key is made. The output is the
    /// modulus (256 bytes, big-endian) followed by the attestation chain.
    /// Used on a friend's phone; the app starts it with
    /// [`FirlNode::start_friend_key_makes`].
    MakeRsa {
        /// The attestation challenge (32 bytes), from [`FirlNode::words_key_challenge`].
        challenge: Vec<u8>,
        /// The opaque id the key is named with (32 bytes); the app stores it
        /// with the key, and it is how the key is found again.
        key_id: Vec<u8>,
    },
    /// Deletes the key with this id (ADR 0069): an owner's key from a setup
    /// that was replaced. Output is empty. Used on a friend's phone; the app
    /// starts it with [`FirlNode::start_friend_key_deletes`].
    DeleteRsa {
        /// The opaque key id (32 bytes).
        key_id: Vec<u8>,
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
    /// Contacts that don't have this phone's recovery cert yet (ADR 0069).
    /// They can't follow a words move until they have it. The phone keeps
    /// handing it over while it is online; `0` when nothing is owed.
    pub contacts_without_cert: u32,
    /// This setup replaces an earlier one, which still works until enough
    /// new friends are enrolled: [`FirlNode::cancel_words_setup`] goes back.
    pub replacing: bool,
}

/// The words-move wait in a chat, as this phone can tell it (ADR 0069, K220).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum WordsChatWait {
    /// This phone isn't back in the chat yet, so it doesn't know the wait.
    NotInChat,
    /// No words move is waiting in the chat.
    None,
    /// A move waits, and nobody in the chat has been seen to sight it yet.
    AwaitingSighting,
    /// A move waits and can apply at `at` (unix seconds) on this phone.
    Until {
        /// Unix seconds.
        at: u64,
    },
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
    /// The move is signed and takes effect after 48 hours (`wait_ends_at`).
    Finished,
    /// The old phone cancelled the signed move: it won't take effect.
    Cancelled,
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
    /// When the 48-hour wait ends (Unix seconds), while the move waits
    /// (`Finished`) or was cancelled (`Cancelled`). `None` otherwise.
    pub wait_ends_at: Option<u64>,
    /// Why the saved recovery couldn't go on, after
    /// [`FirlNode::resume_words_recovery`]: the chip answers in the background,
    /// so it shows here. `None` when nothing failed.
    pub saved_problem: Option<SavedRecoveryProblem>,
}

/// Why a saved words recovery can't go on. It stays saved until the person
/// starts again ([`FirlNode::cancel_words_recovery`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SavedRecoveryProblem {
    /// An older version of firl saved it.
    OlderVersion,
    /// It can't be read any more.
    Damaged,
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

/// Whether a typed word is one of the 2,048 words (ADR 0069).
fn is_secret_word(word: &str) -> bool {
    firl_node::words::is_word(word)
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
    /// unknown or timed-out request is ignored. A failed operation keeps its
    /// wait (the app may ask again), except a failed key making, which is
    /// dropped (the owner asks again later).
    pub fn finish_key_op(&self, result: KeyOpResult) {
        let mut node = self.phone.node();
        let id = result.request_id;
        if result.error.is_some() {
            node.words_key_make_failed(&id);
            return;
        }
        let output = result.output;
        if let Some(key_id) = delete_key_id(&id) {
            // A key the app deleted (`DeleteRsa`).
            let _ = node.words_key_deleted(&key_id);
        } else if node.words_rsa_request(&id).is_some() {
            // A friend's RSA answer: y, 256 bytes.
            if let Ok(y) = <[u8; 256]>::try_from(output.as_slice()) {
                let _ = node.words_rsa_done(&id, y);
            }
        } else if node.words_key_makes().iter().any(|(m, _, _)| *m == id) {
            // A made key: the modulus, then the attestation.
            if output.len() > 256 {
                let (n, attestation) = output.split_at(256);
                let _ = node.words_key_made(&id, n.to_vec(), attestation.to_vec());
            } else {
                node.words_key_make_failed(&id);
            }
        } else if node.words_agree_point(&id).is_some() {
            if let Ok(x) = <[u8; 32]>::try_from(output.as_slice()) {
                let _ = node.words_agree_done(&id, x);
            }
        } else {
            let _ = node.words_key_done(&id, &output);
        }
    }

    /// Friend side: starts the key making for each enrolment this phone was
    /// asked for (ADR 0069). The app shows its unlock prompt, then reports the
    /// result with [`FirlNode::finish_key_op`]. Call it when a share request or
    /// an enrolment is waiting. Local command; returns at once.
    ///
    /// Errors: `Failed` (no friend key attached).
    pub fn start_friend_key_makes(&self) -> Result<(), FirlError> {
        let key = lock_key(&self.friend_key)
            .clone()
            .ok_or(FirlError::Failed {
                reason: "no friend key attached".into(),
            })?;
        let makes = self.phone.node().words_key_makes();
        for (id, challenge, key_id) in makes {
            key.start_op(
                id,
                KeyOp::MakeRsa {
                    challenge: challenge.to_vec(),
                    key_id: key_id.to_vec(),
                },
            );
        }
        Ok(())
    }

    /// Friend side: starts the deletion of each key this phone no longer uses
    /// (an owner's old key, once the new setup's share is stored). The app
    /// deletes it under its unlock and reports with [`FirlNode::finish_key_op`].
    /// Local command; returns at once.
    ///
    /// Errors: `Failed` (no friend key attached).
    pub fn start_friend_key_deletes(&self) -> Result<(), FirlError> {
        let key = lock_key(&self.friend_key)
            .clone()
            .ok_or(FirlError::Failed {
                reason: "no friend key attached".into(),
            })?;
        let keys = self.phone.node().words_keys_to_delete();
        for key_id in keys {
            key.start_op(delete_op_id(&key_id), KeyOp::DeleteRsa { key_id });
        }
        Ok(())
    }

    /// The attestation challenge a friend's key for this owner and this setup's
    /// salt is made with (ADR 0069), for the app's key making and its tests.
    /// A query: no I/O.
    ///
    /// Errors: `NotFound` (not a contact), `Failed` (the salt isn't 16 bytes).
    pub fn words_key_challenge(
        &self,
        owner_id: String,
        salt: Vec<u8>,
    ) -> Result<Vec<u8>, FirlError> {
        let owner = self.contact(&owner_id)?;
        let salt: [u8; 16] = salt.try_into().map_err(|_| FirlError::Failed {
            reason: "the salt is 16 bytes".into(),
        })?;
        Ok(self.phone.node().words_key_challenge(owner, &salt).to_vec())
    }

    /// Chooses how many friends hold a share and how many words the account
    /// uses, for the next [`FirlNode::begin_words_setup`]. A setup in progress
    /// keeps the shape it began with. Local command.
    ///
    /// Errors: `NotAllowed` (outside the range for this build: friends 3 to
    /// 5 and words 3 to 10 in release; dev builds also 2 friends, both needed).
    pub fn set_words_shape(&self, shape: WordsShape) -> Result<(), FirlError> {
        shape_allowed(shape)?;
        *lock_shape(&self.words_shape) = Some(shape);
        Ok(())
    }

    /// Makes the secret words for a new setup and returns them once (ADR 0069
    /// step 1). The phone keeps no copy of the words. Until the first friend
    /// is enrolled, calling it again makes new words and drops the old
    /// setup. With a setup that works, the new one replaces it (changing
    /// friends): the old one works until enough new friends are enrolled, see
    /// [`FirlNode::cancel_words_setup`]. The person must confirm the words before the first enrolment.
    ///
    /// Local command. Errors: `RecoveryFailed` (the setup can't be begun now,
    /// e.g. a recovery is under way), `Failed`.
    ///
    pub fn begin_words_setup(&self) -> Result<Vec<String>, FirlError> {
        if lock_key(&self.friend_key).is_none() {
            return Err(FirlError::Failed {
                reason: "no friend key attached".into(),
            });
        }
        let shape = self.words_shape_or_default();
        let words = self.phone.node().words_begin_setup(
            shape.friends_chosen as u8,
            shape.word_count as u8,
            now(),
        )?;
        // The secret is sealed under the owner's chip key once it answers.
        self.start_owner_ops()?;
        Ok(words)
    }

    /// Drops a replacement setup (changing friends, ADR 0069) that doesn't
    /// have enough friends yet, and goes back to the earlier one as it was.
    ///
    /// Local command. Errors: `RecoveryFailed` (no earlier setup to go back
    /// to, or the new one has taken over), `Failed`.
    pub fn cancel_words_setup(&self) -> Result<(), FirlError> {
        self.phone.node().words_cancel_setup()?;
        Ok(())
    }

    /// The shape in force, or the default (5 friends, 6 words) before one is
    /// chosen.
    fn words_shape_or_default(&self) -> WordsShape {
        lock_shape(&self.words_shape).unwrap_or(WordsShape {
            friends_chosen: 5,
            word_count: 6,
        })
    }

    /// The words-move wait in a chat, as this phone can tell it (ADR 0069,
    /// K220). Query, in memory, read only. A phone that isn't back in the
    /// chat yet gets `NotInChat`, and doesn't know the wait. `AwaitingSighting`
    /// means nobody in the chat has been seen to sight the move yet: the chat
    /// waits for someone to come online. `Until` is when this phone can apply
    /// it, in unix seconds; it can be later on another phone that saw it later.
    pub fn words_chat_wait(&self, chat_id: String) -> Result<WordsChatWait, FirlError> {
        let group = self.group(&chat_id)?;
        Ok(match self.phone.node().group_words_wait(group) {
            firl_node::WordsWait::NotInGroup => WordsChatWait::NotInChat,
            firl_node::WordsWait::None => WordsChatWait::None,
            firl_node::WordsWait::AwaitingSighting => WordsChatWait::AwaitingSighting,
            firl_node::WordsWait::Until(at) => WordsChatWait::Until { at },
        })
    }

    /// The state of words-and-friends recovery on this phone. Query, in memory.
    ///
    pub fn words_status(&self) -> WordsStatus {
        // One guard for both reads: the node's lock isn't re-entrant.
        let (progress, owed, replacing) = {
            let node = self.phone.node();
            (
                node.words_progress(),
                node.recovery_cert_owed().len() as u32,
                node.words_replacing(),
            )
        };
        match progress {
            None => WordsStatus {
                state: WordsState::NotSetUp,
                shape: self.words_shape_or_default(),
                friends_enrolled: 0,
                friends_needed: 3,
                enrolment_ends_at: None,
                contacts_without_cert: 0,
                replacing,
            },
            Some(p) => WordsStatus {
                state: if p.finished {
                    WordsState::Ready
                } else {
                    WordsState::Enrolling
                },
                shape: WordsShape {
                    friends_chosen: u32::from(p.chosen),
                    word_count: u32::from(p.words),
                },
                friends_enrolled: p.enrolled as u32,
                friends_needed: u32::from(p.needed),
                enrolment_ends_at: None,
                contacts_without_cert: owed,
                replacing,
            },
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
    pub async fn enrol_friend(
        &self,
        contact_id: String,
        words: Vec<String>,
    ) -> Result<(), FirlError> {
        let friend = self.contact(&contact_id)?;
        if lock_key(&self.friend_key).is_none() {
            return Err(FirlError::Failed {
                reason: "no friend key attached".into(),
            });
        }
        let phone = self.phone.clone();
        let op = phone.node().words_enrol_rsa(friend, &words)?;
        // The owner's chip seals the words for this friend first.
        self.start_owner_ops()?;
        run(async move {
            let end = std::time::Instant::now() + ENROL_WAIT;
            while phone.node().words_key_waits().iter().any(|(id, _)| *id == op) {
                if std::time::Instant::now() >= end {
                    return Err(FirlError::RecoveryFailed {
                        reason: "the owner's key didn't answer".into(),
                    });
                }
                tokio::time::sleep(CHIP_POLL).await;
            }
            loop {
                if phone.words_enrol_step().await? == EnrolStep::Stored {
                    return Ok(());
                }
                if std::time::Instant::now() >= end {
                    return Err(FirlError::RecoveryFailed {
                        reason: "the friend's phone is making its key, or hasn't answered: ask again in the same meeting".into(),
                    });
                }
                tokio::time::sleep(ASK_POLL).await;
            }
        })
        .await
    }

    /// Ends enrolment: erases the secret and the polynomial from this phone,
    /// and publishes R in the RecoveryCert (ADR 0069 step 5). Needs at least
    /// `friends_needed` friends enrolled. The person can call it early (with
    /// 3 or more); it ends by itself at `friends_chosen`, or at the backstop.
    ///
    /// Network command. Errors: `RecoveryFailed` (fewer than the needed number
    /// enrolled), `Failed`.
    ///
    pub async fn finish_enrolment(&self) -> Result<(), FirlError> {
        self.phone.node().words_end_enrolment()?;
        Ok(())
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
    pub fn answer_share_request(&self, id: String) -> Result<(), FirlError> {
        let op = {
            let node = self.phone.node();
            if let Some(point) = node.words_agree_point(&id) {
                KeyOp::Agree { point }
            } else if let Some((message, _n, key_id)) = node.words_rsa_request(&id) {
                KeyOp::RsaDecrypt { message, key_id }
            } else {
                return Err(FirlError::NotFound);
            }
        };
        let key = lock_key(&self.friend_key)
            .clone()
            .ok_or(FirlError::Failed {
                reason: "no friend key attached".into(),
            })?;
        key.start_op(id, op);
        Ok(())
    }

    /// Drops a request without answering, and makes the asker's next ask for
    /// it get an explicit refusal (ADR 0069). Local command. Unknown ids are
    /// ignored.
    pub fn decline_share_request(&self, id: String) {
        let _ = self.phone.node().words_decline_request(&id);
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
        let node = self.phone.node();
        let saved_problem = node.words_saved_problem().map(|p| match p {
            firl_node::words::SavedProblem::OlderVersion => SavedRecoveryProblem::OlderVersion,
            firl_node::words::SavedProblem::Damaged => SavedRecoveryProblem::Damaged,
        });
        match node.words_recovery_progress() {
            None => match node.words_pending_move(now()) {
                Some((ends, cancelled)) => WordsRecoveryStatus {
                    state: if cancelled {
                        WordsRecoveryState::Cancelled
                    } else {
                        WordsRecoveryState::Finished
                    },
                    found: 0,
                    needed: 0,
                    wait_ends_at: Some(ends),
                    saved_problem,
                },
                None => WordsRecoveryStatus {
                    state: WordsRecoveryState::NotStarted,
                    found: 0,
                    needed: 0,
                    wait_ends_at: None,
                    saved_problem,
                },
            },
            Some(p) => WordsRecoveryStatus {
                state: if p.needed > 0 && p.found >= usize::from(p.needed) {
                    WordsRecoveryState::Ready
                } else {
                    WordsRecoveryState::Collecting
                },
                found: p.found as u32,
                needed: u32::from(p.needed),
                wait_ends_at: None,
                saved_problem,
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

    /// Recovery: this friend has answered, so the meeting's words step is over
    /// and its keys are dropped (ADR 0069). They are dropped by themselves five
    /// minutes after both confirmed. Local command; harmless with no meeting.
    pub fn words_meeting_end(&self) {
        self.phone.node().words_meeting_end();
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
    pub async fn ask_friend_for_recovery(
        &self,
        contact_id: String,
    ) -> Result<RecoveryAnswer, FirlError> {
        let friend = self.contact(&contact_id)?;
        // The ask is only made to the friend this phone is confirmed with, in
        // person, now (the hold step and its meeting, ADR 0069).
        if self.phone.node().words_meeting_peer(now()) != Some(friend) {
            return Err(FirlError::NotAllowed {
                reason: "meet this friend in person first".into(),
            });
        }
        self.recovery_ask_in_meeting().await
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
            // Apart: the screen doesn't wait for the directory.
            tokio::spawn(async move { phone.publish_own_move().await });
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

/// Not exported to the app: internal helpers of the setup calls.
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

/// The fewest friends a setup may choose: 3, and 2 in dev builds only, so a
/// recovery can be tried with three phones (ADR 0069).
const FEWEST_FRIENDS: u32 = if cfg!(feature = "dev") { 2 } else { 3 };

/// Whether this build lets the person choose `shape`.
fn shape_allowed(shape: WordsShape) -> Result<(), FirlError> {
    if !(FEWEST_FRIENDS..=5).contains(&shape.friends_chosen) {
        return Err(FirlError::NotAllowed {
            reason: format!("friends must be {FEWEST_FRIENDS} to 5"),
        });
    }
    if !(3..=10).contains(&shape.word_count) {
        return Err(FirlError::NotAllowed {
            reason: "words must be 3 to 10".into(),
        });
    }
    Ok(())
}

#[cfg(test)]
mod shape_tests {
    use super::{shape_allowed, WordsShape};

    /// 🔒 Two friends is a dev-build choice: a release build refuses it, even
    /// if an app asked for it.
    #[test]
    fn two_friends_are_refused_in_a_release_build() {
        let shape = |friends_chosen| WordsShape {
            friends_chosen,
            word_count: 6,
        };
        assert_eq!(shape_allowed(shape(2)).is_ok(), cfg!(feature = "dev"));
        for n in [0, 1, 6] {
            assert!(shape_allowed(shape(n)).is_err());
        }
        for n in 3..=5 {
            assert!(shape_allowed(shape(n)).is_ok());
        }
    }
}

/// The friend key slot, whatever state a panicked holder left it in.
fn lock_key(
    slot: &std::sync::Mutex<Option<Arc<dyn FriendKey>>>,
) -> std::sync::MutexGuard<'_, Option<Arc<dyn FriendKey>>> {
    slot.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Whether typed words fit this phone's own setup (ADR 0069, the entry
/// screens). Nothing is stored or logged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SetupWordsFit {
    /// They are this setup's words.
    Fits,
    /// They aren't: wrong count, a word that isn't one, or wrong words.
    DoesNotFit,
    /// The person hasn't unlocked the key in time: ask again.
    UnlockNeeded,
}

/// How long the owner's chip has to answer a words check.
const CHECK_WAIT: Duration = Duration::from_secs(30);

#[uniffi::export]
impl FirlNode {
    /// Checks typed words against this phone's own setup, with the owner's
    /// chip (the person's unlock). Owner only: refused when this phone has no
    /// setup. Leaves nothing behind.
    pub async fn check_setup_words(&self, words: Vec<String>) -> Result<SetupWordsFit, FirlError> {
        let phone = self.phone.clone();
        if !phone.node().words_has_setup() {
            return Err(FirlError::Failed {
                reason: "this phone has no recovery words set up".into(),
            });
        }
        if phone.node().words_check_begin(&words).is_err() {
            // Wrong count or a word outside the list: nothing to unlock.
            return Ok(SetupWordsFit::DoesNotFit);
        }
        self.start_owner_ops()?;
        run(async move {
            let end = std::time::Instant::now() + CHECK_WAIT;
            loop {
                if let Some(fits) = phone.node().words_check_result() {
                    return Ok(if fits {
                        SetupWordsFit::Fits
                    } else {
                        SetupWordsFit::DoesNotFit
                    });
                }
                if std::time::Instant::now() >= end {
                    phone.node().words_check_cancel();
                    return Ok(SetupWordsFit::UnlockNeeded);
                }
                tokio::time::sleep(CHIP_POLL).await;
            }
        })
        .await
    }
}
