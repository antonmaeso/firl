//! # firl-ffi
//!
//! What the Kotlin app can call (ADR 0035, reviewed in roadmap 1.12): a thin
//! layer over `firl-node`. The app gets commands (methods that change
//! something), queries (methods that only read) and events (through an
//! [`EventListener`]), nothing else: no keys, records or sync. Ids are hex
//! text, records are plain data. No rules live here.
//!
//! ## Threads and blocking
//! - **Queries and local commands** (plain functions, not `suspend` in
//!   Kotlin) run on the caller's thread. They take the phone's lock and read
//!   or write the encrypted database: milliseconds, but they wait while the
//!   background work holds the lock. Call them off the UI thread.
//! - **Network commands** (`async`, `suspend` in Kotlin) run on this
//!   library's own threads, to the end: cancelling the coroutine that waits
//!   for one doesn't stop it halfway.
//! - **Events** come on one of this library's threads (see
//!   [`EventListener`]).
//!
//! ## Errors
//! Every command that can fail returns [`FirlError`] (`FirlException` in
//! Kotlin). Wrong input (an unknown or malformed id, a bad code) is an
//! error, never a crash. This crate has no `unwrap`/`expect` on a path Kotlin
//! can reach; a panic further down still can't cross into Kotlin: UniFFI
//! turns it into an `InternalException`, and inside [`FirlNode`]'s own
//! threads it becomes [`FirlError::Failed`].
//!
//! ## Dev only
//! Everything that opens a phone with software keys or meets by pasted codes
//! is behind the `dev` feature (ADR 0033): [`public_test_relay`],
//! `FirlNode::open_dev`, `meet_code`, `whose_code`, `meet`, `local_address`
//! and `reach_directly`. Without it the only constructor is
//! [`FirlNode::open`], with a hardware key whose attestation must pass (ADR
//! 0060); `scripts/check-test-codes.sh` checks that a release library holds
//! none of the dev ones.
//!
//! ## Logs
//! Nothing here logs. [`Message`]'s `Debug` leaves out the text; no type here
//! holds a secret key or a meeting code. Recovery words cross this layer
//! only as [`FirlNode::set_up_recovery`]'s result and as the input of
//! [`FirlNode::recover`] and [`check_recovery_words`]; they are never kept,
//! never in an error or a `Debug`. (One exception: if the app's
//! [`EventListener`] throws, Rust's panic hook prints that exception's
//! message to stderr.)

uniffi::setup_scaffolding!();

mod words_recovery;
pub use words_recovery::*;

use firl_node::driver::{Created, Driver};
use firl_node::host::{HardwareKeys, HardwareSigner, KeyCheck, Level, SignError};
use firl_node::meeting::MeetingView;
use firl_node::notes;
use firl_node::replica::ComposeError;
use firl_node::waiting_chat::{WaitProblem, WaitingChat};
use firl_node::watch::{self, Watcher};
use firl_node::Helper;
use firl_node::{ChatLine, GroupId, IrohNetHandle, Node, NodeError, PublicKey, Reject};
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;
use tokio::runtime::Runtime;
use tokio::task::JoinHandle;

/// The least time between two rounds of the same background work, so
/// something due again at once (a retry cut short) can't spin.
const LEAST_GAP: Duration = Duration::from_secs(2);

/// How long events wait after a change, so a sync storing many messages
/// one by one is reported in one go.
const SETTLE: Duration = Duration::from_millis(250);

/// When the background work first looks in the directory, after starting.
const DIRECTORY_FIRST: Duration = Duration::from_secs(10);

/// How often it looks in the directory after that (each friend at most
/// every 6 hours, `firl_node::driver`); every [`DIRECTORY_FIRST`] while a
/// recovered phone waits for the cards of friends who answered it.
const DIRECTORY_EVERY: Duration = Duration::from_secs(60);

/// Sleeps until `phone` changed after `seen`, or until `due` (unix
/// seconds), whichever comes first. Without `due`, only a change wakes it.
async fn until(phone: &Phone, seen: u64, due: Option<u64>) {
    let changed = phone.changes().after(seen);
    match due {
        Some(due) => {
            let wait = Duration::from_secs(due.saturating_sub(now()));
            let _ = tokio::time::timeout(wait, changed).await;
        }
        None => {
            changed.await;
        }
    }
}

/// This library's threads, started on first use. If the system can't start
/// them, opening a phone fails with [`FirlError::CannotStart`] instead of a
/// panic; once a [`FirlNode`] exists, they exist.
static RUNTIME: LazyLock<Result<Runtime, String>> =
    LazyLock::new(|| Runtime::new().map_err(|e| e.to_string()));

fn runtime() -> Result<&'static Runtime, FirlError> {
    RUNTIME.as_ref().map_err(|e| FirlError::CannotStart {
        reason: format!("no threads: {e}"),
    })
}

/// Runs `work` on this library's threads, to the end. A panic inside it
/// becomes [`FirlError::Failed`].
async fn run<T: Send + 'static>(
    work: impl Future<Output = Result<T, FirlError>> + Send + 'static,
) -> Result<T, FirlError> {
    runtime()?.spawn(work).await.unwrap_or_else(|e| {
        Err(FirlError::Failed {
            reason: e.to_string(),
        })
    })
}

/// Why a command failed (`FirlException` in Kotlin, one subclass per
/// variant). `reason` is for developers, not users: English, may change, and
/// never holds message text, keys or meeting codes (it may name people by
/// the names this phone shows for them, and a folder path).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum FirlError {
    /// The phone couldn't start (folder, database, network, or no threads).
    CannotStart {
        /// What went wrong.
        reason: String,
    },
    /// No contact or chat has this id, or the id isn't one this library
    /// gave out (ids are compared as given, lower-case hex). Also: an unsent
    /// message that was sent meanwhile, a malformed direct address.
    NotFound,
    /// The group rules don't allow it, e.g. two people haven't met.
    NotAllowed {
        /// Which rule.
        reason: String,
    },
    /// The meeting failed, e.g. the code expired.
    MeetingFailed {
        /// What went wrong.
        reason: String,
    },
    /// Someone's phone didn't answer, and only it can show whom they met.
    /// Try again when it's online.
    OutOfReach {
        /// The name this phone shows for them.
        who: String,
    },
    /// This phone must first get back its own earlier messages. It's
    /// catching up: try again soon.
    CatchingUp,
    /// The device key needs the person to unlock first. Show the unlock
    /// prompt, then try the same command again (ADR 0069).
    UnlockNeeded,
    /// Recovery couldn't be set up or begun: the words aren't valid (a
    /// typo), this phone isn't new and empty any more, recovery is already
    /// set up, or there is no directory ([`FirlNode::use_directory`]).
    RecoveryFailed {
        /// Why (never the words).
        reason: String,
    },
    /// The database or something inside failed. Nothing was sent.
    Failed {
        /// What went wrong.
        reason: String,
    },
}

impl std::fmt::Display for FirlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FirlError::CannotStart { reason } => write!(f, "can't start: {reason}"),
            FirlError::NotFound => f.write_str("not found"),
            FirlError::NotAllowed { reason } => write!(f, "not allowed: {reason}"),
            FirlError::MeetingFailed { reason } => write!(f, "meeting failed: {reason}"),
            FirlError::OutOfReach { who } => write!(f, "{who}'s phone can't be reached"),
            FirlError::CatchingUp => f.write_str("catching up, try again soon"),
            FirlError::UnlockNeeded => f.write_str("unlock needed"),
            FirlError::RecoveryFailed { reason } => write!(f, "recovery failed: {reason}"),
            FirlError::Failed { reason } => write!(f, "failed: {reason}"),
        }
    }
}

impl std::error::Error for FirlError {}

impl From<NodeError> for FirlError {
    fn from(e: NodeError) -> Self {
        let reason = e.to_string();
        match e {
            NodeError::Compose(_) | NodeError::TooLong => FirlError::NotAllowed { reason },
            NodeError::UnknownGroup | NodeError::NotAContact => FirlError::NotFound,
            NodeError::Meet(why) => FirlError::MeetingFailed { reason: why.into() },
            NodeError::Behind => FirlError::CatchingUp,
            NodeError::Recovery(why) => FirlError::RecoveryFailed { reason: why.into() },
            NodeError::Sign(SignError::NeedsAuth) => FirlError::UnlockNeeded,
            _ => FirlError::Failed { reason },
        }
    }
}

/// [`FirlError`] for `e`, naming the two people the rules are about.
fn explain(node: &Node, e: NodeError) -> FirlError {
    let reason = match &e {
        NodeError::Compose(ComposeError::Rules(Reject::HaveNotMet(a, b))) => {
            let me = node.id();
            let (a, b) = if *b == me { (b, a) } else { (a, b) };
            let who = if *a == me {
                "you".into()
            } else {
                person(node, a).name
            };
            format!("{who} and {} haven't met", person(node, b).name)
        }
        NodeError::Compose(ComposeError::Rules(Reject::AlreadyMember(a))) => {
            format!("{} is already in this chat", person(node, a).name)
        }
        NodeError::OutOfReach(k) => {
            let who = person(node, k).name;
            return FirlError::OutOfReach { who };
        }
        _ => return e.into(),
    };
    FirlError::NotAllowed { reason }
}

/// A person: this phone's owner, or someone met. A query result: read it
/// again after [`Event::ContactRenamed`].
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Person {
    /// Their public identity key, in hex (66 characters). Public, not a
    /// secret: the same on every phone.
    pub id: String,
    /// The name this phone shows for them: chosen here
    /// ([`FirlNode::rename_contact`]), the one they sent when you met (ADR
    /// 0065), or made from their key. Never sent to anyone.
    pub name: String,
    /// Is it this phone's owner?
    pub is_me: bool,
}

/// A chat: a group, usually of two or more (one can be started alone and
/// others added).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Chat {
    /// Its id, in hex. Pass it back as `chat_id`.
    pub id: String,
    /// Its name, or, when it was started without one, this phone's names for
    /// the others.
    pub name: String,
    /// Who is in it now.
    pub members: Vec<Person>,
    /// Is this phone's owner still in it? If not, it's read-only.
    pub active: bool,
    /// The last message: this phone's newest not sent yet, if there is one
    /// (K45), else the last sent.
    pub last: Option<Message>,
    /// How many of the others' messages haven't been read here.
    pub unread: u32,
    /// When the last message was sent or, without one, when something last
    /// happened here, in unix seconds.
    pub last_at: u64,
    /// Set while the chat isn't made yet (ADR 0064): the phones that can
    /// show two of its members met haven't answered. It is tried again by
    /// itself; its id starts `waiting-`.
    pub waiting: Option<ChatWaiting>,
}

