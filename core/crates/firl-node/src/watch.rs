//! What changed on this phone since the last look, for screens and
//! notifications. Pure: it only reads the [`Node`].

use crate::node::{ChatLine, Node};
use crate::relay::Helper;
use firl_protocol::records::GroupId;
use firl_types::PublicKey;
use std::collections::{BTreeMap, BTreeSet};

/// Something a screen may want to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// A new contact.
    ContactAdded(PublicKey),
    /// Met someone who already was a contact.
    MetAgain(PublicKey),
    /// A contact got another name on this phone.
    ContactRenamed(PublicKey),
    /// A contact was removed, by either side.
    ContactRemoved(PublicKey),
    /// This phone is in a new group.
    ChatAdded(GroupId),
    /// A group's messages or members changed, more members have this
    /// phone's messages, or its unsent messages changed.
    ChatChanged(GroupId),
    /// Someone else's message that can be read. Once per message.
    MessageReceived(GroupId, ChatLine),
    /// The meeting by touch changed: emoji to show, the other confirmed or
    /// cancelled ([`Node::meeting`]). Running out of time is not reported.
    MeetingChanged,
    /// A waiting chat (ADR 0064) came, was made, failed or was cancelled.
    WaitingChatChanged(u64),
    /// Something about holding mail between this phone and a contact
    /// changed (ADR 0043): asked, answered or stopped, by either side.
    MailChanged(PublicKey),
    /// An enrolment asks this phone for its friend key (ADR 0069): make it
    /// now (`words_key_makes`), under the unlock. Once per request.
    KeyNeeded,
}

#[derive(Default, PartialEq)]
struct Seen {
    members: BTreeSet<PublicKey>,
    log: BTreeMap<PublicKey, u64>,
    /// Messages shown, and whether they could be read.
    lines: BTreeMap<(PublicKey, u64), bool>,
    /// Who has this phone's messages.
    reached: BTreeMap<PublicKey, u64>,
    /// This phone's unsent messages, and whether each was refused.
    unsent: Vec<(u64, bool)>,
    /// Which of this phone's messages wait with a friend, and for whom.
    held: BTreeSet<(u64, PublicKey)>,
}

/// What a contact said about this phone's mail, whether they ask this phone
/// to hold theirs, and whether it does.
type Mail = (Option<Helper>, bool, bool);

/// The random numbers of a meeting: every meeting has its own.
type Meeting = [[u8; 16]; 2];

/// Remembers what was already reported.
pub struct Watcher {
    /// Everyone met, their last meeting and their name here.
    contacts: BTreeMap<PublicKey, (Meeting, String)>,
    chats: BTreeMap<GroupId, Seen>,
    meeting: Option<(u64, crate::meeting::MeetingState)>,
    /// Waiting chats and whether each has a problem.
    waiting: BTreeMap<u64, bool>,
    /// Contacts with whom there is something about mail.
    mail: BTreeMap<PublicKey, Mail>,
    /// Friend-key requests already reported (operation ids).
    keys: BTreeSet<String>,
}

impl Watcher {
    /// Starts from what `node` holds now: none of it is reported as new, so
    /// opening the app doesn't announce old messages again.
    pub fn new(node: &mut Node) -> Self {
        let mut w = Watcher {
            contacts: BTreeMap::new(),
            chats: BTreeMap::new(),
            meeting: None,
            waiting: BTreeMap::new(),
            mail: BTreeMap::new(),
            keys: BTreeSet::new(),
        };
        w.changes(node);
        w
    }

