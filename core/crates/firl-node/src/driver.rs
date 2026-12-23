//! Carries a [`Node`]'s packets over a [`Transport`] (fast track A.3).
//!
//! The node sits behind a mutex that is never held across a network wait,
//! so two phones asking each other at once can't deadlock. Every command
//! saves before its packets leave (see [`crate::node`]).

use crate::identity::random_bytes;
use crate::meeting::{MeetStep, MeetingView};
use crate::node::{Contact, Node, NodeError, Outgoing, SyncReport, SyncRun};
use crate::replica::ComposeError;
use crate::vouch::LookStep;
use crate::waiting_chat::WaitProblem;
use firl_ports::{Address, BoxFuture, Directory, Inbound, Slot, Transport, WakeError, WakeSender};
use firl_protocol::records::{EndpointCert, GroupId, Packet, PacketFrame, ProofSet};
use firl_protocol::{from_frame, to_frame};
use firl_rules::Reject;
use firl_types::PublicKey;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Poll, Waker};

mod mail;
pub use mail::PICK_UP_EVERY_SECS;

/// The time now, in unix seconds (a port: tests pass a fake clock).
pub type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;

/// The system clock.
pub fn system_clock() -> Clock {
    Arc::new(|| {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        #[cfg(feature = "dev")]
        let now = now + dev_clock::ahead();
        now
    })
}

/// **Dev only**: moves this phone's clock on, to try what takes days
/// (Three Amigos recovery waits 48 hours, ADR 0063) in minutes. Every
/// phone in such a test must be moved on together: the rules themselves
/// are never shortened. In memory: a restart puts the clock back.
#[cfg(feature = "dev")]
pub mod dev_clock {
    use std::sync::atomic::{AtomicU64, Ordering};

    static AHEAD: AtomicU64 = AtomicU64::new(0);

    /// Moves the clock on by `secs`.
    pub fn move_on(secs: u64) {
        AHEAD.fetch_add(secs, Ordering::SeqCst);
    }

    /// How far the clock was moved on, in seconds.
    pub fn ahead() -> u64 {
        AHEAD.load(Ordering::SeqCst)
    }
}

/// Shortest and longest wait between two tries to reach a phone.
const RETRY_MIN_SECS: u64 = 2;
const RETRY_MAX_SECS: u64 = 30;
/// How long one contact may take in one round of retries. Checked between
/// requests, so a contact answering slowly can't hold up the next round.
const RETRY_ROUND_SECS: u64 = 30;
/// A waiting chat (ADR 0064) is tried again after this long at first…
const WAITING_CHAT_MIN_SECS: u64 = 15;
/// …and at least this often while the app runs.
const WAITING_CHAT_MAX_SECS: u64 = 120;
/// How often "not them" is sent before giving up ([`Driver::cancel_meeting`]).
const CANCEL_TRIES: usize = 3;
/// Groups this phone doesn't share with a contact (a new invitation, or
/// made up) that are retried because that contact poked about them: how
/// many per contact, and for how long.
const MAX_UNKNOWN_GROUPS: usize = 8;
const UNKNOWN_GROUP_SECS: u64 = 24 * 60 * 60;
/// The least time between two wake-ups of one contact (ADR 0046): one
/// wake-up is enough for their phone to fetch everything waiting.
pub const WAKE_GAP_SECS: u64 = 60;
/// A recovered phone publishes its moved card again this often while the
/// recovery is open (DHT entries fade after a few hours; ADR 0047).
pub const REPUBLISH_SECS: u64 = 60 * 60;
/// A contact who can't be reached is looked up in the directory at most
/// this often (each lookup tells the directory's nodes near the slot that
/// someone is interested in it; ADR 0047).
pub const LOOKUP_EVERY_SECS: u64 = 6 * 60 * 60;

/// A count of changes, and whoever waits for the next one (K39): the app's
/// background work sleeps on it instead of looking every few seconds.
/// Runtime-free: any executor can wait on [`Signal::after`].
#[derive(Default)]
pub struct Signal {
    state: Mutex<(u64, Vec<Waker>)>,
}

impl Signal {
    /// Counts a change and wakes everyone waiting.
    pub fn notify(&self) {
        let wakers = {
            let mut s = lock(&self.state);
            s.0 = s.0.wrapping_add(1);
            std::mem::take(&mut s.1)
        };
        for w in wakers {
            w.wake();
        }
    }

    /// The count now. Take it **before** looking at what changed, then wait
    /// with [`Signal::after`]: a change made in between isn't missed.
    pub fn seen(&self) -> u64 {
        lock(&self.state).0
    }

    /// Resolves (with the new count) once the count isn't `seen` anymore.
    pub async fn after(&self, seen: u64) -> u64 {
        std::future::poll_fn(|cx| {
            let mut s = lock(&self.state);
            if s.0 != seen {
                return Poll::Ready(s.0);
            }
            if !s.1.iter().any(|w| w.will_wake(cx.waker())) {
                s.1.push(cx.waker().clone());
            }
            Poll::Pending
        })
        .await
    }
}

/// The node, locked ([`Driver::node`]). When it is let go after a change
/// was saved, or after the meeting on the screen changed, the driver's
/// [`Signal`] is told (K39).
pub struct NodeGuard<'a> {
    node: MutexGuard<'a, Node>,
    before: (u64, Option<(u64, crate::meeting::MeetingState)>),
    changes: &'a Signal,
}

impl NodeGuard<'_> {
    fn state(node: &Node) -> (u64, Option<(u64, crate::meeting::MeetingState)>) {
        (node.revision(), node.meeting_status())
    }
}

impl std::ops::Deref for NodeGuard<'_> {
    type Target = Node;
    fn deref(&self) -> &Node {
        &self.node
    }
}

impl std::ops::DerefMut for NodeGuard<'_> {
    fn deref_mut(&mut self) -> &mut Node {
        &mut self.node
    }
}

impl Drop for NodeGuard<'_> {
    fn drop(&mut self) {
        if Self::state(&self.node) != self.before {
            self.changes.notify();
        }
    }
}

/// When to try a contact again: each failure doubles the wait.
#[derive(Debug, Default, Clone, Copy)]
struct Backoff {
    due: u64,
    wait: u64,
}

impl Backoff {
    fn failed(&mut self, now: u64) {
        self.wait = (self.wait * 2).clamp(RETRY_MIN_SECS, RETRY_MAX_SECS);
        self.due = now + self.wait;
    }
}

/// What still has to be done with a contact who couldn't be reached.
#[derive(Default)]
struct Retry {
    /// Groups to poke them about.
    pokes: BTreeSet<GroupId>,
    /// Groups they poked about, to sync from them; since when.
    syncs: BTreeMap<GroupId, u64>,
    backoff: Backoff,
}

/// What [`Driver::create_chat`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Created {
    /// The chat is made.
    Made(GroupId),
    /// It waits for a member's phone to answer (ADR 0064): this number.
    Waiting(u64),
}