/// A chat waiting to be made (ADR 0064).
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ChatWaiting {
    /// When it was started, in unix seconds.
    pub since: u64,
    /// Why it can't be made after all, in English (e.g. two of them never
    /// met); `None` while it is still being tried. Remove it with
    /// [`FirlNode::leave_chat`].
    pub problem: Option<String>,
}

/// A message in a chat. Its `Debug` leaves out the text (only whether there
/// is one), so a `{:?}` in a log can't show what people wrote. In Kotlin it is
/// a data class whose `toString()` does show the text: never log it (K60).
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct Message {
    /// Unique within its chat, the same on every phone. This phone's own
    /// messages not sent yet have ids starting `unsent-`, which change once
    /// sent.
    pub id: String,
    /// Who wrote it.
    pub author: Person,
    /// When they say they wrote it, in unix seconds (their clock).
    pub sent_at: u64,
    /// The text, or nothing if this phone has no key for it (yet). Message
    /// content: never log it.
    pub text: Option<String>,
    /// For this phone's own messages: whose phones have it.
    pub delivery: Option<Delivery>,
    /// For this phone's own messages not sent yet: why.
    pub unsent: Option<Unsent>,
}

impl std::fmt::Debug for Message {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = self.text.as_ref().map(|_| "<hidden>");
        f.debug_struct("Message")
            .field("id", &self.id)
            .field("author", &self.author)
            .field("sent_at", &self.sent_at)
            .field("text", &text)
            .field("delivery", &self.delivery)
            .field("unsent", &self.unsent)
            .finish()
    }
}

/// Why one of this phone's messages hasn't been sent yet (ADR 0042).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Unsent {
    /// Kept on this phone; it goes once the chat is caught up with, also
    /// after a restart.
    Queued,
    /// The chat refused it (e.g. the owner was removed meanwhile). It stays
    /// until [`FirlNode::discard_unsent`].
    Refused,
}

/// How far a message got: whose phones have it, not who read it. Only on
/// this phone's own sent messages.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Delivery {
    /// How many of the others' phones are known to have it.
    pub reached: u32,
    /// How many others are in the chat now.
    pub members: u32,
    /// The others whose phones have it.
    pub have: Vec<Person>,
    /// The others whose phones aren't known to have it yet.
    pub waiting: Vec<Person>,
    /// Those of `waiting` for whom a friend's phone keeps it until they are
    /// back (ADR 0043).
    pub with_friend: Vec<Person>,
}

/// What a contact said when asked to hold this phone's mail (ADR 0043).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum MailHelp {
    /// Not asked.
    NotAsked,
    /// Asked; they haven't answered.
    Asked,
    /// They hold it: friends can leave messages with them while this phone
    /// is away.
    Yes,
    /// They said no.
    No,
    /// They, or this phone's owner, stopped it.
    Stopped,
}

/// Holding mail between this phone and one contact, both ways
/// ([`FirlNode::mail_with`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct MailWith {
    /// Do they hold this phone's mail?
    pub they: MailHelp,
    /// They ask this phone to hold theirs, and the owner hasn't answered
    /// ([`FirlNode::answer_hold`]).
    pub asks_me: bool,
    /// This phone holds theirs.
    pub i_hold: bool,
}

/// What the owner allows when it comes to friends' mail
/// ([`FirlNode::mail_settings`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct MailSettings {
    /// May this phone hold and pass on friends' mail at all?
    pub on: bool,
    /// Most mail held for all friends together, in MiB (1 to 50). Each
    /// friend gets at most 1 MiB of it.
    pub total_mib: u32,
    /// The largest message held, sealed, in KiB: 1, 4 or 16.
    pub largest_kib: u32,
}

/// Most mail held for one friend.
const PER_FRIEND: u64 = 1 << 20;

/// What a [`Note`] says. A query result, part of [`FirlNode::notes`].
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum What {
    /// `by` started the chat.
    Started,
    /// `by` added this person.
    Added {
        /// Who.
        person: Person,
    },
    /// This person left, for whatever reason.
    Left {
        /// Who.
        person: Person,
    },
}

/// Something that happened in a chat, shown between its messages
/// ([`FirlNode::notes`]).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Note {
    /// Unique within its chat, also among its messages.
    pub id: String,
    /// Whose doing it was.
    pub by: Person,
    /// When they say it was, in unix seconds.
    pub at: u64,
    /// What happened.
    pub what: What,
    /// How many of the chat's messages come before it.
    pub place: u32,
}

/// Something changed, given to [`EventListener::on_event`]. Events say what
/// to read again; they are not a log to rebuild state from (the app's buffer
/// may drop some, `:core-bridge`). The watcher starts from what the phone
/// held when opened, so opening it doesn't announce old things.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum Event {
    /// A new contact.
    ContactAdded {
        /// Who.
        contact: Person,
    },
    /// Met someone who already was a contact.
    MetAgain {
        /// Who.
        contact: Person,
    },
    /// A contact got another name on this phone: names shown may be old.
    ContactRenamed {
        /// Who, with the new name.
        contact: Person,
    },
    /// A contact was removed, by this phone's owner or by them.
    ContactRemoved {
        /// Who.
        contact: Person,
    },
    /// A new chat: someone added this phone, or it started one.
    ChatAdded {
        /// The chat.
        chat: Chat,
    },
    /// Messages or members changed: read the chat again.
    ChatChanged {
        /// Its id.
        chat_id: String,
    },
    /// Someone else's message arrived. Once per message, and never for
    /// those already there when the phone was opened.
    MessageReceived {
        /// The chat's id.
        chat_id: String,
        /// The chat's name, so a notification needs no query.
        chat_name: String,
        /// The message.
        message: Message,
    },
    /// The meeting by touch changed (emoji to show, or the other person
    /// confirmed or cancelled): read [`FirlNode::meeting`] again.
    MeetingChanged,
    /// Someone asked, answered or stopped holding mail, here or there: read
    /// [`FirlNode::mail_with`] again.
    MailChanged {
        /// The other person.
        contact: Person,
    },
    /// An enrolment asks this phone for its friend key: call
    /// [`FirlNode::start_friend_key_makes`] (under the unlock), then
    /// [`FirlNode::finish_key_op`] with each result. Once per request.
    KeyNeeded,
}

/// One emoji of a meeting, with its name (to say aloud, or for screen
/// readers).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Emoji {
    /// The emoji itself.
    pub symbol: String,
    /// Its English name.
    pub name: String,
}

/// How far a meeting by touch is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum MeetingState {
    /// Both screens show the emoji: compare, then confirm or cancel.
    Comparing,
    /// Confirmed here; the other person hasn't yet.
    WaitingForThem,
    /// Both confirmed: a contact ([`Event::ContactAdded`] or
    /// [`Event::MetAgain`] follows).
    Met,
    /// One of them said it isn't them.
    Cancelled,
    /// Nobody confirmed in time (5 minutes).
    Expired,
}

/// A meeting by touch, after the handshake (ADR 0045): who, and the emoji
/// both screens must show. The emoji are for the screen only: never log
/// them.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct Meeting {
    /// Changes with every touch (to tell meetings apart).
    pub id: u64,
    /// The other person: their name on this phone, else the one they sent
    /// (ADR 0065), else one from their key.
    pub person: Person,
    /// The photo they sent, a JPEG of at most 32 KiB; empty if none. Only
    /// its size and first and last bytes are checked: decode it with the
    /// platform's image decoder, bounded.
    pub photo: Vec<u8>,
    /// The emoji to compare, in order (4).
    pub emoji: Vec<Emoji>,
    /// How far it is.
    pub state: MeetingState,
}

impl std::fmt::Debug for Meeting {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Meeting({}, {:?})", self.id, self.state)
    }
}

/// Where this phone is with recovery (ADR 0008, ADR 0047). A query result
/// of [`FirlNode::recovery`]; holds no word or key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum RecoveryState {
    /// No recovery words yet: losing this phone loses its identity.
    NotSetUp,
    /// Recovery words were made (or typed in a recovery that is over) at
    /// `since`, unix seconds. They can't be shown again: they aren't kept.
    SetUp {
        /// When.
        since: u64,
    },
    /// This phone is recovering an old identity since `since`: friends'
    /// phones are finding it (their [`Event::ContactAdded`] come one by one).
    /// Open for 30 days.
    Recovering {
        /// When it began, unix seconds.
        since: u64,
        /// The app was restarted before any friend's phone answered: type
        /// the words again ([`FirlNode::recover`]) so they can be answered.
        needs_words: bool,
    },
}

/// A move from this phone's key that the owner hasn't decided on yet (K153,
/// ADR 0063 part 7, ADR 0069 for words moves): [`FirlNode::pending_move`].
/// For a words move, `friends` is empty and `takes_effect_at` counts 48 hours
/// from when this phone first saw the move.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PendingMove {
    /// The phone the move takes this key to.
    pub new_phone: Person,
    /// The friends who signed it.
    pub friends: Vec<Person>,
    /// When it takes effect if nothing is cancelled (unix seconds).
    pub takes_effect_at: u64,
}

/// Three Amigos recovery on a new phone (ADR 0063): [`FirlNode::lost_phone`].
/// Holds no key or secret: people and their ids.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LostPhone {
    /// The identity lost (the phone being replaced).
    pub lost: Person,
    /// Its chosen recovery friends (those not met yet have no name here).
    pub friends: Vec<Person>,
    /// How many of them must vouch.
    pub needed: u32,
    /// The ids of those chosen to vouch ([`FirlNode::choose_vouchers`]).
    pub vouchers: Vec<String>,
    /// The ids of those who vouched.
    pub signed: Vec<String>,
    /// Every voucher signed: contacts follow this phone after 48 hours.
    pub done: bool,
}

/// Recovery on this phone: [`FirlNode::recovery`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct RecoveryStatus {
    /// Set up, recovering, or neither.
    pub state: RecoveryState,
    /// Could this phone still recover an old identity? Only while nobody
    /// knows it (no contacts or chats yet).
    pub can_recover: bool,
    /// Is a directory in use ([`FirlNode::use_directory`])? Without one a
    /// recovery can't begin and moved friends aren't found.
    pub has_directory: bool,
}

/// How far typed recovery words are ([`check_recovery_words`]). Holds no
/// word.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct WordsCheck {
    /// How many words were typed.
    pub count: u32,
    /// Which of them (from 1) aren't recovery words (a typo).
    pub unknown: Vec<u32>,
    /// Exactly 24 recovery words that add up: a recovery accepts them.
    pub valid: bool,
}

