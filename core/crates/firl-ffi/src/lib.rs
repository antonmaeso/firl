//! # firl-ffi
//!
//! What the Kotlin app can call (ADR 0035): a thin layer over `firl-node`.
//! Ids are hex text, records are plain data, and changes arrive through an
//! [`EventListener`]. No rules live here.
//!
//! Threads: queries read the encrypted database and commands marked `async`
//! use the network. Call queries off the UI thread. Commands run on this
//! library's own threads, so cancelling the Kotlin coroutine that waits for
//! one doesn't stop it halfway.

uniffi::setup_scaffolding!();

use firl_node::driver::Driver;
use firl_node::notes;
use firl_node::replica::ComposeError;
use firl_node::watch::{self, Watcher};
use firl_node::{ChatLine, GroupId, IrohNetHandle, Node, NodeError, PublicKey, Reject};
use std::collections::BTreeMap;
use std::future::Future;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;
use tokio::runtime::Runtime;
use tokio::task::JoinHandle;

/// How often the background work runs.
const TICK: Duration = Duration::from_secs(2);

static RUNTIME: LazyLock<Runtime> =
    LazyLock::new(|| Runtime::new().expect("the system can start threads"));

/// Runs `work` on this library's threads, to the end.
async fn run<T: Send + 'static>(
    work: impl Future<Output = Result<T, FirlError>> + Send + 'static,
) -> Result<T, FirlError> {
    RUNTIME.spawn(work).await.unwrap_or_else(|e| {
        Err(FirlError::Failed {
            reason: e.to_string(),
        })
    })
}

/// Why a command failed. `reason` is for logs and developers, not users.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum FirlError {
    /// The phone couldn't start (folder, database or network).
    CannotStart {
        /// What went wrong.
        reason: String,
    },
    /// No contact or chat has this id.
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
            FirlError::Failed { reason } => write!(f, "failed: {reason}"),
        }
    }
}

impl std::error::Error for FirlError {}

impl From<NodeError> for FirlError {
    fn from(e: NodeError) -> Self {
        let reason = e.to_string();
        match e {
            NodeError::Compose(_) => FirlError::NotAllowed { reason },
            NodeError::UnknownGroup | NodeError::NotAContact => FirlError::NotFound,
            NodeError::Meet(why) => FirlError::MeetingFailed { reason: why.into() },
            NodeError::Behind => FirlError::CatchingUp,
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

/// A person: this phone's owner, or someone met.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Person {
    /// Their identity key, in hex.
    pub id: String,
    /// The name this phone shows for them.
    pub name: String,
    /// Is it this phone's owner?
    pub is_me: bool,
}

/// A chat: a group of two or more.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Chat {
    /// Its id, in hex.
    pub id: String,
    /// Its name.
    pub name: String,
    /// Who is in it now.
    pub members: Vec<Person>,
    /// Is this phone's owner still in it? If not, it's read-only.
    pub active: bool,
    /// The last message.
    pub last: Option<Message>,
    /// How many of the others' messages haven't been read here.
    pub unread: u32,
    /// When the last message was sent or, without one, when something last
    /// happened here, in unix seconds.
    pub last_at: u64,
}

/// A message in a chat.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Message {
    /// Unique within its chat, the same on every phone.
    pub id: String,
    /// Who wrote it.
    pub author: Person,
    /// When they say they wrote it, in unix seconds.
    pub sent_at: u64,
    /// The text, or nothing if this phone has no key for it (yet).
    pub text: Option<String>,
    /// For this phone's own messages: whose phones have it.
    pub delivery: Option<Delivery>,
    /// For this phone's own messages not sent yet: why.
    pub unsent: Option<Unsent>,
}

/// Why one of this phone's messages hasn't been sent yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Unsent {
    /// Kept on this phone; it goes once the chat is caught up with, also
    /// after a restart.
    Queued,
    /// The chat refused it (e.g. the owner was removed meanwhile). It stays
    /// until [`FirlNode::discard_unsent`].
    Refused,
}

/// How far a message got: whose phones have it, not who read it.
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
}

/// What a [`Note`] says.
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

/// Something that happened in a chat, shown between its messages.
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

/// Something changed.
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
}