/// A node with a transport.
pub struct Driver<T: Transport> {
    node: Arc<Mutex<Node>>,
    net: T,
    clock: Clock,
    /// Groups to sync because a contact poked (group, who poked).
    poked: Mutex<Vec<(GroupId, PublicKey)>>,
    /// Contacts to ask what they hold of a group ([`Outgoing::checks`]).
    checks: Mutex<BTreeSet<(PublicKey, GroupId)>>,
    /// Pokes and syncs that haven't got through yet (K36). Not saved: a
    /// restarted phone pokes everyone once instead.
    retries: Mutex<BTreeMap<PublicKey, Retry>>,
    /// Is [`Driver::send_queued`] running? One at a time is enough.
    sending: AtomicBool,
    /// When to try unsent messages again after an error.
    queue_backoff: Mutex<Backoff>,
    /// When to try again to hand a contact this phone's recovery cert.
    cert_backoff: Mutex<BTreeMap<PublicKey, Backoff>>,
    /// Asks the wake-up server to wake contacts out of reach (ADR 0046).
    waker: Mutex<Option<Arc<dyn WakeSender>>>,
    /// When each contact was last woken. Not saved.
    woken: Mutex<BTreeMap<PublicKey, u64>>,
    /// Where recovered phones are found (ADR 0047), if any.
    directory: Mutex<Option<Arc<dyn Directory>>>,
    /// When each contact was last looked up there.
    looked_up: Mutex<BTreeMap<PublicKey, u64>>,
    /// When this phone's moved card was last published.
    published: Mutex<Option<u64>>,
    /// When the vouched cards were last published (ADR 0063).
    vouched_published: Mutex<Option<u64>>,
    /// When each waiting chat is due another try (ADR 0064). Not saved: a
    /// restarted phone tries them all at once.
    waiting_chats: Mutex<BTreeMap<u64, (u64, u64)>>,
    /// When each contact last answered: who may pass mail on. Not saved.
    answered: Mutex<BTreeMap<PublicKey, u64>>,
    /// When this phone's mail was last picked up. Not saved.
    picked_up: Mutex<Option<u64>>,
    /// Told whenever the node changed or background work came in (K39).
    changes: Signal,
    /// Told each step of looking for contacts who moved (ADR 0081), if set.
    look_log: Mutex<Option<LookLog>>,
    /// What was last noted about the next look, not to repeat it each round.
    next_look_noted: Mutex<Option<NextLook>>,
}

/// Gets the steps of looking for contacts who moved, each with its number.
pub type LookLog = Arc<dyn Fn(LookStep, Option<u64>) + Send + Sync>;

/// What the debug log was last told about the next look.
#[derive(Clone, Copy, PartialEq, Eq)]
enum NextLook {
    NoDirectory,
    Nobody,
    At(u64),
}