/// Checks typed recovery words word by word, for a screen to show while
/// they're typed: how many, which aren't recovery words, and whether all
/// 24 add up (their checksum). Case and extra spaces don't matter.
///
/// Query, no I/O, keeps nothing; in every build. Can't fail. The words are
/// a secret: don't log them.
#[uniffi::export]
pub fn check_recovery_words(words: String) -> WordsCheck {
    let c = firl_node::check_recovery_words(&words);
    WordsCheck {
        count: c.count as u32,
        unknown: c.unknown.into_iter().map(|i| i as u32).collect(),
        valid: c.valid,
    }
}

fn meeting(node: &Node, v: MeetingView) -> Meeting {
    use firl_node::meeting::MeetingState as S;
    let mut person = person(node, &v.who);
    person.name = v.name;
    Meeting {
        id: v.id,
        person,
        photo: v.photo,
        emoji: firl_node::meeting::emoji::show(&v.emoji)
            .iter()
            .map(|(symbol, name)| Emoji {
                symbol: symbol.to_string(),
                name: name.to_string(),
            })
            .collect(),
        state: match v.state {
            S::Comparing => MeetingState::Comparing,
            S::WaitingForThem => MeetingState::WaitingForThem,
            S::Met => MeetingState::Met,
            S::Cancelled => MeetingState::Cancelled,
            S::Expired => MeetingState::Expired,
        },
    }
}

fn now() -> u64 {
    (firl_node::driver::system_clock())()
}

/// Receives events (a callback the app implements; `start` takes it).
///
/// Threads: called one event at a time, on one of this library's threads,
/// with no lock held, so it may call [`FirlNode`] back. Hand the event over
/// and return quickly: later events wait for it. If it throws, that event is
/// lost and the next ones still come (`aThrowingListenerKeepsGettingEvents`).
#[uniffi::export(with_foreign)]
pub trait EventListener: Send + Sync {
    /// Something changed.
    fn on_event(&self, event: Event);
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn person(node: &Node, key: &PublicKey) -> Person {
    let is_me = *key == node.id();
    let name = match node.name_of(*key) {
        Some(name) => name.to_string(),
        None if is_me => "me".into(),
        None => format!("unknown-{}", hex(&key.as_bytes()[1..5])),
    };
    Person {
        id: hex(key.as_bytes()),
        name,
        is_me,
    }
}

/// The chat's name, or who it is with when it was started without one. That
/// is put together on each phone, from its own names for people.
fn chat_name(node: &Node, id: GroupId, given: Option<&str>) -> String {
    match given.unwrap_or_default().trim() {
        "" => {
            let with = node.company(id);
            let names: Vec<String> = with.iter().map(|k| person(node, k).name).collect();
            names.join(", ")
        }
        given => given.to_string(),
    }
}

fn chat(node: &mut Node, id: GroupId) -> Option<Chat> {
    let me = node.id();
    // An empty copy while a first sync runs isn't a chat yet.
    if !node.group(id)?.was_named(me) {
        return None;
    }
    let summary = node.summary(id).ok()?;
    let node = &*node;
    let g = node.group(id)?;
    Some(Chat {
        id: hex(&id.0),
        name: chat_name(node, id, g.name()),
        members: g.active_members().iter().map(|k| person(node, k)).collect(),
        active: g.is_active(me),
        // One not sent yet is newer than any sent (K45).
        last: match summary.unsent {
            Some(u) => Some(unsent_message(node, u)),
            None => summary
                .last
                .map(|l| message(node, id, &node.reached(id), l)),
        },
        unread: summary.unread,
        last_at: summary.at,
        waiting: None,
    })
}

const WAITING: &str = "waiting-";

/// A waiting chat (ADR 0064) as the app shows it.
fn waiting_chat(node: &Node, w: &WaitingChat) -> Chat {
    let names = |k: &PublicKey| person(node, k).name;
    Chat {
        id: format!("{WAITING}{}", w.n),
        name: if w.name.is_empty() {
            w.members.iter().map(names).collect::<Vec<_>>().join(", ")
        } else {
            w.name.clone()
        },
        members: w.members.iter().map(|k| person(node, k)).collect(),
        active: true,
        last: None,
        unread: 0,
        last_at: w.since,
        waiting: Some(ChatWaiting {
            since: w.since,
            problem: w.problem.map(|p| match p {
                WaitProblem::NotMet(a, b) => format!("{} and {} haven't met", names(&a), names(&b)),
                WaitProblem::NotAContact(a) => format!("{} is no longer a contact", names(&a)),
            }),
        }),
    }
}

/// The number of a `waiting-` chat id.
fn waiting_number(chat_id: &str) -> Option<u64> {
    chat_id.strip_prefix(WAITING)?.parse().ok()
}

/// `reached`: [`Node::reached`] of the message's `group`.
fn message(
    node: &Node,
    group: GroupId,
    reached: &BTreeMap<PublicKey, u64>,
    line: ChatLine,
) -> Message {
    let author = person(node, &line.author);
    let delivery = author.is_me.then(|| {
        let (have, waiting): (Vec<_>, Vec<_>) = reached.iter().partition(|(_, n)| **n >= line.seq);
        let people = |all: Vec<(&PublicKey, &u64)>| -> Vec<Person> {
            all.into_iter().map(|(k, _)| person(node, k)).collect()
        };
        let with_friend = match waiting.is_empty() {
            true => BTreeSet::new(),
            false => node.with_a_friend(group, line.seq, now()),
        };
        let kept = waiting
            .iter()
            .copied()
            .filter(|(k, _)| with_friend.contains(k));
        Delivery {
            with_friend: people(kept.collect()),
            reached: have.len() as u32,
            members: reached.len() as u32,
            have: people(have),
            waiting: people(waiting),
        }
    });
    Message {
        id: format!("{}-{}", author.id, line.seq),
        author,
        sent_at: line.sent_at,
        text: line.text,
        delivery,
        unsent: None,
    }
}

/// The id of unsent message `n`: never the same as a sent one's.
fn unsent_id(n: u64) -> String {
    format!("unsent-{n}")
}

fn unsent_message(node: &Node, u: firl_node::Unsent) -> Message {
    Message {
        id: unsent_id(u.n),
        author: person(node, &node.id()),
        sent_at: u.at,
        text: Some(u.text),
        delivery: None,
        unsent: Some(if u.refused {
            Unsent::Refused
        } else {
            Unsent::Queued
        }),
    }
}

/// A note's id. Some who left have no message of their own: theirs is the
/// message that added someone (K31), which has a note too, so it says who.
fn note_id(n: &notes::Note) -> String {
    let id = format!("{}-{}", hex(n.author.as_bytes()), n.seq);
    match n.what {
        notes::What::Left(who) => format!("{id}-{}", hex(who.as_bytes())),
        _ => id,
    }
}

fn note(node: &Node, n: notes::Note) -> Note {
    let by = person(node, &n.author);
    let person = |k| person(node, &k);
    Note {
        id: note_id(&n),
        by,
        at: n.sent_at,
        what: match n.what {
            notes::What::Started => What::Started,
            notes::What::Added(k) => What::Added { person: person(k) },
            notes::What::Left(k) => What::Left { person: person(k) },
        },
        place: n.place as u32,
    }
}

fn event(node: &mut Node, e: watch::Event) -> Option<Event> {
    Some(match e {
        watch::Event::ContactAdded(k) => Event::ContactAdded {
            contact: person(node, &k),
        },
        watch::Event::MetAgain(k) => Event::MetAgain {
            contact: person(node, &k),
        },
        watch::Event::ContactRenamed(k) => Event::ContactRenamed {
            contact: person(node, &k),
        },
        watch::Event::ContactRemoved(k) => Event::ContactRemoved {
            contact: person(node, &k),
        },
        watch::Event::ChatAdded(g) => Event::ChatAdded {
            chat: chat(node, g)?,
        },
        watch::Event::ChatChanged(g) => Event::ChatChanged { chat_id: hex(&g.0) },
        watch::Event::MessageReceived(g, line) => Event::MessageReceived {
            chat_id: hex(&g.0),
            chat_name: chat_name(node, g, node.group(g)?.name()),
            message: message(node, g, &node.reached(g), line),
        },
        watch::Event::MeetingChanged => Event::MeetingChanged,
        watch::Event::MailChanged(k) => Event::MailChanged {
            contact: person(node, &k),
        },
        watch::Event::KeyNeeded => Event::KeyNeeded,
        watch::Event::WaitingChatChanged(n) => Event::ChatChanged {
            chat_id: format!("{WAITING}{n}"),
        },
    })
}

type Phone = Arc<Driver<IrohNetHandle>>;

/// One running phone: the only object the app holds.
///
/// Thread-safe: any method may be called from any thread, also at the same
/// time. Open one per folder; [`FirlNode::stop`] it before opening the same
/// folder again. Opened with [`FirlNode::open`] (hardware key, every build)
/// or `FirlNode::open_dev` (software key, dev builds).
#[derive(uniffi::Object)]
pub struct FirlNode {
    phone: Phone,
    runtime: &'static Runtime,
    watcher: Arc<Mutex<Watcher>>,
    background: Mutex<Vec<JoinHandle<()>>>,
    /// The friend key (ADR 0069), attached once after opening. Runs the
    /// recovery's chip operations (the owner's HMAC, a friend's ECDH).
    friend_key: Mutex<Option<Arc<dyn words_recovery::FriendKey>>>,
    /// The words shape chosen in Settings (None: the default, 5 friends, 6 words).
    words_shape: Mutex<Option<words_recovery::WordsShape>>,
    /// How the identity key fared under the release check (ADR 0060);
    /// none for dev phones with software keys.
    key_check: Option<KeyCheck>,
}

/// The phone's identity key in secure hardware, which the app holds
/// (Android Keystore, `:platform-android`; ADR 0060). The core asks it for
/// the public key and the attestation once, when the phone opens, and for
/// signatures whenever it signs (a meeting's confirmation, a message, a new
/// address).
///
/// Threads: `sign` is called on one of this library's threads, with the
/// phone's lock held: answer without waiting for the person. If the key
/// needs them to unlock first, throw `KeyException.NeedsAuth` (and show
/// the prompt elsewhere); the core tries again later.
#[uniffi::export(with_foreign)]
pub trait HardwareKey: Send + Sync {
    /// The P-256 public key, SEC1 (65 bytes uncompressed, or 33 compressed).
    fn public_key(&self) -> Vec<u8>;
    /// The key's attestation certificate chain, leaf first, DER each;
    /// empty if there is none (a dev build on an emulator).
    fn attestation_chain(&self) -> Vec<Vec<u8>>;
    /// ECDSA over SHA-256 of `message` (`SHA256withECDSA`), DER encoded.
    fn sign(&self, message: Vec<u8>) -> Result<Vec<u8>, KeyError>;
}

/// Why the [`HardwareKey`] didn't sign (`KeyException` in Kotlin).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Error)]
pub enum KeyError {
    /// The person must unlock first (the reuse window ran out).
    NeedsAuth,
    /// The person dismissed the prompt.
    Cancelled,
    /// The key no longer works; the identity must be recovered.
    KeyInvalidated,
    /// The keystore failed for another reason.
    Unavailable,
}

impl std::fmt::Display for KeyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            KeyError::NeedsAuth => "unlock needed",
            KeyError::Cancelled => "cancelled",
            KeyError::KeyInvalidated => "key invalidated",
            KeyError::Unavailable => "keystore unavailable",
        })
    }
}