    /// Everything that changed since the last call (or since `new`).
    pub fn changes(&mut self, node: &mut Node) -> Vec<Event> {
        let mut events = Vec::new();
        let me = node.id();
        for c in node.contacts() {
            let id = c.id();
            let meeting = [c.cert.body.nonce_a, c.cert.body.nonce_b];
            match self.contacts.insert(id, (meeting, c.name.clone())) {
                None => events.push(Event::ContactAdded(id)),
                Some((last, name)) => {
                    if last != meeting {
                        events.push(Event::MetAgain(id));
                    }
                    if name != c.name {
                        events.push(Event::ContactRenamed(id));
                    }
                }
            }
        }
        let meeting = node.meeting_status();
        if meeting != self.meeting {
            self.meeting = meeting;
            events.push(Event::MeetingChanged);
        }
        let gone = |id: &PublicKey| node.contact(*id).is_none();
        let removed: Vec<_> = self.contacts.keys().copied().filter(gone).collect();
        for id in removed {
            self.contacts.remove(&id);
            events.push(Event::ContactRemoved(id));
        }
        for group in node.groups().map(|(g, _)| *g).collect::<Vec<_>>() {
            let Some(g) = node.group(group) else { continue };
            // An empty copy while a first sync runs isn't a group yet.
            if !g.was_named(me) {
                continue;
            }
            let members: BTreeSet<_> = g.active_members().into_iter().collect();
            let log: BTreeMap<_, _> = g.version_vector().into_iter().collect();
            let reached = node.reached(group);
            let unsent: Vec<_> = node
                .unsent(group)
                .iter()
                .map(|u| (u.n, u.refused))
                .collect();
            let old = self.chats.get(&group);
            let held = node.held_with_friends(group);
            // Nothing arrived, and every message could be read already.
            if old.is_some_and(|o| {
                o.members == members && o.log == log && o.lines.values().all(|read| *read)
            }) {
                let moved =
                    |o: &&mut Seen| o.reached != reached || o.unsent != unsent || o.held != held;
                if let Some(o) = self.chats.get_mut(&group).filter(moved) {
                    o.reached = reached;
                    o.unsent = unsent;
                    o.held = held;
                    events.push(Event::ChatChanged(group));
                }
                continue;
            }
            let Ok(all) = node.messages(group) else {
                continue;
            };
            let mut received = Vec::new();
            let mut lines = BTreeMap::new();
            for line in all {
                let key = (line.author, line.seq);
                let readable = line.text.is_some();
                lines.insert(key, readable);
                let before = old.and_then(|o| o.lines.get(&key)).copied();
                if readable && before != Some(true) && line.author != me {
                    received.push(Event::MessageReceived(group, line));
                }
            }
            let now = Seen {
                members,
                log,
                lines,
                reached,
                unsent,
                held,
            };
            match old {
                None => events.push(Event::ChatAdded(group)),
                Some(o)
                    if o.members != now.members
                        || o.lines != now.lines
                        || o.reached != now.reached
                        || o.unsent != now.unsent
                        || o.held != now.held =>
                {
                    events.push(Event::ChatChanged(group))
                }
                Some(_) => {}
            }
            events.append(&mut received);
            self.chats.insert(group, now);
        }
        let waiting: BTreeMap<u64, bool> = node
            .waiting_chats()
            .map(|w| (w.n, w.problem.is_some()))
            .collect();
        for n in self
            .waiting
            .keys()
            .chain(waiting.keys())
            .collect::<BTreeSet<_>>()
        {
            if self.waiting.get(n) != waiting.get(n) {
                events.push(Event::WaitingChatChanged(*n));
            }
        }
        self.waiting = waiting;
        let asks: BTreeSet<PublicKey> = node.hold_requests().copied().collect();
        let mail: BTreeMap<PublicKey, Mail> = (self.contacts.keys().copied())
            .map(|id| {
                let holds = node.holds_mail_for(id);
                (id, (node.helper(id), asks.contains(&id), holds))
            })
            .filter(|(_, m)| *m != (None, false, false))
            .collect();
        for id in self.contacts.keys() {
            if self.mail.get(id) != mail.get(id) {
                events.push(Event::MailChanged(*id));
            }
        }
        self.mail = mail;
        let keys: BTreeSet<String> = node
            .words_key_makes()
            .into_iter()
            .map(|(id, _, _)| id)
            .collect();
        if keys.iter().any(|id| !self.keys.contains(id)) {
            events.push(Event::KeyNeeded);
        }
        self.keys = keys;
        events
    }
}