/// Receives events, one at a time, on one of this library's threads: hand
/// them over and return quickly. If it throws, that event is lost and the
/// next ones still come.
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
        last: summary.last.map(|l| message(node, &node.reached(id), l)),
        unread: summary.unread,
        last_at: summary.at,
    })
}

/// `reached`: [`Node::reached`] of the message's group.
fn message(node: &Node, reached: &BTreeMap<PublicKey, u64>, line: ChatLine) -> Message {
    let author = person(node, &line.author);
    let delivery = author.is_me.then(|| {
        let (have, waiting): (Vec<_>, Vec<_>) = reached.iter().partition(|(_, n)| **n >= line.seq);
        let people = |all: Vec<(&PublicKey, &u64)>| -> Vec<Person> {
            all.into_iter().map(|(k, _)| person(node, k)).collect()
        };
        Delivery {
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
            message: message(node, &node.reached(g), line),
        },
    })
}

type Phone = Arc<Driver<IrohNetHandle>>;

/// One running phone.
#[derive(uniffi::Object)]
pub struct FirlNode {
    phone: Phone,
    watcher: Arc<Mutex<Watcher>>,
    background: Mutex<Vec<JoinHandle<()>>>,
}

impl FirlNode {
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
    /// This phone's owner.
    pub fn me(&self) -> Person {
        let node = self.phone.node();
        person(&node, &node.id())
    }

    /// Everyone met.
    pub fn contacts(&self) -> Vec<Person> {
        let node = self.phone.node();
        node.contacts().map(|c| person(&node, &c.id())).collect()
    }

    /// Calls a contact `name` on this phone only; blank gives back the name
    /// from their key. Returns the name as kept. Writes to the database.
    pub fn rename_contact(&self, contact_id: String, name: String) -> Result<String, FirlError> {
        let contact = self.contact(&contact_id)?;
        Ok(self.phone.node().rename(contact, &name)?)
    }

    /// Removes a contact and leaves every chat shared with them (ADR 0005).
    /// Works without a network: the others hear when they're in reach.
    /// Only meeting again undoes it. Writes to the database.
    pub fn remove_contact(&self, contact_id: String) -> Result<(), FirlError> {
        let contact = self.contact(&contact_id)?;
        Ok(self.phone.unfriend(contact)?)
    }

    /// Every chat, in no particular order.
    pub fn chats(&self) -> Vec<Chat> {
        let mut node = self.phone.node();
        let groups: Vec<GroupId> = node.groups().map(|(g, _)| *g).collect();
        groups
            .into_iter()
            .filter_map(|g| chat(&mut node, g))
            .collect()
    }

    /// A chat's messages, in the order every phone shows them, then this
    /// phone's own not sent yet, in the order written.
    pub fn messages(&self, chat_id: String) -> Result<Vec<Message>, FirlError> {
        let group = self.group(&chat_id)?;
        let mut node = self.phone.node();
        let lines = node.messages(group)?;
        let reached = node.reached(group);
        let mut all: Vec<Message> = lines
            .into_iter()
            .map(|l| message(&node, &reached, l))
            .collect();
        let unsent = node.unsent(group);
        all.extend(unsent.into_iter().map(|u| unsent_message(&node, u)));
        Ok(all)
    }

    /// What else happened in a chat: who started it, came and left. In
    /// order; each says after how many messages it belongs.
    pub fn notes(&self, chat_id: String) -> Result<Vec<Note>, FirlError> {
        let group = self.group(&chat_id)?;
        let node = self.phone.node();
        let notes = node.notes(group)?;
        Ok(notes.into_iter().map(|n| note(&node, n)).collect())
    }

    /// The owner saw everything in this chat that can be read now: none of it
    /// counts as unread any more. Nobody is told. Writes to the database.
    pub fn mark_read(&self, chat_id: String) -> Result<(), FirlError> {
        let group = self.group(&chat_id)?;
        Ok(self.phone.node().mark_read(group)?)
    }