impl std::error::Error for KeyError {}

impl From<uniffi::UnexpectedUniFFICallbackError> for KeyError {
    fn from(_: uniffi::UnexpectedUniFFICallbackError) -> Self {
        KeyError::Unavailable
    }
}

impl From<KeyError> for SignError {
    fn from(e: KeyError) -> Self {
        match e {
            KeyError::NeedsAuth => SignError::NeedsAuth,
            KeyError::Cancelled => SignError::Cancelled,
            KeyError::KeyInvalidated => SignError::KeyInvalidated,
            KeyError::Unavailable => SignError::Unavailable,
        }
    }
}

/// Where the identity key lives, as its attestation shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum KeyLevel {
    /// A separate secure chip.
    StrongBox,
    /// The phone's Trusted Execution Environment.
    TrustedEnvironment,
    /// Not shown by a passing attestation (software, or unknown).
    Unproven,
}

/// How well this phone's identity key is protected: what the release
/// check (ADR 0060) says about it. A query result for the settings screen.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct KeyProtection {
    /// Where the key lives (as attested).
    pub level: KeyLevel,
    /// Did the attestation pass the check other phones make at a meeting?
    /// (Always true on a release phone: it doesn't open otherwise.)
    pub attested: bool,
    /// The root the chain ends in, if it passed.
    pub root: Option<String>,
    /// Why it didn't pass, in English, if it didn't.
    pub problem: Option<String>,
    /// The software key of a dev phone (`openDev`).
    pub software: bool,
}

fn protection(check: Option<&KeyCheck>) -> KeyProtection {
    match check {
        None => KeyProtection {
            level: KeyLevel::Unproven,
            attested: false,
            root: None,
            problem: Some("a dev phone with a software key".into()),
            software: true,
        },
        Some(Ok(v)) => KeyProtection {
            level: match v.level {
                Level::StrongBox => KeyLevel::StrongBox,
                Level::TrustedEnvironment => KeyLevel::TrustedEnvironment,
                Level::Software => KeyLevel::Unproven,
            },
            attested: true,
            root: Some(v.root.clone()),
            problem: None,
            software: false,
        },
        Some(Err(why)) => KeyProtection {
            level: KeyLevel::Unproven,
            attested: false,
            root: None,
            problem: Some(why.reason().into()),
            software: false,
        },
    }
}

impl FirlNode {
    /// Is `id` a chat still waiting to be made (ADR 0064)?
    fn is_waiting(&self, id: &str) -> bool {
        waiting_number(id).is_some_and(|n| self.phone.node().waiting_chat(n).is_some())
    }

    fn group(&self, id: &str) -> Result<GroupId, FirlError> {
        let node = self.phone.node();
        let found = node.groups().map(|(g, _)| *g).find(|g| hex(&g.0) == id);
        found.ok_or(FirlError::NotFound)
    }

    fn contact(&self, id: &str) -> Result<PublicKey, FirlError> {
        let node = self.phone.node();
        let found = node
            .contacts()
            .map(|c| c.id())
            .find(|k| hex(k.as_bytes()) == id);
        found.ok_or(FirlError::NotFound)
    }
}

#[uniffi::export]
impl FirlNode {
    /// Opens (or creates) the phone kept in `folder`, with its identity
    /// key in secure hardware (ADR 0060). `storage_key`: 32 random bytes
    /// the app keeps wrapped by a hardware key (`DbKeyProvider`); the
    /// database, pickle and endpoint keys are made from them. `relay`: a
    /// relay URL, or none for iroh's default; `relay_only` (dev builds
    /// only) never connects directly.
    ///
    /// A release library refuses a key whose attestation doesn't pass
    /// (software, unlocked bootloader, another app, …) with `CannotStart`,
    /// and then asks every phone met for the same; a dev library opens with
    /// any key and meets without ([`FirlNode::key_protection`] says how the
    /// key would fare).
    ///
    /// Constructor (`suspend`), on this library's threads: asks `key` for
    /// its public key and chain, opens the database and the network.
    /// Doesn't start the background work: call [`FirlNode::start`].
    /// Errors: `CannotStart` (key, storage key, folder, database, network,
    /// threads).
    #[uniffi::constructor]
    pub async fn open(
        folder: String,
        key: Arc<dyn HardwareKey>,
        storage_key: Vec<u8>,
        relay: Option<String>,
        relay_only: bool,
    ) -> Result<Arc<Self>, FirlError> {
        let cannot = |reason: String| FirlError::CannotStart { reason };
        let storage_key: [u8; 32] = storage_key
            .try_into()
            .map_err(|_| cannot("the storage key must be 32 bytes".into()))?;
        run(async move {
            let chain = key.attestation_chain();
            let public = key.public_key();
            let signer = HardwareSigner::new(&public, move |m| {
                key.sign(m.to_vec()).map_err(SignError::from)
            })
            .map_err(|e| cannot(e.to_string()))?;
            let keys = HardwareKeys {
                signer: Arc::new(signer),
                chain,
                storage_key,
            };
            let folder = std::path::PathBuf::from(folder);
            let (phone, check) =
                firl_node::host::open_phone(&folder, keys, relay.as_deref(), relay_only)
                    .await
                    .map_err(|e| cannot(e.to_string()))?;
            let watcher = Watcher::new(&mut phone.node());
            Ok(Arc::new(FirlNode {
                phone,
                runtime: runtime()?,
                watcher: Arc::new(Mutex::new(watcher)),
                background: Mutex::default(),
                friend_key: Mutex::default(),
                words_shape: Mutex::default(),
                key_check: Some(check),
            }))
        })
        .await
    }

    /// How well this phone's identity key is protected (ADR 0060), for the
    /// settings screen.
    ///
    /// Query, no I/O (the check ran when the phone opened). Can't fail.
    pub fn key_protection(&self) -> KeyProtection {
        protection(self.key_check.as_ref())
    }

    /// This phone's owner.
    ///
    /// Query: reads the database, on the caller's thread (not the UI one).
    /// Can't fail.
    pub fn me(&self) -> Person {
        let node = self.phone.node();
        person(&node, &node.id())
    }

    /// Everyone met and not removed, in no particular order.
    ///
    /// Query: reads the database, on the caller's thread (not the UI one).
    /// Can't fail.
    pub fn contacts(&self) -> Vec<Person> {
        let node = self.phone.node();
        node.contacts().map(|c| person(&node, &c.id())).collect()
    }

    /// Calls a contact `name` on this phone only; blank gives back the name
    /// from their key. Returns the name as kept (trimmed).
    ///
    /// Local command: writes the database on the caller's thread; nothing is
    /// sent. [`Event::ContactRenamed`] follows. Errors: `NotFound` (not a
    /// contact), `Failed` (database).
    pub fn rename_contact(&self, contact_id: String, name: String) -> Result<String, FirlError> {
        let contact = self.contact(&contact_id)?;
        Ok(self.phone.node().rename(contact, &name)?)
    }

    /// The photo a contact sent when you last met (ADR 0065): a JPEG of at
    /// most 32 KiB, or none. Read it again after [`Event::ContactAdded`]
    /// and [`Event::MetAgain`].
    ///
    /// Query, in memory, on the caller's thread. Errors: `NotFound` (not a
    /// contact).
    pub fn photo(&self, contact_id: String) -> Result<Option<Vec<u8>>, FirlError> {
        let contact = self.contact(&contact_id)?;
        Ok(self.phone.node().photo_of(contact).map(<[u8]>::to_vec))
    }

    /// The owner's name and photo, sent to the other person at every
    /// meeting from now on (ADR 0065): they're what the other screen shows
    /// next to the emoji, and the new contact's name there. Blank `name`
    /// sends none; `photo` is a JPEG of at most 32 KiB, or empty. Kept in
    /// memory only: set them each time the phone opens, and when they
    /// change.
    ///
    /// Local command, in memory, on the caller's thread. Errors:
    /// `NotAllowed` (the photo is larger than 32 KiB or not a JPEG).
    pub fn set_profile(&self, name: String, photo: Vec<u8>) -> Result<(), FirlError> {
        self.phone
            .node()
            .set_profile(&name, photo)
            .map_err(|e| match e {
                NodeError::Meet(why) => FirlError::NotAllowed { reason: why.into() },
                other => other.into(),
            })
    }

    /// Removes a contact and leaves every chat shared with them (ADR 0005).
    /// Only meeting again undoes it.
    ///
    /// Local command: writes the database on the caller's thread and returns;
    /// works without a network, the others hear in the background when
    /// they're in reach. Errors: `NotFound`, `NotAllowed`, `Failed`.
    pub fn remove_contact(&self, contact_id: String) -> Result<(), FirlError> {
        let contact = self.contact(&contact_id)?;
        Ok(self.phone.unfriend(contact)?)
    }

    /// Every chat, in no particular order, also those left (read-only).
    ///
    /// Query: reads the database, on the caller's thread (not the UI one).
    /// Decrypts each chat's last message. Can't fail: a chat whose summary
    /// can't be read is left out (K62).
    pub fn chats(&self) -> Vec<Chat> {
        let mut node = self.phone.node();
        let groups: Vec<GroupId> = node.groups().map(|(g, _)| *g).collect();
        let mut all: Vec<Chat> = groups
            .into_iter()
            .filter_map(|g| chat(&mut node, g))
            .collect();
        all.extend(node.waiting_chats().map(|w| waiting_chat(&node, w)));
        all
    }

    /// The chat a waiting one (`waiting-` id, ADR 0064) became, once it is
    /// made: a screen showing it can move on. `None` while it waits, or for
    /// other ids. Query (in memory), on the caller's thread.
    pub fn made_chat(&self, chat_id: String) -> Option<String> {
        let n = waiting_number(&chat_id)?;
        self.phone.node().made_from_waiting(n).map(|g| hex(&g.0))
    }