fn lock<X>(m: &Mutex<X>) -> MutexGuard<'_, X> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Runs `all` side by side until every one is done.
async fn join_all(mut all: Vec<BoxFuture<'_, ()>>) {
    std::future::poll_fn(|cx| {
        all.retain_mut(|f| f.as_mut().poll(cx).is_pending());
        if all.is_empty() {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    })
    .await
}

/// Waits for the first of `all` to finish, takes it out and returns what
/// it gave. `all` must not be empty.
async fn first_done<X>(all: &mut Vec<BoxFuture<'_, X>>) -> X {
    std::future::poll_fn(|cx| {
        for i in 0..all.len() {
            if let Poll::Ready(x) = all[i].as_mut().poll(cx) {
                drop(all.swap_remove(i));
                return Poll::Ready(x);
            }
        }
        Poll::Pending
    })
    .await
}

fn address(cert: &EndpointCert) -> Address {
    Address {
        endpoint: cert.endpoint,
        relay: cert.relay.clone(),
    }
}

/// The two people without a proof that they met, if that's the problem.
fn not_met(e: &NodeError) -> Option<(PublicKey, PublicKey)> {
    match e {
        NodeError::Compose(ComposeError::Rules(Reject::HaveNotMet(a, b))) => Some((*a, *b)),
        _ => None,
    }
}

fn frame(p: Packet) -> Vec<u8> {
    to_frame(&PacketFrame::new(p))
}

fn unframe(bytes: &[u8]) -> Option<Packet> {
    from_frame::<PacketFrame>(bytes).ok().map(|f| f.packet)
}

impl<T: Transport> Driver<T> {
    /// Wraps `node` (which must have an endpoint set) and `net`.
    ///
    /// Every contact is due a poke about every group shared with them: the
    /// app may have been killed before an earlier one got through (K36).
    pub fn new(mut node: Node, net: T, clock: Clock) -> Self {
        let mut retries: BTreeMap<PublicKey, Retry> = BTreeMap::new();
        for (group, _) in node.groups() {
            for (peer, _) in node.poke_all(*group).pokes {
                retries.entry(peer).or_default().pokes.insert(*group);
            }
        }
        for (group, peer) in node.take_new_farewells() {
            retries.entry(peer).or_default().pokes.insert(group);
        }
        Driver {
            node: Arc::new(Mutex::new(node)),
            net,
            clock,
            poked: Mutex::new(Vec::new()),
            checks: Mutex::new(BTreeSet::new()),
            retries: Mutex::new(retries),
            sending: AtomicBool::new(false),
            queue_backoff: Mutex::new(Backoff::default()),
            cert_backoff: Mutex::new(BTreeMap::new()),
            waker: Mutex::new(None),
            woken: Mutex::new(BTreeMap::new()),
            directory: Mutex::new(None),
            looked_up: Mutex::new(BTreeMap::new()),
            published: Mutex::new(None),
            vouched_published: Mutex::new(None),
            waiting_chats: Mutex::new(BTreeMap::new()),
            answered: Mutex::new(BTreeMap::new()),
            picked_up: Mutex::new(None),
            changes: Signal::default(),
            look_log: Mutex::new(None),
            next_look_noted: Mutex::new(None),
        }
    }

    /// From now on, `log` gets each step of looking for contacts who moved to
    /// a new phone (ADR 0081): fixed names and numbers, nothing about whom.
    /// It is called with no lock held and should return quickly.
    pub fn set_look_log(&self, log: LookLog) {
        *lock(&self.look_log) = Some(log);
        *lock(&self.next_look_noted) = None;
    }

    fn note_look(&self, step: LookStep, number: Option<u64>) {
        let log = lock(&self.look_log).clone();
        if let Some(log) = log {
            log(step, number);
        }
    }

    /// Notes when the next look is due: the first time, after a look, and
    /// when it moved by a day or more. Not each round: the log is small.
    fn note_next_look(&self, looked: bool) {
        if lock(&self.look_log).is_none() {
            return;
        }
        let now = self.now();
        let next = if self.dir().is_none() {
            NextLook::NoDirectory
        } else {
            let at = self.node().next_look_at(now);
            at.map_or(NextLook::Nobody, NextLook::At)
        };
        let before = *lock(&self.next_look_noted);
        let same = match (before, next) {
            (Some(NextLook::At(a)), NextLook::At(b)) => {
                a.abs_diff(b) < crate::vouch::LOOKUP_EVERY_SECS
            }
            (before, next) => before == Some(next),
        };
        if same && !looked {
            return;
        }
        *lock(&self.next_look_noted) = Some(next);
        match next {
            NextLook::NoDirectory => self.note_look(LookStep::NoDirectory, None),
            NextLook::Nobody => self.note_look(LookStep::NobodyToLookFor, None),
            NextLook::At(at) => {
                let left = crate::vouch::hours(at.saturating_sub(now));
                self.note_look(LookStep::NextLook, Some(left));
            }
        }
    }

    /// From now on, contacts out of reach are woken through `waker` when
    /// there is news for them (ADR 0046). Without one, nobody is woken.
    pub fn set_waker(&self, waker: Arc<dyn WakeSender>) {
        *lock(&self.waker) = Some(waker);
    }

    /// Asks the wake-up server to wake `peer`, who couldn't be reached and
    /// has news waiting: only with a token from them, and at most once per
    /// [`WAKE_GAP_SECS`]. True if the server sent the push. A token whose
    /// address is gone is dropped.
    pub async fn wake(&self, peer: PublicKey) -> bool {
        let Some(waker) = lock(&self.waker).clone() else {
            return false;
        };
        let Some(token) = self.node().wake_token_of(peer).map(<[u8]>::to_vec) else {
            return false;
        };
        let now = self.now();
        {
            let mut woken = lock(&self.woken);
            if woken
                .get(&peer)
                .is_some_and(|at| now < at.saturating_add(WAKE_GAP_SECS))
            {
                return false;
            }
            woken.insert(peer, now);
        }
        match waker.wake(&token).await {
            Ok(()) => true,
            Err(WakeError::Gone) => {
                let _ = self.node().forget_wake_token(peer);
                false
            }
            Err(_) => false,
        }
    }

    /// Uses `directory` to find recovered contacts and to be found after a
    /// recovery (ADR 0047).
    pub fn set_directory(&self, directory: Arc<dyn Directory>) {
        *lock(&self.directory) = Some(directory);
    }

    /// Has [`Driver::set_directory`] given it a directory?
    pub fn has_directory(&self) -> bool {
        lock(&self.directory).is_some()
    }

    fn dir(&self) -> Option<Arc<dyn Directory>> {
        lock(&self.directory).clone()
    }

    async fn publish_moved(&self, force: bool) {
        let now = self.now();
        let due = force || lock(&self.published).is_none_or(|t| now >= t + REPUBLISH_SECS);
        let card = self.node().moved_card(now);
        let (Some(dir), Some((slot, value)), true) = (self.dir(), card, due) else {
            return;
        };
        if dir.publish(slot, value).await.is_ok() {
            *lock(&self.published) = Some(now);
        }
    }

    /// The owner says `new`, met just now, is the new phone of contact
    /// `lost` (Three Amigos recovery, ADR 0063): `new` gets `lost`'s
    /// recovery cert and may then ask this phone to vouch.
    pub async fn vouch_for(&self, new: PublicKey, lost: PublicKey) -> Result<(), NodeError> {
        let now = self.now();
        let packet = self.node().vouch_for(new, lost, now)?;
        match self.ask(new, packet).await {
            Some(Packet::Ack) => Ok(()),
            Some(_) => Err(NodeError::Recovery("their phone refused")),
            None => Err(NodeError::Recovery("their phone can't be reached")),
        }
    }

    /// On the new phone: the lost key's friends who will vouch
    /// ([`Node::choose_vouchers`]); those met are asked at once.
    pub async fn choose_vouchers(&self, vouchers: &[PublicKey]) -> Result<(), NodeError> {
        let now = self.now();
        self.node().choose_vouchers(vouchers, now)?;
        self.ask_vouches().await;
        Ok(())
    }

    /// On the new phone: asks the chosen vouchers met so far to sign. Once
    /// all did, sends each the complete rotation and leaves it in the
    /// directory. Call it after meeting one of them.
    pub async fn ask_vouches(&self) {
        let asks = self.node().vouches_to_ask();
        for (friend, ask) in asks {
            let Some(answer) = self.ask(friend, ask).await else {
                continue;
            };
            let now = self.now();
            let done = self.node().on_vouch(friend, answer, now);
            if let Ok(Some((rotation, vouchers))) = done {
                for v in vouchers {
                    let _ = self.ask(v, Packet::Vouched(rotation.clone())).await;
                }
                self.publish_vouched(true).await;
            }
        }
    }

    /// Publishes this phone's own move now, not at the next round (ADR 0069):
    /// a contact who looks before it is there looks again only a day later.
    /// Without a directory, or if it doesn't answer, the next round tries.
    pub async fn publish_own_move(&self) {
        self.publish_vouched(true).await;
    }

    async fn publish_vouched(&self, force: bool) {
        let now = self.now();
        let due = force
            || lock(&self.vouched_published)
                .is_none_or(|t| now >= t + crate::vouch::LOOKUP_EVERY_SECS);
        let Some(dir) = self.dir() else { return };
        if !due {
            return;
        }
        let cards = self.node().vouched_cards(now);
        if cards.is_empty() {
            return;
        }
        let mut all = true;
        for (slot, value) in cards {
            all &= dir.publish(slot, value).await.is_ok();
        }
        if all {
            *lock(&self.vouched_published) = Some(now);
        }
    }

    /// Looks for contacts silent for days in their vouched slots (ADR
    /// 0063), with one random slot looked up alongside each, and follows a
    /// move that counts.
    async fn vouched_lookups(&self, dir: &Arc<dyn Directory>) {
        let now = self.now();
        let due = self.node().vouch_lookups(now);
        let looked = !due.is_empty();
        if looked {
            self.note_look(LookStep::Looking, Some(due.len() as u64));
        }
        for (lost, slots) in due {
            let asked = slots.len();
            let mut found = Vec::new();
            for slot in slots {
                let decoy: Slot = random_bytes();
                let _ = dir.lookup(decoy).await;
                if let Ok(values) = dir.lookup(slot).await {
                    found.push((slot, values));
                }
            }
            if found.len() < asked {
                self.note_look(LookStep::Unanswered, Some((asked - found.len()) as u64));
            }
            let now = self.now();
            let moves = self.node().moves_in(lost, &found, now).len();
            if moves > 0 {
                self.note_look(LookStep::MoveFound, Some(moves as u64));
            }
            // The first sight of a words move starts its clock here, so tell
            // the chat-mates of the lost key now, not when it counts (ADR 0069,
            // item 4): they look at its slots at once, and the old phone can
            // warn and cancel inside the wait.
            let first = self.node().on_move_first_seen(lost, &found, now);
            if first {
                self.note_look(LookStep::FirstSeen, None);
                let targets = self.node().move_hint_targets(lost);
                for target in targets {
                    let endpoint = self.node().contact_endpoint(target);
                    if let Some(endpoint) = endpoint {
                        let _ = self
                            .exchange(&endpoint, Packet::MoveHint { old: lost })
                            .await;
                    }
                }
            }
            let Some(new) = self.node().on_vouched_lookup(lost, &found, now) else {
                let (step, number) = self.node().why_not_followed(lost, &found, now);
                self.note_look(step, number);
                continue;
            };
            let own_slot = crate::directory::slot(crate::directory::Kind::Own, &new);
            let Ok(values) = dir.lookup(own_slot).await else {
                self.note_look(LookStep::Unanswered, Some(1));
                continue;
            };
            let card = self.node().on_vouched_card(lost, &values);
            let Some((their_endpoint, handover)) = card else {
                self.note_look(LookStep::NoCard, Some(values.len() as u64));
                continue;
            };
            let own = self.node().own_card();
            if let Some((slot, value)) = own {
                let _ = dir.publish(slot, value).await;
            }
            let Some(answer) = self.exchange(&their_endpoint, handover).await else {
                self.note_look(LookStep::NoAnswer, None);
                continue;
            };
            let now = self.now();
            let done = self.node().on_vouched_answer(lost, answer, now);
            if let Ok(out) = done {
                self.note_look(LookStep::Followed, None);
                lock(&self.retries).remove(&lost);
                lock(&self.looked_up).remove(&lost);
                self.flush(out).await;
            } else {
                self.note_look(LookStep::Refused, None);
            }
        }
        self.note_next_look(looked);
    }

    /// The directory's part of background work (ADR 0047); call it every
    /// minute or so, apart from [`Driver::step`]:
    /// - a recovered phone republishes its moved card while the recovery is
    ///   open, and looks up the cards of those who handed it its old key;
    /// - contacts out of reach are looked up (at most every
    ///   [`LOOKUP_EVERY_SECS`]; every contact at once with `all`), and one
    ///   found moved gets the hand-over: its rotation is posted into the
    ///   shared groups and a session starts.
    pub async fn directory_round(&self, all: bool) {
        let Some(dir) = self.dir() else {
            self.note_next_look(false);
            return;
        };
        self.publish_moved(false).await;
        self.publish_vouched(false).await;
        self.vouched_lookups(&dir).await;
        let waiting = self.node().waiting();
        for (who, slot) in waiting {
            let Ok(values) = dir.lookup(slot).await else {
                continue;
            };
            let done = self.node().on_card_lookup(who, &values);
            if let Ok(out) = done {
                self.flush(out).await;
            }
        }
        // K153: this phone's own vouched slots, once a day (or on every
        // round in tests with `all`). Bound first: a guard in a `for` head
        // would live across the awaits.
        let now = self.now();
        let me = self.node().id();
        let due = all
            || !lock(&self.looked_up)
                .get(&me)
                .is_some_and(|t| now < t + crate::own_move::OWN_MOVE_EVERY_SECS);
        let hinted = self.node().take_own_hint();
        if all || hinted || due {
            lock(&self.looked_up).insert(me, now);
            let slots = self.node().own_move_slots();
            let mut found = Vec::new();
            for slot in slots {
                if let Ok(values) = dir.lookup(slot).await {
                    found.push((slot, values));
                }
            }
            let _ = self.node().on_own_move_found(&found, now);
            // The cancel stays published for as long as contacts might still
            // look for the move, not only during its 48 hours (ADR 0069).
            let cancel_values = self.node().own_cancel_values();
            for (slot, value) in cancel_values {
                let _ = dir.publish(slot, value).await;
            }
            // A move this phone signed: is it cancelled in its words slot?
            let pending = self.node().pending_words_slot();
            if let Some(slot) = pending {
                if let Ok(values) = dir.lookup(slot).await {
                    let _ = self.node().on_pending_words_found(&[(slot, values)]);
                }
            }
        }
        let now = self.now();
        let slots = self.node().moved_slots();
        for (contact, slot) in slots {
            let away = lock(&self.retries).contains_key(&contact);
            let recent = lock(&self.looked_up)
                .get(&contact)
                .is_some_and(|t| now < t + LOOKUP_EVERY_SECS);
            if !all && (!away || recent) {
                continue;
            }
            lock(&self.looked_up).insert(contact, now);
            let Ok(values) = dir.lookup(slot).await else {
                continue;
            };
            let found = self.node().on_moved_lookup(contact, &values, now);
            let Some((their_endpoint, handover)) = found else {
                continue;
            };
            // Leave this phone's card for them first: their answer makes
            // them look it up.
            let own = self.node().own_card();
            if let Some((slot, value)) = own {
                let _ = dir.publish(slot, value).await;
            }
            let Some(answer) = self.exchange(&their_endpoint, handover).await else {
                continue;
            };
            let now = self.now();
            let done = self.node().on_handover_answer(contact, answer, now);
            if let Ok(out) = done {
                lock(&self.retries).remove(&contact);
                lock(&self.looked_up).remove(&contact);
                self.flush(out).await;
            }
        }
    }

    /// K153: cancels the move this phone was asked about (see
    /// `Node::cancel_move`), and sends the cancel to the groups it reached.
    /// Returns how many groups got it.
    pub async fn cancel_move(&self) -> Result<usize, NodeError> {
        let now = self.now();
        let (posted, out) = self.node().cancel_move(now)?;
        self.flush(out).await;
        // Next to the friends' cards, so contacts outside the shared groups
        // refuse the move too (K153). Bound first: no guard across awaits.
        if let Some(dir) = self.dir() {
            let values = self.node().own_cancel_values();
            for (slot, value) in values {
                let _ = dir.publish(slot, value).await;
            }
        }
        Ok(posted)
    }

    /// The node, for queries and local commands. Don't hold it across an
    /// `.await`. Letting go of it after a change tells [`Driver::changes`].
    pub fn node(&self) -> NodeGuard<'_> {
        let node = self.node.lock().unwrap_or_else(|e| e.into_inner());
        let before = NodeGuard::state(&node);
        NodeGuard {
            node,
            before,
            changes: &self.changes,
        }
    }

    /// Told whenever something changed on this phone (a change saved, the
    /// meeting on the screen), a contact poked, or something was left to
    /// [`Driver::retry`]: wait on it, together with [`Driver::step_due`] and
    /// [`Driver::retry_due`], instead of looking every few seconds (K39).
    /// Take [`Signal::seen`] before a round of work, not after it: a change
    /// made during the round then isn't missed.
    pub fn changes(&self) -> &Signal {
        &self.changes
    }

    /// When [`Driver::step`] has work without news: acknowledgements that
    /// come due, and pairwise messages still waiting for someone (tried
    /// again every [`RETRY_MAX_SECS`] at most). `None`: nothing until
    /// [`Driver::changes`] says so. Pokes waiting to be served, and mail to
    /// pass on, are due now.
    pub fn step_due(&self) -> Option<u64> {
        let now = self.now();
        if !lock(&self.poked).is_empty() || !lock(&self.checks).is_empty() {
            return Some(now);
        }
        let node = self.node.lock().unwrap_or_else(|e| e.into_inner());
        if node.has_passes() {
            return Some(now);
        }
        let outbox = (!node.outbox_peers().is_empty()).then(|| now + RETRY_MAX_SECS);
        [node.tick_due(now), outbox].into_iter().flatten().min()
    }

    /// When [`Driver::retry`] has work next: a contact's next try, unsent
    /// messages after an error, a waiting chat's next try, the next pick-up
    /// of mail friends hold (ADR 0043), a recovery cert someone met hasn't
    /// got yet. `None`: nothing
    /// until [`Driver::changes`] says so.
    pub fn retry_due(&self) -> Option<u64> {
        let now = self.now();
        let node = self.node.lock().unwrap_or_else(|e| e.into_inner());
        let contacts = lock(&self.retries).values().map(|r| r.backoff.due).min();
        let unsent = (!node.groups_to_send().is_empty()).then(|| lock(&self.queue_backoff).due);
        let times = lock(&self.waiting_chats);
        let chats = node
            .waiting_chats()
            .filter(|w| w.problem.is_none())
            .map(|w| times.get(&w.n).map_or(now, |(due, _)| *due))
            .min();
        let mail = self.pick_up_due(now, &node);
        let certs = node.recovery_cert().and_then(|_| {
            let waits = lock(&self.cert_backoff);
            let owed = node.recovery_cert_owed();
            owed.iter()
                .map(|p| waits.get(p).map_or(now, |b| b.due))
                .min()
        });
        [contacts, unsent, chats, mail, certs]
            .into_iter()
            .flatten()
            .min()
    }

    /// The transport.
    pub fn net(&self) -> &T {
        &self.net
    }

    pub(crate) fn now(&self) -> u64 {
        (self.clock)()
    }

    /// Sends one packet to `to`'s endpoint and returns the answer.
    async fn exchange(&self, to: &EndpointCert, p: Packet) -> Option<Packet> {
        let mine = self.node().endpoint().cloned()?;
        let answer = self
            .net
            .request(&address(to), frame(Packet::Cert(mine)), frame(p))
            .await
            .ok()?;
        unframe(&answer)
    }

    /// Sends one packet to contact `peer`.
    pub(crate) async fn ask(&self, peer: PublicKey, p: Packet) -> Option<Packet> {
        let to = self.node().reach(peer)?.clone();
        let answer = self.exchange(&to, p).await;
        let now = self.now();
        let mut answered = lock(&self.answered);
        match answer {
            Some(_) => answered.insert(peer, now),
            None => answered.remove(&peer),
        };
        answer
    }

    /// Delivers waiting pairwise messages to `peer` (as many as get through).
    pub async fn deliver_outbox(&self, peer: PublicKey) {
        let waiting = self.node().outbox_for(peer);
        for (n, d) in waiting {
            match self.ask(peer, Packet::Direct(d)).await {
                Some(Packet::Ack) => {
                    let _ = self.node().delivered(peer, &[n]);
                }
                _ => return,
            }
        }
    }

    /// Delivers what a command produced: pairwise messages, then pokes.
    pub async fn flush(&self, out: Outgoing) {
        for peer in &out.directs_for {
            self.deliver_outbox(*peer).await;
        }
        for (peer, group) in out.pokes {
            if !self.poke(peer, group).await {
                let now = self.now();
                {
                    let mut retries = lock(&self.retries);
                    let retry = retries.entry(peer).or_default();
                    retry.pokes.insert(group);
                    retry.backoff.failed(now);
                }
                // Nothing was saved, so `retry`'s loop must be told (K39).
                self.changes.notify();
                // News for someone out of reach: wake their phone, which
                // then fetches it (ADR 0046). Retries never wake anyone, so
                // a restart doesn't wake every contact.
                self.wake(peer).await;
            }
        }
    }

    /// Tells `peer` there's something new in `group`. True if they heard.
    async fn poke(&self, peer: PublicKey, group: GroupId) -> bool {
        matches!(
            self.ask(peer, Packet::Poke { group }).await,
            Some(Packet::Ack)
        )
    }

    /// Tries again what didn't get through, where a try is due: pokes, and
    /// syncs with a contact who poked (K36). Call it every few seconds,
    /// **apart from [`Driver::step`]**: a phone out of reach takes a whole
    /// timeout, which mustn't delay messages from the others. Contacts are
    /// tried side by side for the same reason.
    /// Unsent messages are sent alongside ([`Driver::send_queued`]), people met
    /// since get this phone's recovery cert, and mail friends hold is picked up
    /// when due (ADR 0043).
    pub async fn retry(&self) {
        let now = self.now();
        self.node().drop_old_mail(now);
        let due: Vec<PublicKey> = lock(&self.retries)
            .iter()
            .filter(|(_, r)| r.backoff.due <= now)
            .map(|(peer, _)| *peer)
            .collect();
        let mut work: Vec<BoxFuture<'_, ()>> = due
            .into_iter()
            .map(|peer| Box::pin(self.retry_peer(peer)) as BoxFuture<'_, ()>)
            .collect();
        if lock(&self.queue_backoff).due <= now {
            work.push(Box::pin(self.send_queued()));
        }
        work.push(Box::pin(self.give_recovery_cert()));
        work.push(Box::pin(self.try_waiting_chats(false)));
        let mail_due = {
            let node = self.node();
            self.pick_up_due(now, &node).is_some_and(|due| due <= now)
        };
        if mail_due {
            work.push(Box::pin(self.pick_up()));
        }
        join_all(work).await;
    }

    /// One contact's turn: stops at the first thing that fails.
    async fn retry_peer(&self, peer: PublicKey) {
        let until = self.now().saturating_add(RETRY_ROUND_SECS);
        let reached = self.retry_pokes(peer, until).await && self.retry_syncs(peer, until).await;
        let now = self.now();
        {
            let mut retries = lock(&self.retries);
            if let Some(r) = retries.get_mut(&peer) {
                if !reached {
                    r.backoff.failed(now);
                } else if r.pokes.is_empty() && r.syncs.is_empty() {
                    retries.remove(&peer);
                }
            }
        }
        if !reached {
            self.leave_mail(peer).await;
        }
    }

    /// False if `peer` couldn't be reached.
    async fn retry_pokes(&self, peer: PublicKey, until: u64) -> bool {
        let groups = lock(&self.retries)
            .get(&peer)
            .map(|r| r.pokes.clone())
            .unwrap_or_default();
        for group in groups {
            if self.now() > until {
                return true;
            }
            // Taken out first, so one added meanwhile isn't lost.
            if let Some(r) = lock(&self.retries).get_mut(&peer) {
                r.pokes.remove(&group);
            }
            // Someone who left since then isn't told of news anymore.
            // Someone this phone left behind is told exactly that.
            let wanted = {
                let node = self.node();
                node.shares(group, peer) || node.owes_farewell(group, peer)
            };
            if wanted && !self.poke(peer, group).await {
                let mut retries = lock(&self.retries);
                retries.entry(peer).or_default().pokes.insert(group);
                return false;
            }
        }
        true
    }

    /// False if `peer` couldn't be reached.
    async fn retry_syncs(&self, peer: PublicKey, until: u64) -> bool {
        let groups = lock(&self.retries)
            .get(&peer)
            .map(|r| r.syncs.clone())
            .unwrap_or_default();
        if !groups.is_empty() {
            // As in `step`: without a waiting Hello they'd refuse.
            self.deliver_outbox(peer).await;
        }
        for (group, since) in groups {
            let now = self.now();
            if now > until {
                return true;
            }
            // Taken out first, so a poke that arrives meanwhile isn't lost.
            if let Some(r) = lock(&self.retries).get_mut(&peer) {
                r.syncs.remove(&group);
            }
            if now >= since.saturating_add(UNKNOWN_GROUP_SECS) && !self.node().shares(group, peer) {
                continue;
            }
            if self
                .sync_from(group, peer, until)
                .await
                .unreachable
                .contains(&peer)
            {
                self.sync_later(group, peer, since);
                return false;
            }
        }
        true
    }

    /// Remembers to sync `group` from `peer`, who poked about it `since`
    /// then. Groups not shared with them are limited, so a contact can't
    /// keep this phone busy with made-up ones.
    fn sync_later(&self, group: GroupId, peer: PublicKey, since: u64) {
        let node = self.node();
        let mut retries = lock(&self.retries);
        let r = retries.entry(peer).or_default();
        if r.syncs.contains_key(&group) {
            return;
        }
        let unknown = r.syncs.keys().filter(|g| !node.shares(**g, peer)).count();
        if unknown < MAX_UNKNOWN_GROUPS || node.shares(group, peer) {
            r.syncs.insert(group, since);
        }
    }

    /// Syncs `group` with its reachable members (and `via`, if given).
    pub async fn sync(&self, group: GroupId, via: Option<PublicKey>) -> SyncReport {
        let run = self.node().begin_sync(group, via);
        self.drive(run, None).await
    }

    /// Syncs `group` with `peer` only. Once they don't answer, or `until`
    /// has passed, it stops and reports them as unreachable.
    async fn sync_from(&self, group: GroupId, peer: PublicKey, until: u64) -> SyncReport {
        let run = self.node().begin_sync_from(group, peer);
        self.drive(run, Some((peer, until))).await
    }

    /// Runs `run` to the end, its requests side by side (K38): a member
    /// out of reach costs one timeout, not one each, and doesn't hold up
    /// what the others send. With `only`, stops once that peer doesn't
    /// answer or its time is up.
    async fn drive(&self, mut run: SyncRun, only: Option<(PublicKey, u64)>) -> SyncReport {
        type Answer = (u64, PublicKey, Option<Packet>);
        let mut asking: Vec<BoxFuture<'_, Answer>> = Vec::new();
        loop {
            while let Some(a) = run.start() {
                if let Some((only, until)) = only {
                    // Out of time: what's left counts as not answered.
                    if self.now() > until && !run.report.unreachable.contains(&only) {
                        run.report.unreachable.push(only);
                    }
                    if run.report.unreachable.contains(&only) {
                        break;
                    }
                }
                asking.push(Box::pin(async move {
                    (a.ticket, a.peer, self.ask(a.peer, a.packet).await)
                }));
            }
            if asking.is_empty() {
                break;
            }
            let (ticket, peer, answer) = first_done(&mut asking).await;
            let now = self.now();
            if self
                .node()
                .on_answer(&mut run, ticket, answer, now)
                .is_err()
            {
                let mut report = run.report.clone();
                report.failed.push(peer);
                return report;
            }
        }
        let now = self.now();
        self.node().finish_sync(run, now)
    }

    /// Keeps a chat message to send ([`Node::queue_send`]). Returns at once,
    /// also without a network; [`Driver::send_queued`] sends it.
    pub fn queue(&self, group: GroupId, text: &str) -> Result<u64, NodeError> {
        let now = self.now();
        let n = self.node().queue_send(group, text, now)?;
        *lock(&self.queue_backoff) = Backoff::default();
        Ok(n)
    }

    /// Sends the unsent messages, oldest first: each group is caught up
    /// with first, as in [`Driver::send`] (K21, ADR 0028). A message that
    /// fails for another reason than the rules stays, for the next call.
    /// Returns at once if another call is already at it.
    pub async fn send_queued(&self) {
        if self.sending.swap(true, AtomicOrdering::SeqCst) {
            return;
        }
        // Cleared also if this future is dropped half way (the app stops).
        struct Done<'a>(&'a AtomicBool);
        impl Drop for Done<'_> {
            fn drop(&mut self) {
                self.0.store(false, AtomicOrdering::SeqCst);
            }
        }
        let _done = Done(&self.sending);
        let mut failed = false;
        // Messages queued meanwhile are picked up by the next round.
        loop {
            let groups = self.node().groups_to_send();
            if groups.is_empty() {
                break;
            }
            let mut sent = false;
            for group in groups {
                self.sync(group, None).await;
                loop {
                    let now = self.now();
                    let next = self.node().send_next(group, now);
                    match next {
                        None => break,
                        Some(Ok(out)) => {
                            sent = true;
                            self.flush(out).await;
                        }
                        Some(Err(NodeError::Compose(ComposeError::Rules(_))))
                        | Some(Err(NodeError::UnknownGroup)) => {}
                        Some(Err(_)) => {
                            failed = true;
                            break;
                        }
                    }
                }
            }
            if failed || !sent {
                break;
            }
        }
        let now = self.now();
        let mut backoff = lock(&self.queue_backoff);
        if failed {
            backoff.failed(now);
        } else {
            *backoff = Backoff::default();
        }
    }

    /// Sends the messages that wait (K134), then syncs every group with
    /// every member in reach, members side by side:
    /// one out of reach costs the others nothing. Two members may both send
    /// the same missing messages; that's the price. Mail friends hold is
    /// picked up alongside, and what someone out of reach is missing is left
    /// with the friends who hold theirs (ADR 0043).
    pub async fn catch_up(&self) {
        // What waited (for the network, or for an unlock: K134) goes first.
        *lock(&self.queue_backoff) = Backoff::default();
        self.send_queued().await;
        lock(&self.cert_backoff).clear();
        self.give_recovery_cert().await;
        self.ask_vouches().await;
        let mut shared: BTreeMap<PublicKey, Vec<GroupId>> = BTreeMap::new();
        {
            let node = self.node();
            for (group, _) in node.groups() {
                for (peer, _) in node.poke_all(*group).pokes {
                    shared.entry(peer).or_default().push(*group);
                }
            }
        }
        let until = self.now().saturating_add(RETRY_ROUND_SECS);
        let away: Mutex<BTreeSet<PublicKey>> = Mutex::new(BTreeSet::new());
        let away_ref = &away;
        let each = |(peer, groups): (PublicKey, Vec<GroupId>)| {
            Box::pin(async move {
                // As in `step`: without a waiting Hello they'd refuse.
                self.deliver_outbox(peer).await;
                for group in groups {
                    let r = self.sync_from(group, peer, until).await;
                    if r.unreachable.contains(&peer) {
                        lock(away_ref).insert(peer);
                        break;
                    }
                }
            }) as BoxFuture<'_, ()>
        };
        let mut work: Vec<BoxFuture<'_, ()>> = shared.into_iter().map(each).collect();
        work.push(Box::pin(self.try_waiting_chats(true)));
        work.push(Box::pin(self.pick_up()));
        join_all(work).await;
        // Afterwards: by now it's known who is online to pass it on.
        let away = away.into_inner().unwrap_or_else(|e| e.into_inner());
        let leave = |peer| Box::pin(self.leave_mail(peer)) as BoxFuture<'_, ()>;
        join_all(away.into_iter().map(leave).collect()).await;
    }

    /// Syncs, then posts a chat message and delivers its keys and pokes.
    pub async fn send(&self, group: GroupId, text: &str) -> Result<(), NodeError> {
        // Catch up first, so a removal not heard of yet doesn't get the
        // new key (K21, ADR 0028).
        self.sync(group, None).await;
        let now = self.now();
        let out = self.node().send(group, text, now)?;
        self.flush(out).await;
        Ok(())
    }

    /// Removes a contact and leaves the groups shared with them
    /// ([`Node::unfriend`]). Returns at once, also without a network:
    /// [`Driver::retry`] tells the others.
    pub fn unfriend(&self, other: PublicKey) -> Result<(), NodeError> {
        let now = self.now();
        self.node().unfriend(other, now)?;
        self.say_farewells();
        Ok(())
    }

    /// Leaves `group` ([`Node::leave`]). Returns at once, also without a
    /// network: [`Driver::retry`] tells the others.
    pub fn leave(&self, group: GroupId) -> Result<(), NodeError> {
        let now = self.now();
        self.node().leave(group, now)?;
        self.say_farewells();
        Ok(())
    }

    /// Leaves new farewells to [`Driver::retry`], due now.
    fn say_farewells(&self) {
        let new = self.node().take_new_farewells();
        let mut retries = lock(&self.retries);
        for (group, peer) in new {
            let r = retries.entry(peer).or_default();
            r.pokes.insert(group);
        }
    }

    /// Starts a chat with `members`, like [`Driver::create_group`]; but if
    /// the only phones that can show two of them met don't answer, the
    /// chat waits ([`Node::wait_for_chat`], ADR 0064) and is made later, by
    /// [`Driver::retry`] or [`Driver::catch_up`], once one of them does.
    pub async fn create_chat(
        &self,
        name: &str,
        members: &[PublicKey],
    ) -> Result<Created, NodeError> {
        match self.create_group(name, members).await {
            Ok(g) => Ok(Created::Made(g)),
            Err(NodeError::OutOfReach(_)) => {
                let now = self.now();
                let n = self.node().wait_for_chat(name, members, now)?;
                lock(&self.waiting_chats)
                    .insert(n, (now + WAITING_CHAT_MIN_SECS, WAITING_CHAT_MIN_SECS));
                Ok(Created::Waiting(n))
            }
            Err(e) => Err(e),
        }
    }

    /// Tries to make the waiting chats that are due (all of them if
    /// `every`). Made: delivered as any new chat. Refused for good (two of
    /// them never met, one is no longer a contact): kept with the reason.
    /// Still nobody answering: tried again later, less often.
    async fn try_waiting_chats(&self, every: bool) {
        let now = self.now();
        let due: Vec<(u64, String, Vec<PublicKey>)> = {
            let node = self.node();
            let times = lock(&self.waiting_chats);
            node.waiting_chats()
                .filter(|w| w.problem.is_none())
                .filter(|w| every || times.get(&w.n).is_none_or(|(due, _)| *due <= now))
                .map(|w| (w.n, w.name.clone(), w.members.clone()))
                .collect()
        };
        for (n, name, members) in due {
            let made = self.create_group(&name, &members).await;
            let now = self.now();
            let failed = match made {
                Ok(g) => {
                    lock(&self.waiting_chats).remove(&n);
                    let _ = self.node().waiting_chat_made(n, g);
                    continue;
                }
                Err(e @ NodeError::Compose(_)) => {
                    not_met(&e).map(|(a, b)| WaitProblem::NotMet(a, b))
                }
                Err(NodeError::NotAContact) => {
                    let node = self.node();
                    members
                        .iter()
                        .find(|m| node.contact(**m).is_none())
                        .map(|m| WaitProblem::NotAContact(*m))
                }
                _ => None,
            };
            match failed {
                Some(problem) => {
                    lock(&self.waiting_chats).remove(&n);
                    let _ = self.node().waiting_chat_failed(n, problem);
                }
                None => {
                    let mut times = lock(&self.waiting_chats);
                    let wait = times.get(&n).map_or(WAITING_CHAT_MIN_SECS, |(_, w)| *w);
                    let next = (wait * 2).clamp(WAITING_CHAT_MIN_SECS, WAITING_CHAT_MAX_SECS);
                    times.insert(n, (now + wait, next));
                }
            }
        }
    }

    /// The owner chooses friends to vouch for them (ADR 0063): signs the
    /// new recovery cert, posts it into their groups and hands it to every
    /// contact in reach (the others get it at a later catch-up).
    pub async fn choose_recovery_friends(
        &self,
        friends: &[PublicKey],
        words: Option<&str>,
    ) -> Result<(), NodeError> {
        let now = self.now();
        let out = self.node().choose_recovery_friends(friends, words, now)?;
        self.flush(out).await;
        lock(&self.cert_backoff).clear();
        self.give_recovery_cert().await;
        Ok(())
    }

    /// Hands this phone's latest recovery cert to the contacts that don't
    /// have it yet, side by side: those whose turn it is, as each failure
    /// doubles the wait.
    async fn give_recovery_cert(&self) {
        let (owed, cert) = {
            let node = self.node();
            (node.recovery_cert_owed(), node.recovery_cert().cloned())
        };
        let Some(cert) = cert else { return };
        let now = self.now();
        let owed: Vec<PublicKey> = {
            let waits = lock(&self.cert_backoff);
            owed.into_iter()
                .filter(|p| waits.get(p).is_none_or(|b| b.due <= now))
                .collect()
        };
        let give = |peer: PublicKey| {
            let packet = Packet::Proofs(ProofSet {
                recovery: vec![cert.clone()],
                ..ProofSet::default()
            });
            Box::pin(async move {
                if matches!(self.ask(peer, packet).await, Some(Packet::Ack)) {
                    self.node().recovery_cert_given(peer);
                    lock(&self.cert_backoff).remove(&peer);
                } else {
                    let now = self.now();
                    let mut waits = lock(&self.cert_backoff);
                    waits.entry(peer).or_default().failed(now);
                }
            }) as BoxFuture<'_, ()>
        };
        join_all(owed.into_iter().map(give).collect()).await;
    }

    /// Asks `members` for their proofs and starts a group with them.
    pub async fn create_group(
        &self,
        name: &str,
        members: &[PublicKey],
    ) -> Result<GroupId, NodeError> {
        let me = self.node().id();
        let mut everyone = members.to_vec();
        everyone.push(me);
        let mut proofs = Vec::new();
        let mut silent = BTreeSet::new();
        for m in members {
            let ask = Packet::ProofsAsk {
                members: everyone.clone(),
            };
            match self.ask(*m, ask).await {
                Some(Packet::Proofs(p)) => {
                    let now = self.now();
                    self.node().learn_recovery(*m, &p.recovery, now);
                    proofs.push(p)
                }
                _ => {
                    silent.insert(*m);
                }
            }
        }
        let now = self.now();
        let made = self.node().create_group(name, members, proofs, now);
        let (group, out) = made.map_err(|e| match not_met(&e) {
            // Either of the two could have shown that they met.
            Some((a, b)) if silent.contains(&a) && silent.contains(&b) => NodeError::OutOfReach(a),
            _ => e,
        })?;
        self.flush(out).await;
        Ok(group)
    }

    /// Asks `newcomer` for their proofs and adds them to `group`.
    pub async fn add_member(&self, group: GroupId, newcomer: PublicKey) -> Result<(), NodeError> {
        self.sync(group, None).await;
        let ask = self
            .node()
            .add_proofs_ask(group)
            .ok_or(NodeError::UnknownGroup)?;
        let proofs = match self.ask(newcomer, ask).await {
            Some(Packet::Proofs(p)) => Some(p),
            _ => None,
        };
        let silent = proofs.is_none();
        let now = self.now();
        let added = self
            .node()
            .add_member(group, newcomer, proofs.unwrap_or_default(), now);
        let out = added.map_err(|e| match not_met(&e) {
            Some(_) if silent => NodeError::OutOfReach(newcomer),
            _ => e,
        })?;
        self.flush(out).await;
        Ok(())
    }

    /// Dev meeting: pastes the other phone's code and completes the
    /// meeting with them over the network if they've pasted this phone's
    /// code too. `Ok(None)`: they haven't yet; their paste completes it.
    #[cfg(feature = "dev")]
    pub async fn meet(&self, code: &str) -> Result<Option<Contact>, NodeError> {
        let now = self.now();
        let (their_cert, packet) = self.node().scan(code, now)?;
        let Some(answer) = self.exchange(&their_cert, packet).await else {
            return Ok(None);
        };
        let now = self.now();
        let done = self.node().meet_answer(answer, now)?;
        match done {
            Some((contact, out)) => {
                self.flush(out).await;
                Ok(Some(contact))
            }
            None => Ok(None),
        }
    }

    /// Meeting by touch (ADR 0045): the touch gave the other phone's touch.
    /// If this phone dials, runs the handshake and returns the meeting to
    /// show (emoji); otherwise `None`, and the other phone's handshake
    /// brings it here ([`Node::meeting`]).
    pub async fn touched(&self, theirs: &[u8]) -> Result<Option<MeetingView>, NodeError> {
        let now = self.now();
        let Some((to, mut frame)) = self.node().touched(theirs, now)? else {
            return Ok(None);
        };
        loop {
            let answer = self.meeting_request(&to, frame).await?;
            let now = self.now();
            match self.node().meeting_reply(&answer, now)? {
                MeetStep::Send(next) => frame = next,
                _ => break,
            }
        }
        let now = self.now();
        Ok(self.node().meeting(now))
    }

    pub(crate) async fn meeting_request(
        &self,
        to: &Address,
        frame: Vec<u8>,
    ) -> Result<Vec<u8>, NodeError> {
        self.net
            .request(to, firl_meet::CALLING.to_vec(), frame)
            .await
            .map_err(|_| NodeError::Meet("couldn't reach the other phone: touch again"))
    }

    /// The owner confirmed the meeting on the screen. Returns the new
    /// contact once both confirmed; `None` while the other person still
    /// has to (their confirmation completes it here too). Confirming again
    /// after a network failure sends it again.
    pub async fn confirm_meeting(&self) -> Result<Option<Contact>, NodeError> {
        let now = self.now();
        let (to, frame, done, out) = self.node().confirm_meeting(now)?;
        // The meeting's own message first: it carries the Olm Hello, so the
        // copy in the outbox is dropped once it is answered.
        let answer = self.meeting_request(&to, frame).await;
        let step = match answer {
            Ok(answer) => {
                let now = self.now();
                self.node().meeting_reply(&answer, now)
            }
            Err(e) if done.is_none() => Err(e),
            Err(_) => Ok(MeetStep::Waiting),
        };
        self.flush(out).await;
        let met = match step? {
            MeetStep::Met(contact) => Some(*contact),
            MeetStep::Cancelled => return Err(NodeError::Meet("the other person cancelled")),
            _ => done,
        };
        if let Some(peer) = met.as_ref().map(Contact::id) {
            self.deliver_outbox(peer).await;
        }
        Ok(met)
    }

    /// The owner said it isn't them (or left): the other phone is told.
    /// Tried again, as the first may go to a connection that died with
    /// their app: the transport drops it when that fails. The same frame
    /// each time, so it can only end the meeting it was made for, and a
    /// copy that did arrive is refused as already read.
    pub async fn cancel_meeting(&self) {
        let cancel = self.node().cancel_meeting();
        if let Some((to, frame)) = cancel {
            for _ in 0..CANCEL_TRIES {
                if self.meeting_request(&to, frame.clone()).await.is_ok() {
                    break;
                }
            }
        }
    }

    /// Background work, every few seconds: syncs groups contacts poked
    /// about, tries the outbox, posts acknowledgements that came due, passes
    /// on mail friends handed it (ADR 0043). A
    /// poker who can't be reached is left to [`Driver::retry`] (K36).
    /// Groups, delivery checks and outboxes are worked on side by side
    /// (K38): someone out of reach holds up nothing but their own part, and
    /// the whole step waits about one timeout at most.
    /// Returns the reports of the syncs it ran.
    pub async fn step(&self) -> Vec<(GroupId, SyncReport)> {
        let poked: Vec<_> = std::mem::take(&mut *lock(&self.poked));
        let mut by_poker: BTreeMap<PublicKey, Vec<GroupId>> = BTreeMap::new();
        for (group, via) in poked {
            let groups = by_poker.entry(via).or_default();
            if !groups.contains(&group) {
                groups.push(group);
            }
        }
        let reports: Mutex<Vec<(GroupId, SyncReport)>> = Mutex::new(Vec::new());
        let mut work: Vec<BoxFuture<'_, ()>> = Vec::new();
        for (via, groups) in by_poker {
            let reports = &reports;
            work.push(Box::pin(self.step_poker(via, groups, reports)));
        }
        // Only whoever just fetched is asked: the others may be out of reach,
        // and every one of those would cost a timeout.
        let checks = std::mem::take(&mut *lock(&self.checks));
        for (peer, group) in checks {
            let reports = &reports;
            work.push(Box::pin(async move {
                let now = self.now();
                let r = self
                    .sync_from(group, peer, now.saturating_add(RETRY_ROUND_SECS))
                    .await;
                if r.unreachable.contains(&peer) {
                    self.failed_sync(group, peer);
                }
                lock(reports).push((group, r));
            }));
        }
        work.push(Box::pin(self.pass_on()));
        join_all(work).await;
        let peers = self.node().outbox_peers();
        join_all(
            peers
                .into_iter()
                .map(|peer| Box::pin(self.deliver_outbox(peer)) as BoxFuture<'_, ()>)
                .collect(),
        )
        .await;
        let now = self.now();
        let ticked = self.node().tick(now);
        if let Ok(out) = ticked {
            self.flush(out).await;
        }
        self.say_farewells();
        reports.into_inner().unwrap_or_else(|e| e.into_inner())
    }

    /// [`Driver::step`]'s part for one poker, `via`, and the groups it
    /// poked about, in order. Pokers are served side by side; one sync
    /// serves every poker it asked. Once `via` doesn't answer, its other
    /// groups are left to [`Driver::retry`]: one try, however many groups.
    async fn step_poker(
        &self,
        via: PublicKey,
        groups: Vec<GroupId>,
        reports: &Mutex<Vec<(GroupId, SyncReport)>>,
    ) {
        for group in groups {
            let now = self.now();
            // Couldn't be reached a moment ago: they poked, so they may be
            // back, but only `retry` waits to find out.
            let waiting = lock(&self.retries).get_mut(&via).is_some_and(|r| {
                let waiting = !r.syncs.is_empty();
                if waiting {
                    r.backoff.due = now;
                }
                waiting
            });
            if waiting {
                self.sync_later(group, via, now);
                self.changes.notify();
                continue;
            }
            let asked = lock(reports)
                .iter()
                .find(|(g, r)| {
                    *g == group && (r.responders.contains(&via) || r.failed.contains(&via))
                })
                .map(|(_, r)| r.unreachable.contains(&via));
            let unreachable = match asked {
                Some(unreachable) => unreachable,
                None => {
                    // A Hello may be waiting for them: without it they can't
                    // seal their reply, and refuse.
                    self.deliver_outbox(via).await;
                    let r = self.sync(group, Some(via)).await;
                    let unreachable = r.unreachable.contains(&via);
                    lock(reports).push((group, r));
                    unreachable
                }
            };
            if unreachable {
                self.failed_sync(group, via);
            }
        }
    }

    /// `peer` didn't answer a sync of `group`: [`Driver::retry`] tries again.
    fn failed_sync(&self, group: GroupId, peer: PublicKey) {
        let now = self.now();
        self.sync_later(group, peer, now);
        if let Some(r) = lock(&self.retries).get_mut(&peer) {
            r.backoff.failed(now);
        }
        // Nothing was saved, so `retry`'s loop must be told (K39).
        self.changes.notify();
    }

    /// Syncs every group this phone has (e.g. at start-up).
    pub async fn sync_all(&self) -> Vec<(GroupId, SyncReport)> {
        let groups: Vec<GroupId> = self.node().groups().map(|(g, _)| *g).collect();
        let mut reports = Vec::new();
        for g in groups {
            reports.push((g, self.sync(g, None).await));
        }
        reports
    }

    /// Contacts, for display.
    pub fn contacts(&self) -> Vec<Contact> {
        self.node().contacts().cloned().collect()
    }
}