    /// Starts a chat with contacts. Everyone must have met everyone. `name`
    /// goes to all of them; if blank, each phone shows its own names for the
    /// others.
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
            let made = phone.create_group(&name, &members).await;
            let g = made.map_err(|e| explain(&phone.node(), e))?;
            let made = chat(&mut phone.node(), g);
            made.ok_or(FirlError::NotFound)
        })
        .await
    }

    /// Adds a contact to a chat. Everyone in it must have met them.
    pub async fn add_member(&self, chat_id: String, contact_id: String) -> Result<(), FirlError> {
        let (group, newcomer) = (self.group(&chat_id)?, self.contact(&contact_id)?);
        let phone = self.phone.clone();
        run(async move {
            let added = phone.add_member(group, newcomer).await;
            added.map_err(|e| explain(&phone.node(), e))
        })
        .await
    }

    /// Leaves a chat. Its messages stay, read-only. Works without a network:
    /// the others hear when they're in reach. Writes to the database.
    pub fn leave_chat(&self, chat_id: String) -> Result<(), FirlError> {
        let group = self.group(&chat_id)?;
        Ok(self.phone.leave(group)?)
    }

    /// Sends a message. Returns at once, also without a network: it's
    /// kept on this phone (shown as [`Unsent::Queued`]) and sent in the
    /// background once the chat is caught up with; whoever is away gets it
    /// when they're back. Writes to the database.
    pub fn send(&self, chat_id: String, text: String) -> Result<(), FirlError> {
        let group = self.group(&chat_id)?;
        self.phone.queue(group, &text)?;
        let phone = self.phone.clone();
        RUNTIME.spawn(async move { phone.send_queued().await });
        Ok(())
    }

    /// Forgets one of this phone's messages that wasn't sent (yet), e.g. a
    /// refused one. Not found if it was sent meanwhile. Writes to the
    /// database.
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

    /// Starts the background work (catching up, receiving, retrying) and
    /// reports changes to `listener`. Calling it again replaces both.
    pub fn start(&self, listener: Arc<dyn EventListener>) {
        let mut background = self.background.lock().unwrap_or_else(|e| e.into_inner());
        for task in background.drain(..) {
            task.abort();
        }
        let (phone, watcher) = (self.phone.clone(), self.watcher.clone());
        background.push(RUNTIME.spawn(async move {
            loop {
                phone.step().await;
                tokio::time::sleep(TICK).await;
            }
        }));
        // Apart, so waiting for someone who is away doesn't delay messages.
        let waking = self.phone.clone();
        background.push(RUNTIME.spawn(async move { waking.catch_up().await }));
        let retrying = self.phone.clone();
        background.push(RUNTIME.spawn(async move {
            loop {
                retrying.retry().await;
                tokio::time::sleep(TICK).await;
            }
        }));
        let phone = self.phone.clone();
        background.push(RUNTIME.spawn(async move {
            loop {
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
                tokio::time::sleep(TICK / 4).await;
            }
        }));
    }

    /// Asks everyone in reach for news now, and returns once they answered
    /// or a limit passed. For a phone that slept: while this process was
    /// stopped nobody could tell it anything. [`FirlNode::start`] does it too.
    pub async fn catch_up(&self) -> Result<(), FirlError> {
        let phone = self.phone.clone();
        run(async move {
            phone.catch_up().await;
            Ok(())
        })
        .await
    }

    /// Stops the background work and the network. Everything is already
    /// saved. Call it before opening the same folder again.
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
/// their own.
#[cfg(feature = "dev")]
#[uniffi::export]
pub fn public_test_relay() -> String {
    firl_node::public_test_relay()
}

/// **Dev only** (ADR 0033): software keys and pasted codes.
#[cfg(feature = "dev")]
#[uniffi::export]
impl FirlNode {
    /// Opens (or creates) the phone kept in `folder`. The keys sit in a
    /// plain file there (K26). With `relay_only` it never connects directly.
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
                watcher: Arc::new(Mutex::new(watcher)),
                background: Mutex::default(),
            }))
        })
        .await
    }

    /// A meeting code to show or send (valid 2 minutes, works once).
    pub fn meet_code(&self) -> Result<String, FirlError> {
        let now = (firl_node::driver::system_clock())();
        Ok(self.phone.node().meet_code(now)?)
    }

    /// Whose code this is, to ask before taking it (ADR 0037). Signs,
    /// sends and keeps nothing.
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
    pub fn local_address(&self) -> Option<String> {
        let net = self.phone.net();
        let port = net.local_addrs().iter().find(|a| a.is_ipv4())?.port();
        Some(format!("{}@127.0.0.1:{port}", hex(&net.endpoint_id())))
    }

    /// Takes another phone's [`FirlNode::local_address`].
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
}