    /// How far this phone's clock seems behind, in seconds, or `None`
    /// (K120): others' new messages are held back as from the future until
    /// it is right. Seen once two people's messages were held.
    ///
    /// Query (in memory), on the caller's thread.
    pub fn clock_behind_secs(&self) -> Option<u64> {
        self.phone.node().clock_behind(now())
    }

    /// A chat's messages, in the order every phone shows them, then this
    /// phone's own not sent yet, in the order written.
    ///
    /// Query: reads the database, on the caller's thread (not the UI one).
    /// Each message is decrypted once per start and then kept in memory
    /// (K39, ADR 0090). Errors: `NotFound`, `Failed`.
    pub fn messages(&self, chat_id: String) -> Result<Vec<Message>, FirlError> {
        if self.is_waiting(&chat_id) {
            return Ok(Vec::new());
        }
        let group = self.group(&chat_id)?;
        let mut node = self.phone.node();
        let lines = node.messages(group)?;
        let reached = node.reached(group);
        let mut all: Vec<Message> = lines
            .into_iter()
            .map(|l| message(&node, group, &reached, l))
            .collect();
        let unsent = node.unsent(group);
        all.extend(unsent.into_iter().map(|u| unsent_message(&node, u)));
        Ok(all)
    }

    /// What else happened in a chat: who started it, came and left. In
    /// order; each says after how many messages it belongs.
    ///
    /// Query: reads the database, on the caller's thread (not the UI one).
    /// Errors: `NotFound`, `Failed`.
    pub fn notes(&self, chat_id: String) -> Result<Vec<Note>, FirlError> {
        if self.is_waiting(&chat_id) {
            return Ok(Vec::new());
        }
        let group = self.group(&chat_id)?;
        let node = self.phone.node();
        let notes = node.notes(group)?;
        Ok(notes.into_iter().map(|n| note(&node, n)).collect())
    }

    /// The owner saw everything in this chat that can be read now: none of it
    /// counts as unread any more. Nobody is told.
    ///
    /// Local command: writes the database on the caller's thread. Errors:
    /// `NotFound`, `Failed`.
    pub fn mark_read(&self, chat_id: String) -> Result<(), FirlError> {
        if self.is_waiting(&chat_id) {
            return Ok(());
        }
        let group = self.group(&chat_id)?;
        Ok(self.phone.node().mark_read(group)?)
    }

    /// Starts a chat with contacts. Everyone must have met everyone. `name`
    /// goes to all of them; if blank, each phone shows its own names for the
    /// others. No contacts: a chat of one, others can be added.
    ///
    /// Network command (`suspend`): asks the contacts' phones who they met,
    /// on this library's threads. Errors: `NotFound` (an id isn't a
    /// contact), `NotAllowed` (two of them haven't met; `reason` names
    /// them), `OutOfReach` (a phone whose answer is needed is off),
    /// `CatchingUp`, `Failed`. On an error no chat appears.
    pub async fn create_chat(
        &self,
        name: String,
        contact_ids: Vec<String>,
    ) -> Result<Chat, FirlError> {
        let members = contact_ids
            .iter()
            .map(|c| self.contact(c))
            .collect::<Result<Vec<_>, _>>()?;
        let phone = self.phone.clone();
        run(async move {
            let made = phone.create_chat(&name, &members).await;
            match made.map_err(|e| explain(&phone.node(), e))? {
                Created::Made(g) => chat(&mut phone.node(), g).ok_or(FirlError::NotFound),
                Created::Waiting(n) => {
                    let node = phone.node();
                    let w = node.waiting_chat(n).ok_or(FirlError::NotFound)?;
                    Ok(waiting_chat(&node, w))
                }
            }
        })
        .await
    }

    /// Adds a contact to a chat. Everyone in it must have met them.
    ///
    /// Network command (`suspend`), like [`FirlNode::create_chat`], with the
    /// same errors (`NotAllowed` also if they're in it already).
    pub async fn add_member(&self, chat_id: String, contact_id: String) -> Result<(), FirlError> {
        let (group, newcomer) = (self.group(&chat_id)?, self.contact(&contact_id)?);
        let phone = self.phone.clone();
        run(async move {
            let added = phone.add_member(group, newcomer).await;
            added.map_err(|e| explain(&phone.node(), e))
        })
        .await
    }

    /// Leaves a chat. Its messages stay, read-only.
    ///
    /// Local command: writes the database on the caller's thread and returns;
    /// works without a network, the others hear in the background when
    /// they're in reach. Errors: `NotFound`, `NotAllowed` (left already),
    /// `Failed`.
    pub fn leave_chat(&self, chat_id: String) -> Result<(), FirlError> {
        if let Some(n) = waiting_number(&chat_id) {
            return self
                .phone
                .node()
                .cancel_waiting_chat(n)
                .map_err(|_| FirlError::NotFound);
        }
        let group = self.group(&chat_id)?;
        Ok(self.phone.leave(group)?)
    }

    /// Sends a message. Returns at once, also without a network: it's
    /// kept on this phone (shown as [`Unsent::Queued`]) and sent in the
    /// background once the chat is caught up with; whoever is away gets it
    /// when they're back (ADR 0042).
    ///
    /// Local command: writes the database on the caller's thread, then
    /// sending starts on this library's threads. Errors (nothing is kept):
    /// `NotFound`, `NotAllowed` (e.g. left the chat, or longer than 150
    /// words or 1,500 characters: K63), `Failed`. A refusal
    /// found later shows as [`Unsent::Refused`].
    pub fn send(&self, chat_id: String, text: String) -> Result<(), FirlError> {
        let group = self.group(&chat_id)?;
        self.phone.queue(group, &text)?;
        let phone = self.phone.clone();
        self.runtime.spawn(async move { phone.send_queued().await });
        Ok(())
    }

    /// Forgets one of this phone's messages that wasn't sent (yet), e.g. a
    /// refused one.
    ///
    /// Local command: writes the database on the caller's thread. Errors:
    /// `NotFound` (no such chat, not an `unsent-` id, or sent meanwhile),
    /// `Failed`.
    pub fn discard_unsent(&self, chat_id: String, message_id: String) -> Result<(), FirlError> {
        let group = self.group(&chat_id)?;
        let n = message_id
            .strip_prefix("unsent-")
            .and_then(|n| n.parse::<u64>().ok())
            .ok_or(FirlError::NotFound)?;
        match self.phone.node().discard_unsent(group, n)? {
            true => Ok(()),
            false => Err(FirlError::NotFound),
        }
    }

    /// Holding mail between this phone and a contact, both ways (ADR 0043).
    ///
    /// Query, in memory, on the caller's thread. Errors: `NotFound` (not a
    /// contact).
    pub fn mail_with(&self, contact_id: String) -> Result<MailWith, FirlError> {
        let contact = self.contact(&contact_id)?;
        let node = self.phone.node();
        let asks_me = node.hold_requests().any(|k| *k == contact);
        Ok(MailWith {
            they: match node.helper(contact) {
                None => MailHelp::NotAsked,
                Some(Helper::Asked) => MailHelp::Asked,
                Some(Helper::Yes { .. }) => MailHelp::Yes,
                Some(Helper::No) => MailHelp::No,
                Some(Helper::Ended { .. }) => MailHelp::Stopped,
            },
            asks_me,
            i_hold: node.holds_mail_for(contact),
        })
    }

    /// Contacts who ask this phone to hold their mail and wait for the
    /// owner's answer ([`FirlNode::answer_hold`]).
    ///
    /// Query: reads the database for the names, on the caller's thread.
    /// Can't fail.
    pub fn mail_requests(&self) -> Vec<Person> {
        let node = self.phone.node();
        node.hold_requests().map(|k| person(&node, k)).collect()
    }

    /// Asks a contact to hold this phone's mail while it is away. Their
    /// owner decides; [`Event::MailChanged`] tells. Asking again while they
    /// haven't answered, or hold it already, does nothing.
    ///
    /// Local command: writes the database on the caller's thread; they are
    /// told in the background, once in reach. Errors: `NotFound`,
    /// `OutOfReach` (nothing was ever exchanged with them yet), `Failed`.
    pub fn ask_to_hold(&self, contact_id: String) -> Result<(), FirlError> {
        let contact = self.contact(&contact_id)?;
        let mut node = self.phone.node();
        let asked = node.ask_to_hold(contact);
        asked.map(drop).map_err(|e| explain(&node, e))
    }

    /// Stops asking a contact, or has them stop holding this phone's mail.
    /// What they still have is picked up.
    ///
    /// Local command, like [`FirlNode::ask_to_hold`]. Errors: `NotFound`,
    /// `Failed`.
    pub fn stop_asking(&self, contact_id: String) -> Result<(), FirlError> {
        let contact = self.contact(&contact_id)?;
        self.phone.node().stop_asking(contact, now())?;
        Ok(())
    }

    /// The owner's answer to a contact who asked this phone to hold their
    /// mail. Only call it when the owner chose; without an ask it does
    /// nothing.
    ///
    /// Local command, like [`FirlNode::ask_to_hold`]. Errors: `NotFound`,
    /// `Failed`.
    pub fn answer_hold(&self, contact_id: String, yes: bool) -> Result<(), FirlError> {
        let contact = self.contact(&contact_id)?;
        self.phone.node().answer_hold(contact, yes)?;
        Ok(())
    }

    /// Stops holding a contact's mail; they are told. What this phone still
    /// has, they can pick up for 14 days.
    ///
    /// Local command, like [`FirlNode::ask_to_hold`]. Errors: `NotFound`,
    /// `Failed`.
    pub fn stop_holding(&self, contact_id: String) -> Result<(), FirlError> {
        let contact = self.contact(&contact_id)?;
        self.phone.node().stop_holding(contact)?;
        Ok(())
    }

    /// What this phone holds for friends at most, and whether at all.
    ///
    /// Query, in memory, on the caller's thread. Can't fail.
    pub fn mail_settings(&self) -> MailSettings {
        let node = self.phone.node();
        let limits = node.mail_limits();
        MailSettings {
            on: node.relays_for_friends(),
            total_mib: (limits.total_bytes() >> 20) as u32,
            largest_kib: (limits.max_blob() >> 10) as u32,
        }
    }