impl<T: Transport> Inbound for Driver<T> {
    fn answer(&self, endpoint: [u8; 32], cert: &[u8], request: &[u8]) -> Option<Vec<u8>> {
        // A meeting (ADR 0045): the caller is nobody's contact yet.
        if firl_meet::is_meet_frame(cert) {
            let now = self.now();
            // Pairwise messages it queued wait in the outbox; `step` delivers.
            let (answer, _) = self.node().answer_meeting(endpoint, request, now);
            return Some(answer);
        }
        let Some(Packet::Cert(cert)) = unframe(cert) else {
            return None;
        };
        let request = unframe(request)?;
        let now = self.now();
        let mut node = self.node();
        let from = node.accept_cert(&endpoint, &cert)?;
        let mut to_sync = Vec::new();
        let (answer, out) = node.handle(from, request, now, &mut to_sync).ok()?;
        let passes = node.has_passes();
        drop(node);
        // Pairwise replies wait in the outbox; `step` delivers them.
        let work = !to_sync.is_empty() || !out.checks.is_empty() || passes;
        lock(&self.poked).extend(to_sync);
        lock(&self.checks).extend(out.checks);
        if work {
            self.changes.notify();
        }
        Some(frame(answer))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_failure_doubles_the_wait_up_to_a_limit() {
        let mut b = Backoff::default();
        assert_eq!(b.due, 0, "the first try is due at once");
        let waits: Vec<u64> = (0..6)
            .map(|_| {
                b.failed(1000);
                b.due - 1000
            })
            .collect();
        assert_eq!(waits, [2, 4, 8, 16, 30, 30]);
    }
}