    /// Changes what this phone holds for friends. Turning it off stops
    /// holding for everyone (they are told, and must ask again); lower
    /// limits refuse new mail and delete none.
    ///
    /// Local command: writes the database on the caller's thread. Errors
    /// (nothing changes): `NotAllowed` (a size that isn't offered),
    /// `Failed`.
    pub fn set_mail_settings(&self, settings: MailSettings) -> Result<(), FirlError> {
        let total = u64::from(settings.total_mib) << 20;
        let largest = (settings.largest_kib as usize) << 10;
        let mut node = self.phone.node();
        node.set_mail_limits(total, PER_FRIEND.min(total), largest)?
            .map_err(|e| FirlError::NotAllowed {
                reason: format!("{e:?}"),
            })?;
        node.set_relay_for_friends(settings.on)?;
        Ok(())
    }

    /// What this phone gives in a touch (ADR 0045): a commitment to a
    /// one-time key, where to reach it, the time. Fresh each time; valid a
    /// minute, once. Hand it to the touch as it is; don't log it.
    ///
    /// Local command (in memory), on the caller's thread: replaces a
    /// meeting that hasn't reached the emoji. Errors: `MeetingFailed`
    /// (emoji are being compared: a touch now is refused; or no network
    /// yet).
    pub fn touch_offer(&self) -> Result<Vec<u8>, FirlError> {
        Ok(self.phone.node().touch_offer(now())?)
    }

    /// The touch gave the other phone's bytes. If this phone dials, runs
    /// the handshake and returns the meeting to show; otherwise none, and
    /// [`Event::MeetingChanged`] comes when the other phone's handshake
    /// arrives.
    ///
    /// Network command (`suspend`), on this library's threads. Errors:
    /// `MeetingFailed` (not a touch, expired, own, a meeting already shown,
    /// the other phone unreachable, or the handshake was tampered with:
    /// touch again), `Failed`.
    pub async fn touched(&self, theirs: Vec<u8>) -> Result<Option<Meeting>, FirlError> {
        let phone = self.phone.clone();
        run(async move {
            let shown = phone.touched(&theirs).await?;
            let node = phone.node();
            Ok(shown.map(|v| meeting(&node, v)))
        })
        .await
    }

    /// The meeting by touch on the screen, if any.
    ///
    /// Query, in memory, on the caller's thread. Can't fail.
    pub fn meeting(&self) -> Option<Meeting> {
        let node = self.phone.node();
        node.meeting(now()).map(|v| meeting(&node, v))
    }

    /// The owner compared the emoji and confirmed: signs and tells the
    /// other phone. Returns the new contact once both confirmed; none while
    /// the other still has to (their confirming completes it here too, with
    /// [`Event::ContactAdded`]). After a network error it can be tapped
    /// again.
    ///
    /// Network command (`suspend`), on this library's threads. Errors:
    /// `MeetingFailed` (no meeting, cancelled, time ran out, unreachable),
    /// `Failed`.
    pub async fn confirm_meeting(&self) -> Result<Option<Person>, FirlError> {
        let phone = self.phone.clone();
        run(async move {
            let met = phone.confirm_meeting().await?;
            let node = phone.node();
            Ok(met.map(|c| person(&node, &c.id())))
        })
        .await
    }

    /// The owner said it isn't them, or left the screen: the other phone is
    /// told, and nothing is kept.
    ///
    /// Network command (`suspend`), on this library's threads. Can't fail
    /// (an unreachable phone isn't told; its meeting runs out).
    pub async fn cancel_meeting(&self) {
        let phone = self.phone.clone();
        let _ = run(async move {
            phone.cancel_meeting().await;
            Ok(())
        })
        .await;
    }

    /// Makes recovery words for this phone (ADR 0008): 24 words, returned
    /// once and kept nowhere (only a public recovery key is kept). Show
    /// them (on a screen no screenshot can take), have them written down,
    /// then drop them. Friends met from now on can find this phone's
    /// successor; those met before learn it with the next proofs. Until
    /// the first meeting, calling it again makes new words that replace
    /// the old ones (e.g. they weren't written down).
    ///
    /// Local command: writes the database on the caller's thread. Errors:
    /// `RecoveryFailed` (set up already and someone may have the recovery
    /// key, or this phone is recovering: words can't be replaced then),
    /// `Failed`.
    pub fn set_up_recovery(&self) -> Result<Vec<String>, FirlError> {
        let mut node = self.phone.node();
        let words = node.set_up_recovery(now())?;
        Ok(words.split(' ').map(String::from).collect())
    }

    /// Recovers an old identity on this new phone from its 24 recovery
    /// words (ADR 0047): this phone's key takes the old one's place, and
    /// friends' phones find it through the directory, one by one, as they
    /// come online ([`Event::ContactAdded`] for each, then their chats). Old
    /// messages aren't recovered. The words are kept in memory only: after a
    /// restart, [`RecoveryState::Recovering`] says if they're needed again
    /// (typing them again resumes). A recovery not answered by anyone yet
    /// can be begun again with other words.
    ///
    /// Network command (`suspend`): publishes this phone's moved card, on
    /// this library's threads (a failed publish is tried again in the
    /// background). Errors: `RecoveryFailed` (the words aren't valid, this
    /// phone isn't new and empty, or no [`FirlNode::use_directory`] yet),
    /// `Failed`. The words are a secret: never in an error.
    pub async fn recover(&self, words: String) -> Result<(), FirlError> {
        if !self.phone.has_directory() {
            return Err(FirlError::RecoveryFailed {
                reason: "no directory to be found through".into(),
            });
        }
        let phone = self.phone.clone();
        run(async move { Ok(phone.recover(&words).await?) }).await
    }

    /// The friends this phone's owner chose to vouch for them if they lose
    /// it (Three Amigos recovery, ADR 0063). Empty if none.
    ///
    /// Query, in memory, on the caller's thread. Can't fail.
    pub fn recovery_friends(&self) -> Vec<Person> {
        let node = self.phone.node();
        node.recovery_friends()
            .iter()
            .map(|k| person(&node, k))
            .collect()
    }

    /// Chooses at least 3 contacts to vouch for this phone's owner if they
    /// lose it (ADR 0063). Shared with every group and contact; where a
    /// list was known before, the new one counts 48 hours later, so a thief
    /// can't swap in their own friends at once. `words`: this phone's 24
    /// recovery words if it has them (they stay valid), else none.
    ///
    /// Network command (`suspend`), on this library's threads. Errors:
    /// `NotFound` (not a contact), `RecoveryFailed` (fewer than 3, or the
    /// words are wrong or missing), `Failed`. The words are never kept.
    pub async fn choose_recovery_friends(
        &self,
        contact_ids: Vec<String>,
        words: Option<String>,
    ) -> Result<(), FirlError> {
        let friends = contact_ids
            .iter()
            .map(|id| self.contact(id))
            .collect::<Result<Vec<_>, _>>()?;
        let phone = self.phone.clone();
        run(async move {
            Ok(phone
                .choose_recovery_friends(&friends, words.as_deref())
                .await?)
        })
        .await
    }

    /// The owner says that `new_id`, a phone met just now, is the new phone
    /// of contact `lost_id`, who lost theirs (ADR 0063). It gets the lost
    /// phone's recovery cert and asks this phone to vouch; this phone signs
    /// only for that pair.
    ///
    /// Network command (`suspend`). Errors: `NotFound` (either isn't a
    /// contact), `RecoveryFailed` (this phone isn't one of their recovery
    /// friends, it vouched for another new phone of theirs in the last 30
    /// days, or the new phone can't be reached), `Failed`.
    pub async fn vouch_for(&self, new_id: String, lost_id: String) -> Result<(), FirlError> {
        let new = self.contact(&new_id)?;
        let lost = self.contact(&lost_id)?;
        let phone = self.phone.clone();
        run(async move { Ok(phone.vouch_for(new, lost).await?) }).await
    }

    /// On the old phone (K153): a move from this phone's key that is still
    /// waiting, if the owner hasn't decided on it. It covers a friends' move
    /// (`friends` lists the signers) and a words move (`friends` is empty,
    /// ADR 0069). `None` otherwise.
    ///
    /// Query, in memory, on the caller's thread. Can't fail.
    pub fn pending_move(&self) -> Option<PendingMove> {
        let node = self.phone.node();
        let m = node.pending_move_view()?;
        Some(PendingMove {
            new_phone: person(&node, &m.new),
            friends: m.friends.iter().map(|k| person(&node, k)).collect(),
            takes_effect_at: m.takes_effect_at,
        })
    }

    /// On the old phone (K153): the owner says the move is theirs (or
    /// doesn't mind). Nothing is cancelled; the question goes away, and it
    /// is not asked again for this same move. Friends' and words moves alike.
    ///
    /// Local command, saved at once. Errors: `Failed` (the store).
    pub fn keep_move(&self) -> Result<(), FirlError> {
        self.phone.node().keep_move().map_err(Into::into)
    }

    /// On the old phone (K153): the owner cancels the move, a friends' move
    /// or a words move alike (for a words move the friends list is empty).
    /// Signs the cancel with this phone's key, posts it into every group this phone
    /// shares, and publishes it next to the friends' cards, so contacts
    /// refuse the move. Returns how many groups got it.
    ///
    /// Network command (`suspend`). Errors: `RecoveryFailed` (no move to
    /// cancel, or it already took effect), `Failed`.
    pub async fn cancel_move(&self) -> Result<u32, FirlError> {
        let phone = self.phone.clone();
        run(async move { Ok(phone.cancel_move().await? as u32) }).await
    }

    /// On a new phone: the Three Amigos recovery under way, once a friend
    /// of the lost phone met it and said whose it is. `None` before.
    ///
    /// Query, in memory, on the caller's thread. Can't fail.
    pub fn lost_phone(&self) -> Option<LostPhone> {
        let node = self.phone.node();
        let l = node.lost_key()?;
        let ids = |ks: &[PublicKey]| ks.iter().map(|k| hex(k.as_bytes())).collect();
        Some(LostPhone {
            lost: person(&node, &l.key),
            friends: l.friends.iter().map(|k| person(&node, k)).collect(),
            needed: l.needed as u32,
            vouchers: ids(&l.vouchers),
            signed: ids(&l.signed),
            done: l.done,
        })
    }

    /// On a new phone: which of the lost phone's friends will vouch (at
    /// least [`LostPhone::needed`]); those met are asked at once, the
    /// others when met ([`FirlNode::ask_vouches`]).
    ///
    /// Network command (`suspend`). Errors: `NotFound` (not one of the
    /// lost phone's friends), `RecoveryFailed` (too few, or no recovery
    /// under way), `Failed`.
    pub async fn choose_vouchers(&self, friend_ids: Vec<String>) -> Result<(), FirlError> {
        let friends = {
            let node = self.phone.node();
            let l = node.lost_key().ok_or(FirlError::RecoveryFailed {
                reason: "meet one of their friends first".into(),
            })?;
            friend_ids
                .iter()
                .map(|id| {
                    l.friends
                        .iter()
                        .find(|k| hex(k.as_bytes()) == *id)
                        .copied()
                        .ok_or(FirlError::NotFound)
                })
                .collect::<Result<Vec<_>, _>>()?
        };
        let phone = self.phone.clone();
        run(async move { Ok(phone.choose_vouchers(&friends).await?) }).await
    }

    /// On a new phone: asks the chosen vouchers met so far to sign (call
    /// it after meeting one). Once all did, contacts of the lost phone
    /// find this one through the directory 48 hours later.
    ///
    /// Network command (`suspend`). Can't fail: who didn't answer is asked
    /// again at the next catch-up.
    pub async fn ask_vouches(&self) {
        let phone = self.phone.clone();
        let _ = run(async move {
            phone.ask_vouches().await;
            Ok(())
        })
        .await;
    }

    /// Recovery on this phone: set up or not, recovering, and whether it
    /// could still recover.
    ///
    /// Query, in memory, on the caller's thread. Can't fail.
    pub fn recovery(&self) -> RecoveryStatus {
        let node = self.phone.node();
        let now = now();
        let state = match (node.recovering_since(), node.recovery_cert()) {
            (Some(since), _) if node.recovering(now) => RecoveryState::Recovering {
                since,
                needs_words: node.recovery_needs_words(now),
            },
            (_, Some(cert)) => RecoveryState::SetUp {
                since: cert.body.created_at,
            },
            (_, None) => RecoveryState::NotSetUp,
        };
        RecoveryStatus {
            state,
            can_recover: node.can_recover(),
            has_directory: self.phone.has_directory(),
        }
    }

    /// Uses the public directory, the Mainline DHT (ADR 0047), to find
    /// friends who recovered on a new phone, and to be found after a
    /// recovery here. `bootstrap`: `host:port` of DHT nodes to join
    /// through (e.g. one on your own relay machine); empty for Mainline's
    /// usual ones. Call it once, before [`FirlNode::start`]; calling it
    /// again replaces the directory. [`FirlNode::start`] looks in it about
    /// every minute, and only for friends who can't be reached (each at most
    /// every 6 hours).
    ///
    /// Local command: returns at once. The DHT client (its own thread and a
    /// UDP socket) starts on this library's threads, as joining looks up
    /// the bootstrap nodes' names; [`FirlNode::recovery`]'s `has_directory`
    /// says when it's ready. If it can't start (no UDP socket), it stays
    /// false. Nothing is published or looked up yet. Can't fail.
    pub fn use_directory(&self, bootstrap: Vec<String>) {
        let phone = self.phone.clone();
        self.runtime.spawn_blocking(move || {
            let bootstrap = (!bootstrap.is_empty()).then_some(bootstrap);
            if let Ok(directory) = firl_node::directory::mainline(bootstrap.as_deref()) {
                phone.set_directory(directory);
            }
        });
    }

    /// Starts the background work (catching up, receiving, retrying,
    /// sending, and, with [`FirlNode::use_directory`], looking in the
    /// directory about every minute) and reports changes to `listener`.
    /// Calling it again replaces
    /// both; events already reported aren't repeated.
    ///
    /// Returns at once; the work runs on this library's threads until
    /// [`FirlNode::stop`] or the object is dropped. Can't fail. Without it
    /// nothing arrives, but commands still work.
    pub fn start(&self, listener: Arc<dyn EventListener>) {
        let mut background = self.background.lock().unwrap_or_else(|e| e.into_inner());
        for task in background.drain(..) {
            task.abort();
        }
        // Nothing runs on a timer (K39): each loop sleeps until the driver
        // says something changed or a try comes due. The count is taken
        // before each round, so a change during it or the gap isn't missed.
        let stepping = self.phone.clone();
        background.push(self.runtime.spawn(async move {
            loop {
                let seen = stepping.changes().seen();
                stepping.step().await;
                tokio::time::sleep(LEAST_GAP).await;
                let due = stepping.step_due();
                until(&stepping, seen, due).await;
            }
        }));
        // Apart, so waiting for someone who is away doesn't delay messages.
        let waking = self.phone.clone();
        background.push(self.runtime.spawn(async move { waking.catch_up().await }));
        let retrying = self.phone.clone();
        background.push(self.runtime.spawn(async move {
            loop {
                let seen = retrying.changes().seen();
                retrying.retry().await;
                tokio::time::sleep(LEAST_GAP).await;
                let due = retrying.retry_due();
                until(&retrying, seen, due).await;
            }
        }));
        // The directory (ADR 0047), apart too: a lookup can take a while.
        // First after the retries had a moment to reach everyone, so only
        // friends really out of reach are looked up.
        let finding = self.phone.clone();
        background.push(self.runtime.spawn(async move {
            tokio::time::sleep(DIRECTORY_FIRST).await;
            loop {
                finding.directory_round(false).await;
                // Someone handed this recovered phone its old key: their
                // card is due any moment, so look again soon.
                let soon = !finding.node().waiting().is_empty();
                let wait = if soon {
                    DIRECTORY_FIRST
                } else {
                    DIRECTORY_EVERY
                };
                tokio::time::sleep(wait).await;
            }
        }));
        let (phone, watcher) = (self.phone.clone(), self.watcher.clone());
        background.push(self.runtime.spawn(async move {
            loop {
                let seen = phone.changes().seen();
                let events: Vec<Event> = {
                    let mut node = phone.node();
                    let mut w = watcher.lock().unwrap_or_else(|e| e.into_inner());
                    let changes = w.changes(&mut node);
                    changes
                        .into_iter()
                        .filter_map(|e| event(&mut node, e))
                        .collect()
                };
                // No lock is held here: the listener may call back.
                for e in events {
                    // A crash in the app's code mustn't end all later events.
                    let call = std::panic::AssertUnwindSafe(|| listener.on_event(e));
                    let _ = std::panic::catch_unwind(call);
                }
                // Asleep until the next change (K39), then a moment more.
                phone.changes().after(seen).await;
                tokio::time::sleep(SETTLE).await;
            }
        }));
    }

    /// Asks everyone in reach for news now, and returns once they answered
    /// or a limit passed. For a phone that slept: while this process was
    /// stopped nobody could tell it anything. [`FirlNode::start`] does it too.
    ///
    /// Network command (`suspend`), on this library's threads; may take
    /// tens of seconds when people are away. Whoever doesn't answer is not
    /// an error: only `Failed` (something inside broke).
    pub async fn catch_up(&self) -> Result<(), FirlError> {
        let phone = self.phone.clone();
        run(async move {
            phone.catch_up().await;
            Ok(())
        })
        .await
    }

    /// Stops the background work and the network. Everything is already
    /// saved. Call it before opening the same folder again; afterwards only
    /// queries are useful (a message sent then stays queued until the folder
    /// is opened again).
    ///
    /// `suspend`: closes the network on this library's threads. Can't fail.
    pub async fn stop(&self) {
        for task in self
            .background
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain(..)
        {
            task.abort();
        }
        let phone = self.phone.clone();
        let _ = run(async move {
            phone.net().close().await;
            Ok(())
        })
        .await;
    }
}

impl Drop for FirlNode {
    fn drop(&mut self) {
        for task in self
            .background
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain(..)
        {
            task.abort();
        }
    }
}

/// **Dev only** (ADR 0040): the public relay to use unless the person chose
/// their own. Can't fail; no I/O.
#[cfg(feature = "dev")]
#[uniffi::export]
pub fn public_test_relay() -> String {
    firl_node::public_test_relay()
}

/// **Dev only**: what [`FirlNode::mail_monitor`] shows. Names, sizes and
/// times; never text or keys.
#[cfg(feature = "dev")]
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MailMonitor {
    /// Mail this phone holds, one line per friend.
    pub held: Vec<String>,
    /// This phone's messages and keys waiting for people who are away, one
    /// line per person.
    pub left: Vec<String>,
    /// How many deposits wait here to be passed on.
    pub to_pass: u32,
    /// The last 200 steps since the app started, newest first.
    pub steps: Vec<MailStep>,
}

/// **Dev only**: one step in [`MailMonitor`].
#[cfg(feature = "dev")]
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MailStep {
    /// When, in unix seconds (this phone's clock).
    pub at: u64,
    /// What happened, in English.
    pub what: String,
}

#[cfg(feature = "dev")]
fn letters(n: usize) -> String {
    match n {
        1 => "1 letter".into(),
        n => format!("{n} letters"),
    }
}

/// `step` in words, with this phone's names for people.
#[cfg(feature = "dev")]
fn step_text(node: &Node, step: firl_node::mail_log::Step) -> String {
    use firl_node::mail_log::{Refusal, Step as S};
    let n = |k: PublicKey| person(node, &k).name;
    match step {
        S::Kept { owner, from, bytes } => {
            let size = bytes >> 10;
            format!(
                "Kept {size} KB for {}, handed over by {}",
                n(owner),
                n(from)
            )
        }
        S::NoRoom { owner, from, why } => {
            let why = match why {
                Refusal::NotPadded => "not a padded size",
                Refusal::TooLarge => "larger than Settings allows",
                Refusal::TotalFull => "the space for all friends is full",
                Refusal::FriendFull => "this friend's space is full",
                Refusal::SenderFull => "this sender used their half",
            };
            format!("Refused mail for {} from {}: {why}", n(owner), n(from))
        }
        S::NotAgreed { from } => format!(
            "Refused mail from {}: it's for someone this phone doesn't hold mail for",
            n(from)
        ),
        S::Unusable { from } => format!("Refused mail from {}: can't open or save it", n(from)),
        S::PickedUp { owner, letters: l } => format!("{} picked up {}", n(owner), letters(l)),
        S::Expired { letters: l } => format!("Deleted {} nobody picked up", letters(l)),
        S::TookToPass { from, holder } => {
            format!("Took a letter from {} to pass on to {}", n(from), n(holder))
        }
        S::WouldNotPass { from, holder } => {
            format!("Didn't take a letter from {} for {}", n(from), n(holder))
        }
        S::Passed { from, holder, kept } => {
            let end = if kept { "kept it" } else { "didn't take it" };
            format!("Passed a letter from {} on: {} {end}", n(from), n(holder))
        }
        S::Sealed { to, letters: l } => format!("Sealed {} for {}, who is away", letters(l), n(to)),
        S::WithGoBetween { via, holder } => {
            format!("Gave a letter to {} to pass on to {}", n(via), n(holder))
        }
        S::Left { to, holder } => format!("{} keeps a letter for {}", n(holder), n(to)),
        S::NotTaken { to, holder } => format!("{} didn't take a letter for {}", n(holder), n(to)),
        S::Done { to, letters: l } => {
            format!("{} for {} no longer needed: delivered", letters(l), n(to))
        }
        S::Collected { holder, letters: l } => {
            format!("Picked up {} that {} kept", letters(l), n(holder))
        }
    }
}

/// **Dev only** (ADR 0033, feature `dev`): software keys and pasted codes.
/// None of this is in a release library (`scripts/check-test-codes.sh`).
#[cfg(feature = "dev")]
#[uniffi::export]
impl FirlNode {
    /// **Dev only**: how friend mailboxes are used on this phone (ADR
    /// 0043). A release app has no such list: the holder isn't shown whose
    /// mail comes and goes.
    ///
    /// Query, in memory, on the caller's thread. Can't fail.
    pub fn mail_monitor(&self) -> MailMonitor {
        let node = self.phone.node();
        let m = node.mail_monitor(now());
        let name = |k: &PublicKey| person(&node, k).name;
        MailMonitor {
            held: (m.held.iter())
                .map(|(k, h)| {
                    let kb = h.bytes >> 10;
                    format!("{}: {}, {kb} KB", name(k), letters(h.letters))
                })
                .collect(),
            left: (m.left.iter())
                .map(|(k, l)| {
                    let (kept, late) = (l.with_friends, l.expired);
                    let all = letters(l.letters);
                    format!("{}: {all}, {kept} with friends, {late} expired", name(k))
                })
                .collect(),
            to_pass: m.to_pass as u32,
            steps: (m.steps.into_iter().rev())
                .map(|(at, step)| MailStep {
                    at,
                    what: step_text(&node, step),
                })
                .collect(),
        }
    }

    /// **Dev only**: moves this phone's clock on by `hours` (ADR 0063 part
    /// 8), to try Three Amigos recovery without waiting days. Move every
    /// phone in the test on together; the 48-hour rule itself never
    /// changes. In memory: restarting the app puts the clock back.
    ///
    /// Local command. Can't fail.
    pub fn move_clock_on(&self, hours: u32) {
        firl_node::driver::dev_clock::move_on(u64::from(hours) * 3600);
    }

    /// **Dev only**: how many hours [`FirlNode::move_clock_on`] moved the
    /// clock on.
    ///
    /// Query. Can't fail.
    pub fn clock_ahead_hours(&self) -> u32 {
        (firl_node::driver::dev_clock::ahead() / 3600) as u32
    }

    /// **Dev only** (ADR 0066): from now on `n` friends (1 to 3) must vouch
    /// for a new phone, and that many can be chosen; 3 or anything else goes
    /// back to the rules (a majority of the chosen friends, at least 3).
    /// Every phone in a test must set the same number. In memory: the app
    /// sets it again at each start.
    ///
    /// Local command. Can't fail.
    pub fn set_vouches_needed(&self, n: u32) {
        firl_node::dev_vouches::set(n as usize);
    }

    /// **Dev only** (ADR 0066): how many friends must vouch, if
    /// [`FirlNode::set_vouches_needed`] lowered it; 3 (the rules) otherwise.
    ///
    /// Query. Can't fail.
    pub fn vouches_needed(&self) -> u32 {
        firl_node::dev_vouches::needed().unwrap_or(3) as u32
    }

    /// Opens (or creates) the phone kept in `folder`. The keys sit in a
    /// plain file there (K26). `relay`: a relay URL, or none for iroh's
    /// default. With `relay_only` it never connects directly.
    ///
    /// Constructor (`suspend`), on this library's threads: opens the
    /// database and the network. Doesn't start the background work: call
    /// [`FirlNode::start`]. Errors: `CannotStart` (folder, damaged keys
    /// file, database, network, threads).
    #[uniffi::constructor]
    pub async fn open_dev(
        folder: String,
        relay: Option<String>,
        relay_only: bool,
    ) -> Result<Arc<Self>, FirlError> {
        run(async move {
            let folder = std::path::PathBuf::from(folder);
            let phone =
                firl_node::host::open_dev_phone(&folder, relay.as_deref(), None, relay_only)
                    .await
                    .map_err(|e| FirlError::CannotStart {
                        reason: e.to_string(),
                    })?;
            let watcher = Watcher::new(&mut phone.node());
            Ok(Arc::new(FirlNode {
                phone,
                runtime: runtime()?,
                watcher: Arc::new(Mutex::new(watcher)),
                background: Mutex::default(),
                friend_key: Mutex::default(),
                words_shape: Mutex::default(),
                key_check: None,
            }))
        })
        .await
    }

    /// A meeting code to show or send (valid 2 minutes, works once). It
    /// stands for this phone at a meeting: show it, don't log it.
    ///
    /// Local command: keeps the code's state in memory (a new code replaces
    /// the last), on the caller's thread. Errors: `MeetingFailed` (the
    /// network isn't up yet).
    pub fn meet_code(&self) -> Result<String, FirlError> {
        let now = (firl_node::driver::system_clock())();
        Ok(self.phone.node().meet_code(now)?)
    }

    /// Whose code this is, to ask before taking it (ADR 0037). Signs,
    /// sends and keeps nothing.
    ///
    /// Query, on the caller's thread. Errors: `MeetingFailed` (not a code,
    /// expired, one's own).
    pub fn whose_code(&self, code: String) -> Result<Person, FirlError> {
        let now = (firl_node::driver::system_clock())();
        let (key, name) = self.phone.node().whose_code(&code, now)?;
        Ok(Person {
            id: hex(key.as_bytes()),
            name,
            is_me: false,
        })
    }

    /// Takes the other phone's code. Returns the new contact, or nothing if
    /// they haven't taken this phone's code yet: their turn completes it,
    /// and a [`Event::ContactAdded`] (or [`Event::MetAgain`]) follows here.
    ///
    /// Network command (`suspend`): reaches the other phone, on this
    /// library's threads. Their phone not answering is not an error (none:
    /// their turn may still complete it). Errors: `MeetingFailed` (not a
    /// code, expired, one's own, no code shown here first), `Failed`.
    pub async fn meet(&self, code: String) -> Result<Option<Person>, FirlError> {
        let phone = self.phone.clone();
        run(async move {
            let met = phone.meet(&code).await?;
            let node = phone.node();
            Ok(met.map(|c| person(&node, &c.id())))
        })
        .await
    }

    /// Where this phone can be reached without a relay, on this computer:
    /// for [`FirlNode::reach_directly`] on another one, in tests.
    /// `<endpoint id hex>@127.0.0.1:<port>`; none without an IPv4 socket.
    /// Query, no I/O.
    pub fn local_address(&self) -> Option<String> {
        let net = self.phone.net();
        let port = net.local_addrs().iter().find(|a| a.is_ipv4())?.port();
        Some(format!("{}@127.0.0.1:{port}", hex(&net.endpoint_id())))
    }

    /// Takes another phone's [`FirlNode::local_address`], for tests without
    /// a relay. No I/O. Errors: `NotFound` (malformed address).
    pub fn reach_directly(&self, address: String) -> Result<(), FirlError> {
        let parse = || {
            let (id, addr) = address.split_once('@')?;
            let bytes: Vec<u8> = (0..id.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(id.get(i..i + 2)?, 16).ok())
                .collect::<Option<_>>()?;
            Some((<[u8; 32]>::try_from(bytes).ok()?, addr.parse().ok()?))
        };
        let (endpoint, addr) = parse().ok_or(FirlError::NotFound)?;
        self.phone.net().add_direct(endpoint, addr);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// What the settings screen shows about the key (ADR 0060).
    #[test]
    fn key_protection_says_where_the_key_lives_or_why_not() {
        use firl_node::host::{Refusal, Verified};
        let passed: KeyCheck = Ok(Verified {
            level: Level::StrongBox,
            root: "Google".into(),
            stock_os: true,
            app: Default::default(),
        });
        let p = protection(Some(&passed));
        assert!(p.attested && !p.software && p.problem.is_none());
        assert_eq!(
            (p.level, p.root.as_deref()),
            (KeyLevel::StrongBox, Some("Google"))
        );
        let refused: KeyCheck = Err(Refusal::Software);
        let p = protection(Some(&refused));
        assert!(!p.attested && p.level == KeyLevel::Unproven);
        assert_eq!(
            p.problem.as_deref(),
            Some("the key isn't in secure hardware")
        );
        assert!(protection(None).software);
        assert_eq!(SignError::from(KeyError::NeedsAuth), SignError::NeedsAuth);
        assert_eq!(SignError::from(KeyError::Cancelled), SignError::Cancelled);
        assert_eq!(
            SignError::from(KeyError::KeyInvalidated),
            SignError::KeyInvalidated
        );
        assert_eq!(
            SignError::from(KeyError::Unavailable),
            SignError::Unavailable
        );
    }

    /// Screens use the ids as keys, and stop working if two are the same.
    #[test]
    fn notes_about_one_message_have_their_own_ids() {
        let key = |n: u8| PublicKey([n; 33]);
        let about = |what| notes::Note {
            author: key(1),
            seq: 4,
            sent_at: 5,
            what,
            place: 0,
        };
        let all = [
            notes::What::Added(key(2)),
            notes::What::Left(key(2)),
            notes::What::Left(key(3)),
        ];
        let ids: BTreeSet<_> = all.into_iter().map(|w| note_id(&about(w))).collect();
        assert_eq!(ids.len(), 3);
    }

    /// 🔒 Message text never reaches a log through `{:?}`: not of a message,
    /// a chat's last one or an event.
    #[test]
    fn debug_output_leaves_out_message_text() {
        let author = Person {
            id: "02ab".into(),
            name: "Bob".into(),
            is_me: false,
        };
        let message = Message {
            id: "02ab-1".into(),
            author,
            sent_at: 5,
            text: Some("the secret plan".into()),
            delivery: None,
            unsent: Some(Unsent::Queued),
        };
        let event = Event::MessageReceived {
            chat_id: "cd".into(),
            chat_name: "pals".into(),
            message: message.clone(),
        };
        for shown in [format!("{message:?}"), format!("{event:?}")] {
            assert!(!shown.contains("secret"), "{shown}");
            assert!(
                shown.contains("02ab-1") && shown.contains("Queued"),
                "{shown}"
            );
        }
        let locked = Message {
            text: None,
            ..message
        };
        assert!(format!("{locked:?}").contains("text: None"));
    }
}
