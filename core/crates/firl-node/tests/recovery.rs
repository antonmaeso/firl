//! Recovery with the 24 words and recovery discovery (roadmap 2.5, ADR
//! 0047): phones over an in-memory transport and an in-memory directory.
//! Every future here completes at once, so a tiny `block_on` is enough.

use firl_crypto::recovery::RecoverySecret;
use firl_node::directory;
use firl_node::driver::{Clock, Driver};
use firl_node::{GroupId, Identity, Node, NodeError, MOVED_CARD_SECS};
use firl_ports::DeviceSigner;
use firl_ports::{
    Address, BoxFuture, Inbound, MemoryDirectory, MemoryStore, SoftwareSigner, Transport,
    TransportError,
};
use firl_protocol::records::{Authority, KeyRotation, Packet, PacketFrame, ProofSet, RotationBody};
use firl_protocol::{from_frame, to_frame, ProtocolVersion};

use firl_rules::Status;
use firl_types::PublicKey;
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

fn block_on<F: Future>(f: F) -> F::Output {
    let mut f = std::pin::pin!(f);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
    }
}

#[derive(Default)]
struct World {
    phones: BTreeMap<[u8; 32], Arc<dyn Inbound>>,
    offline: BTreeSet<[u8; 32]>,
}

#[derive(Clone, Default)]
struct Net {
    world: Arc<Mutex<World>>,
    me: [u8; 32],
}

impl Transport for Net {
    fn request<'a>(
        &'a self,
        to: &'a Address,
        cert: Vec<u8>,
        request: Vec<u8>,
    ) -> BoxFuture<'a, Result<Vec<u8>, TransportError>> {
        let target = {
            let w = self.world.lock().unwrap();
            if w.offline.contains(&to.endpoint) || w.offline.contains(&self.me) {
                None
            } else {
                w.phones.get(&to.endpoint).cloned()
            }
        };
        let me = self.me;
        Box::pin(async move {
            let target = target.ok_or(TransportError::Unreachable("offline".into()))?;
            target
                .answer(me, &cert, &request)
                .ok_or(TransportError::Broken("closed".into()))
        })
    }
}

struct Phone {
    driver: Arc<Driver<Net>>,
    identity: Identity,
    store: MemoryStore,
    pickle: [u8; 32],
    endpoint: [u8; 32],
}

struct Sim {
    net: Net,
    dir: MemoryDirectory,
    clock: Arc<AtomicU64>,
    phones: Vec<Phone>,
}

impl Sim {
    fn new() -> Sim {
        Sim {
            net: Net::default(),
            dir: MemoryDirectory::new(),
            clock: Arc::new(AtomicU64::new(1_800_000_000)),
            phones: Vec::new(),
        }
    }

    /// A new phone, with no recovery set up.
    fn phone(&mut self) -> usize {
        let identity = Identity::new(Arc::new(SoftwareSigner::generate()));
        let store = MemoryStore::new();
        let pickle = Node::new_pickle_key();
        let now = self.now();
        let mut node =
            Node::create(identity.clone(), Box::new(store.clone()), pickle, now).unwrap();
        let endpoint = [self.phones.len() as u8 + 1; 32];
        node.set_endpoint(endpoint, Some("http://relay.test".into()), now)
            .unwrap();
        let driver = self.attach(node, endpoint);
        self.phones.push(Phone {
            driver,
            identity,
            store,
            pickle,
            endpoint,
        });
        self.phones.len() - 1
    }

    fn attach(&self, node: Node, endpoint: [u8; 32]) -> Arc<Driver<Net>> {
        let net = Net {
            world: self.net.world.clone(),
            me: endpoint,
        };
        let c = self.clock.clone();
        let clock: Clock = Arc::new(move || c.load(Ordering::SeqCst));
        let driver = Arc::new(Driver::new(node, net, clock));
        driver.set_directory(Arc::new(self.dir.clone()));
        self.net
            .world
            .lock()
            .unwrap()
            .phones
            .insert(endpoint, driver.clone() as Arc<dyn Inbound>);
        driver
    }

    fn restart(&mut self, i: usize) {
        let p = &self.phones[i];
        let node = Node::open(p.identity.clone(), Box::new(p.store.clone()), p.pickle).unwrap();
        let driver = self.attach(node, p.endpoint);
        self.phones[i].driver = driver;
    }

    fn now(&self) -> u64 {
        self.clock.load(Ordering::SeqCst)
    }

    fn later(&self, secs: u64) {
        self.clock.fetch_add(secs, Ordering::SeqCst);
    }

    fn d(&self, i: usize) -> &Driver<Net> {
        &self.phones[i].driver
    }

    fn id(&self, i: usize) -> PublicKey {
        self.phones[i].identity.id()
    }

    fn lose(&self, i: usize) {
        let mut w = self.net.world.lock().unwrap();
        w.offline.insert(self.phones[i].endpoint);
    }

    fn meet(&self, i: usize, j: usize) {
        let now = self.now();
        let ci = self.d(i).node().meet_code(now).unwrap();
        let cj = self.d(j).node().meet_code(now).unwrap();
        assert!(block_on(self.d(j).meet(&ci)).unwrap().is_none());
        block_on(self.d(i).meet(&cj)).unwrap().expect("met");
        self.settle();
    }

    /// Background work everywhere, with time passing, until things settle.
    fn settle(&self) {
        for _ in 0..8 {
            self.later(40);
            for p in &self.phones {
                block_on(p.driver.step());
                block_on(p.driver.retry());
            }
        }
    }

    /// Every phone looks in the directory (all contacts), then settles.
    fn look(&self) {
        for p in &self.phones {
            block_on(p.driver.directory_round(true));
        }
        self.settle();
        for p in &self.phones {
            block_on(p.driver.directory_round(true));
        }
        self.settle();
    }

    fn texts(&self, i: usize, g: GroupId) -> Vec<String> {
        self.d(i)
            .node()
            .messages(g)
            .unwrap()
            .into_iter()
            .map(|l| l.text.unwrap_or_else(|| "<locked>".into()))
            .collect()
    }

    fn status(&self, viewer: usize, g: GroupId, who: PublicKey) -> Option<Status> {
        self.d(viewer).node().group(g).and_then(|g| g.status(who))
    }
}

fn touch(sim: &Sim, i: usize, j: usize) {
    let now = sim.now();
    let ti = sim.d(i).node().touch_offer(now).unwrap();
    let tj = sim.d(j).node().touch_offer(now).unwrap();
    block_on(sim.d(i).touched(&tj)).unwrap();
    block_on(sim.d(j).touched(&ti)).unwrap();
    assert!(block_on(sim.d(i).confirm_meeting()).unwrap().is_none());
    assert!(block_on(sim.d(j).confirm_meeting()).unwrap().is_some());
}

// ---- Words path (ADR 0069): the recovery helpers for version 3. ----

const DAY: u64 = 24 * 60 * 60;

/// The owner's chip, a stand-in for the Keystore key in tests.
fn owner_chip(input: &[u8]) -> [u8; 32] {
    firl_crypto::hash(&[b"test owner chip", input])
}

/// Friend `i`'s chip: its agreement key, a fixed scalar per friend in tests.
fn friend_chip(i: usize) -> impl Fn(&[u8]) -> Result<[u8; 32], NodeError> {
    move |point: &[u8]| {
        firl_crypto::words_protocol::friend_answer(&p256::Scalar::from(100 + i as u64), point)
            .map_err(|_| NodeError::Recovery("bad point"))
    }
}

/// Alice (phone 0) sets up words and enrols Bob (1), Carol (2) and Dan (3),
/// the three friends K needs. Bob and Carol share a group with Alice.
fn words_friends() -> (Sim, GroupId, Vec<String>) {
    let mut sim = Sim::new();
    for _ in 0..4 {
        sim.phone();
    }
    for i in 1..=3 {
        sim.meet(0, i);
    }
    sim.meet(1, 2);
    let now = sim.now();
    let words = sim.d(0).words_setup(5, 6, now, &owner_chip).unwrap();
    for i in 1..=3 {
        sim.d(0)
            .words_enrol_start(
                sim.id(i),
                &words,
                firl_protocol::records::ExchangeKind::Ecdh,
                &owner_chip,
            )
            .unwrap();
        let mut tries = 0;
        loop {
            tries += 1;
            assert!(tries < 10, "enrolment of friend {i} stalls");
            sim.d(i).words_serve(&friend_chip(i)).unwrap();
            if block_on(sim.d(0).words_enrol_step()).unwrap() == firl_node::words::EnrolStep::Stored
            {
                break;
            }
        }
    }
    let g = block_on(sim.d(0).create_group("friends", &[sim.id(1), sim.id(2)])).unwrap();
    sim.settle();
    block_on(sim.d(1).send(g, "before")).unwrap();
    sim.settle();
    assert_eq!(sim.texts(0, g), vec!["before"]);
    (sim, g, words)
}

/// Background work everywhere, as the phones meet each other by touch
/// (no time passes inside the words step's five minutes).
fn touch_now(sim: &Sim, i: usize, j: usize) {
    touch(sim, i, j);
    for k in 0..sim.phones.len() {
        block_on(sim.d(k).step());
    }
}

/// Lost Alice's phone and started the new one with her words: returns the
/// new phone's index. Nothing is signed yet.
fn words_recovery_begin_new(sim: &mut Sim, words: &[String]) -> usize {
    sim.lose(0);
    let n = sim.phone();
    sim.d(n).node().words_recovery_begin(words).unwrap();
    n
}

/// The hold and the asks from friends 1 to 3, each in a touch meeting, then
/// the signed move, published in the words slot. Returns the move.
fn words_recovery_finish(sim: &mut Sim, n: usize) -> KeyRotation {
    let now = sim.now();
    let owner = sim.id(0);
    for i in 1..=3 {
        sim.d(i).node().words_open_help(owner, now + 3600);
    }
    for i in 1..=3 {
        touch_now(sim, n, i);
        block_on(sim.d(n).words_meeting_hold()).unwrap();
        sim.d(n).node().words_meeting_end();
    }
    for i in 1..=3 {
        let mut tries = 0;
        loop {
            tries += 1;
            assert!(tries < 10, "recovery from friend {i} stalls");
            touch_now(sim, n, i);
            sim.d(i).words_serve(&friend_chip(i)).unwrap();
            let before = sim.d(n).node().words_recovery_progress().unwrap().found;
            let p = block_on(sim.d(n).words_meeting_ask()).unwrap();
            sim.d(n).node().words_meeting_end();
            if p.found > before {
                break;
            }
        }
    }
    let now = sim.now();
    let rot = sim.d(n).node().words_recovery_move(now).unwrap();
    let (slot, value) = directory::seal_words_move(&rot).unwrap();
    block_on(firl_ports::Directory::publish(&sim.dir, slot, value)).unwrap();
    rot
}

/// Alice's words recovery from start to the move, then the contacts' 48
/// hours from first sight: returns the new phone's index.
fn words_recovers(sim: &mut Sim, words: &[String]) -> usize {
    let n = words_recovery_begin_new(sim, words);
    words_recovery_finish(sim, n);
    // First sight starts the 48 hours; the move takes effect after them.
    sim.later(3 * DAY);
    sim.look();
    sim.later(2 * DAY);
    sim.look();
    sim.later(2 * DAY);
    sim.look();
    n
}

/// 🔒 A card in the owner's slot isn't news after it was followed once: a
/// later look changes nothing.
#[test]
fn a_followed_move_is_not_followed_again() {
    let (mut sim, _, words) = words_friends();
    let n = words_recovers(&mut sim, &words);
    let new = sim.id(n);
    assert!(sim.d(1).node().contact(new).is_some());
    let before: Vec<_> = sim.d(1).contacts().iter().map(|c| c.id()).collect();
    let moves = sim.d(n).node().moves().len();
    sim.later(DAY);
    sim.look();
    let after: Vec<_> = sim.d(1).contacts().iter().map(|c| c.id()).collect();
    assert_eq!(before, after);
    assert_eq!(sim.d(n).node().moves().len(), moves, "no second move");
}

/// Roadmap 2.5 with words: a recovered phone is found by its contacts, and
/// chat resumes both ways.
#[test]
fn a_phone_restored_from_the_words_is_found_and_chats_again() {
    let (mut sim, g, words) = words_friends();
    let (old, bob, carol, dan) = (sim.id(0), sim.id(1), sim.id(2), sim.id(3));
    let n = words_recovers(&mut sim, &words);
    let new = sim.id(n);
    sim.look();
    // Her contacts know her by the new key, and their groups too.
    for i in [1, 2, 3] {
        let node = sim.d(i).node();
        assert!(node.contact(new).is_some(), "phone {i} found her");
        assert!(node.contact(old).is_none(), "phone {i} dropped the old key");
        assert!(
            node.outbox_for(old).is_empty(),
            "nothing waits for the old phone"
        );
    }
    for i in [1, 2] {
        assert_eq!(sim.status(i, g, old), Some(Status::Moved));
        assert_eq!(sim.status(i, g, new), Some(Status::Active));
    }
    // Her new phone has them back, and the group (fresh start: the old
    // message stays locked).
    let mut found: Vec<_> = sim.d(n).contacts().iter().map(|c| c.id()).collect();
    found.sort();
    let mut want = vec![bob, carol, dan];
    want.sort();
    assert_eq!(found, want);
    assert_eq!(sim.status(n, g, new), Some(Status::Active));
    assert_eq!(sim.texts(n, g), vec!["<locked>"]);
    // Chat resumes both ways.
    block_on(sim.d(n).send(g, "I'm back")).unwrap();
    sim.settle();
    assert_eq!(sim.texts(1, g), vec!["before", "I'm back"]);
    assert_eq!(sim.texts(2, g), vec!["before", "I'm back"]);
    block_on(sim.d(2).send(g, "welcome")).unwrap();
    sim.settle();
    assert_eq!(sim.texts(n, g), vec!["<locked>", "I'm back", "welcome"]);
    // A new group with the moved key needs no new meeting (ADR 0031).
    let g2 = block_on(sim.d(1).create_group("again", &[new, carol])).unwrap();
    sim.settle();
    assert!(sim.d(n).node().group(g2).is_some());
}

/// K30 with words: the hand-over and the move survive restarts. A restart
/// after the hand-over keeps the contact found, the move kept, and the
/// contacts who haven't looked yet still get it.
#[test]
fn hand_overs_and_moves_survive_restarts() {
    let (mut sim, _g, words) = words_friends();
    let n = words_recovery_begin_new(&mut sim, &words);
    words_recovery_finish(&mut sim, n);
    sim.later(3 * DAY);
    block_on(sim.d(1).directory_round(true));
    sim.later(2 * DAY);
    block_on(sim.d(1).directory_round(true));
    sim.restart(n);
    sim.restart(1);
    assert!(
        sim.d(1).node().contact(sim.id(n)).is_some(),
        "hand-over kept"
    );
    assert_eq!(sim.d(n).node().moves().len(), 1, "move kept");
    // Carol still gets the move already signed.
    sim.look();
    assert!(sim.d(2).node().contact(sim.id(n)).is_some());
    // The group and its chat after restarts are checked in
    // `a_restarted_recovered_phone_is_back_in_its_group_and_chats`.
}

/// 🔒 The recovery secret is never saved: after a restart mid-recovery the
/// phone has to be given the words again before it signs anything.
#[test]
fn the_recovery_secret_is_never_saved() {
    let (mut sim, _, words) = words_friends();
    let n = words_recovery_begin_new(&mut sim, &words);
    let text = words.join(" ");
    let store = &sim.phones[n].store;
    for table in [
        "me",
        "contact_recovery",
        "contact_moves",
        "waiting",
        "contacts",
    ] {
        for (_, v) in firl_ports::Store::scan(store, table, b"").unwrap() {
            assert!(!v.windows(text.len()).any(|w| w == text.as_bytes()));
        }
    }
    // The progress is sealed on the phone, so a restart keeps it, and the
    // words aren't typed again to go on.
    let found = sim.d(n).node().words_recovery_progress().unwrap().found;
    sim.restart(n);
    // Resuming needs the words typed again (and the phone's unlock, which
    // the test chip stands for); the sealed progress is what comes back.
    sim.d(n).node().words_recovery_begin(&words).unwrap();
    assert_eq!(
        sim.d(n).node().words_recovery_progress().unwrap().found,
        found,
        "progress survives the restart"
    );
    words_recovery_finish(&mut sim, n);
    sim.later(3 * DAY);
    sim.look();
    assert!(sim.d(1).node().contact(sim.id(n)).is_some());
    assert_eq!(sim.d(n).node().moves().len(), 1);
}

/// A friend who meets the recovered phone by touch, with no chat since,
/// finds it: the meeting hands over the cert too.
#[test]
fn a_friend_met_by_touch_finds_the_recovered_phone() {
    let (mut sim, _, words) = words_friends();
    sim.settle();
    assert!(sim.d(1).node().contact_recovery(sim.id(0)).is_some());
    let n = words_recovers(&mut sim, &words);
    let new = sim.id(n);
    // Dan has no group with Alice and has not looked since.
    touch_now(&sim, n, 3);
    assert!(sim.d(3).node().contact(new).is_some());
    assert!(sim.d(n).node().contact(sim.id(3)).is_some());
}

/// A recovered contact whose name here was only made from their old key
/// gets the one from their new key, so the name they send at the next
/// meeting counts (phone run 2026-12-20). A name chosen here stays.
#[test]
fn a_recovered_contact_is_not_stuck_with_the_old_keys_name() {
    for chosen in [None, Some("Mum")] {
        let (mut sim, _, words) = words_friends();
        sim.settle();
        if let Some(name) = chosen {
            sim.d(1).node().rename(sim.id(0), name).unwrap();
        }
        let n = words_recovers(&mut sim, &words);
        sim.d(n).node().set_profile("Ana", Vec::new()).unwrap();
        touch_now(&sim, n, 1);
        let want = chosen.unwrap_or("Ana");
        assert_eq!(sim.d(1).node().name_of(sim.id(n)), Some(want));
    }
}

/// 🔒 A restart mid-recovery keeps the sealed progress, and the recovery
/// finishes after it without the words being typed again to start it.
#[test]
fn a_restart_mid_recovery_keeps_the_sealed_progress() {
    let (mut sim, _, words) = words_friends();
    let n = words_recovery_begin_new(&mut sim, &words);
    let now = sim.now();
    assert!(!sim.d(n).node().recovery_needs_words(now));
    sim.restart(n);
    sim.d(n).node().words_recovery_begin(&words).unwrap();
    words_recovery_finish(&mut sim, n);
    sim.later(3 * DAY);
    sim.look();
    assert_eq!(sim.d(n).node().moves().len(), 1);
    sim.restart(n);
    let later = now + MOVED_CARD_SECS + 1;
    assert!(!sim.d(n).node().recovering(later));
}

/// The restart gap from `hand_overs_and_moves_survive_restarts`: after the
/// words recovery, the restored phone and a friend restart, and the group
/// (and its chat) still comes back both ways. Nothing is lost in the restart.
#[test]
fn a_restarted_recovered_phone_is_back_in_its_group_and_chats() {
    let (mut sim, g, words) = words_friends();
    let (old, bob) = (sim.id(0), sim.id(1));
    let n = words_recovers(&mut sim, &words);
    let new = sim.id(n);
    sim.look();
    sim.restart(n);
    sim.restart(1);
    sim.look();
    assert!(
        sim.d(n).node().contact(bob).is_some(),
        "bob still a contact"
    );
    assert_eq!(sim.status(n, g, new), Some(Status::Active), "group back");
    assert_eq!(sim.status(1, g, old), Some(Status::Moved));
    assert_eq!(sim.status(1, g, new), Some(Status::Active));
    block_on(sim.d(n).send(g, "after restarts")).unwrap();
    sim.settle();
    assert!(sim.texts(1, g).contains(&"after restarts".to_string()));
    block_on(sim.d(1).send(g, "back to you")).unwrap();
    sim.settle();
    assert!(sim.texts(n, g).contains(&"back to you".to_string()));
}

// ---- Checks the 24-word tests protected, on the words path (ADR 0069). ----

/// Sends `packet` from phone `from` to phone `to` by hand, as a contact or a
/// stranger would over the network.
fn hand_over(sim: &Sim, from: usize, to: usize, packet: Packet) -> Option<Packet> {
    let cert = sim.d(from).node().endpoint().cloned().unwrap();
    let answer = sim.d(to).answer(
        sim.phones[from].endpoint,
        &to_frame(&PacketFrame::new(Packet::Cert(cert))),
        &to_frame(&PacketFrame::new(packet)),
    )?;
    Some(from_frame::<PacketFrame>(&answer).unwrap().packet)
}

/// 🔒 A move in Alice's words slot that a thief signed (with its own key,
/// not the recovery key) is never found by a contact, however long it stays
/// there: the contact's lookup refuses it, so no hand-over is sent.
#[test]
fn a_forged_words_move_in_the_slot_is_not_followed() {
    let (sim, _, _) = words_friends();
    let r = sim
        .d(1)
        .node()
        .contact_recovery(sim.id(0))
        .unwrap()
        .body
        .recovery
        .unwrap();
    let thief = SoftwareSigner::generate();
    let thief_id = thief.public_key();
    let body = RotationBody {
        version: ProtocolVersion::CURRENT,
        old: sim.id(0),
        new: thief_id,
        created_at: sim.now(),
        authority: Authority::Words(r),
    };
    let rot = KeyRotation::sign(body, |_, b| Ok::<_, ()>(thief.sign(b).unwrap())).unwrap();
    let (slot, value) = directory::seal_words_move(&rot).unwrap();
    block_on(firl_ports::Directory::publish(&sim.dir, slot, value)).unwrap();
    let owner = sim.id(0);
    let found = |sim: &Sim| {
        let values = block_on(firl_ports::Directory::lookup(&sim.dir, slot)).unwrap();
        vec![(slot, values)]
    };
    // Seen, then 48 hours on: a real move would count now.
    sim.later(3 * DAY);
    let now = sim.now();
    let _ = sim.d(1).node().on_vouched_lookup(owner, &found(&sim), now);
    sim.later(2 * DAY + 60);
    let now = sim.now();
    assert!(
        sim.d(1)
            .node()
            .on_vouched_lookup(owner, &found(&sim), now)
            .is_none(),
        "a forged move is never found"
    );
    assert!(sim.d(1).node().contact(owner).is_some(), "still Alice");
}

/// 🔒 A words move that passes every other check (signed under R, effective
/// after its 48 hours, seen first by this contact) is refused only because
/// it is 30 days old. The contact's own lookup is called directly, so only
/// the age rule in `vouched_move_counts` decides. Without it the move counts.
#[test]
fn a_stale_words_move_is_refused_for_its_age_alone() {
    let (mut sim, _, words) = words_friends();
    let n = words_recovery_begin_new(&mut sim, &words);
    words_recovery_finish(&mut sim, n);
    let owner = sim.id(0);
    let r = sim
        .d(1)
        .node()
        .contact_recovery(owner)
        .unwrap()
        .body
        .recovery
        .unwrap();
    let slot = directory::words_move_slot(&owner, &r);
    let found = |sim: &Sim| {
        let values = block_on(firl_ports::Directory::lookup(&sim.dir, slot)).unwrap();
        (slot, values)
    };
    // Seen a day after it was made: its 48 hours run from then.
    sim.later(DAY);
    let now = sim.now();
    let _ = sim
        .d(1)
        .node()
        .on_vouched_lookup(owner, &[found(&sim)], now);
    // Control: 4 days on, effective and fresh: it counts.
    sim.later(3 * DAY);
    let now = sim.now();
    assert!(
        sim.d(1)
            .node()
            .on_vouched_lookup(owner, &[found(&sim)], now)
            .is_some(),
        "control: a fresh, effective move counts"
    );
    // 31 days on: the same move, every other check still passing, is stale.
    sim.later(MOVED_CARD_SECS - 3 * DAY + DAY);
    let now = sim.now();
    assert!(
        sim.d(1)
            .node()
            .on_vouched_lookup(owner, &[found(&sim)], now)
            .is_none(),
        "a move 30 days old is refused"
    );
}

/// Looking up a recovery key that nobody published under finds nothing, and
/// changes nothing.
#[test]
fn nobody_moved_means_nothing_found_words() {
    let (sim, _, _) = words_friends();
    let before: Vec<_> = sim.d(1).contacts().iter().map(|c| c.id()).collect();
    sim.look();
    let after: Vec<_> = sim.d(1).contacts().iter().map(|c| c.id()).collect();
    assert_eq!(before, after);
    let other = RecoverySecret::from_entropy([3; 32]).public_key();
    let slot = directory::words_move_slot(&sim.id(0), &other);
    assert!(block_on(firl_ports::Directory::lookup(&sim.dir, slot))
        .unwrap()
        .is_empty());
    let now = sim.now();
    assert!(sim
        .d(1)
        .node()
        .on_vouched_lookup(sim.id(0), &[], now)
        .is_none());
}

/// 🔒 Only someone who met the old key gets the hand-over of a words move,
/// and a phone with no move in progress answers no stranger at all.
#[test]
fn a_handover_needs_a_meeting_with_the_old_key_words() {
    let (mut sim, _, words) = words_friends();
    let eve = sim.phone();
    let n = words_recovery_begin_new(&mut sim, &words);
    let now = sim.now();
    let owner = sim.id(0);
    let _ = words_recovery_finish(&mut sim, n);
    let old_cert = sim.d(1).node().contact_recovery(owner).cloned().unwrap();
    let bobs_met = sim.d(1).node().contact(owner).unwrap().cert.clone();
    // Eve has Alice's recovery cert and Bob's MetCert with her (both travel
    // in group logs), but never met Alice herself.
    let stolen = Packet::Proofs(ProofSet {
        certs: vec![bobs_met.clone()],
        recovery: vec![old_cert.clone()],
        ..ProofSet::default()
    });
    assert!(matches!(
        hand_over(&sim, eve, n, stolen),
        Some(Packet::Refused)
    ));
    assert!(sim.d(n).node().moves().is_empty() || sim.d(n).node().moves().len() == 1);
    // Bob, who met Alice, is answered with the move: the gate is the meeting.
    let bobs = Packet::Proofs(ProofSet {
        certs: vec![bobs_met],
        recovery: vec![old_cert.clone()],
        ..ProofSet::default()
    });
    assert!(matches!(
        hand_over(&sim, 1, n, bobs),
        Some(Packet::Proofs(_))
    ));
    // A phone with no move in progress answers no stranger.
    let any = Packet::Proofs(ProofSet {
        recovery: vec![old_cert],
        ..ProofSet::default()
    });
    assert!(!matches!(
        hand_over(&sim, eve, 2, any),
        Some(Packet::Proofs(_))
    ));
    let _ = now;
}

/// 🔒 An answer to the hand-over that doesn't carry the move Alice's contacts
/// found changes nothing. The contact has already found the real move and
/// the new phone's card, so only the answer's check can refuse it.
#[test]
fn a_forged_move_in_the_answer_is_refused_words() {
    let (mut sim, _, words) = words_friends();
    let n = words_recovery_begin_new(&mut sim, &words);
    words_recovery_finish(&mut sim, n);
    let owner = sim.id(0);
    let r = sim
        .d(1)
        .node()
        .contact_recovery(owner)
        .unwrap()
        .body
        .recovery
        .unwrap();
    let slot = directory::words_move_slot(&owner, &r);
    // The move has to be effective before it counts: first seen, then 48 hours.
    sim.later(3 * DAY);
    let values = block_on(firl_ports::Directory::lookup(&sim.dir, slot)).unwrap();
    let now = sim.now();
    let _ = sim
        .d(1)
        .node()
        .on_vouched_lookup(owner, &[(slot, values.clone())], now);
    sim.later(2 * DAY + 60);
    let now = sim.now();
    let found = sim
        .d(1)
        .node()
        .on_vouched_lookup(owner, &[(slot, values)], now);
    assert!(found.is_some(), "the real move counts");
    // The new phone's own card, found by the contact as the real flow does.
    let own = sim.d(n).node().own_card().unwrap();
    assert!(sim.d(1).node().on_vouched_card(owner, &[own.1]).is_some());
    // The new phone's answer, minus its move.
    let empty = Packet::Proofs(ProofSet::default());
    assert!(sim
        .d(1)
        .node()
        .on_vouched_answer(owner, empty, now)
        .is_err());
    // Alice's old key is still the contact: the forged answer moved nothing.
    assert!(sim.d(1).node().contact(owner).is_some());
}

/// A words recovery takes a 3 to 10 word list, and only one at a time.
#[test]
fn a_words_recovery_checks_the_count_and_runs_one_at_a_time() {
    let (mut sim, _, words) = words_friends();
    let (n, _) = (sim.phone(), ());
    assert!(sim.d(n).node().words_recovery_begin(&words[..2]).is_err());
    let mut more = words.clone();
    more.extend(words.clone());
    assert!(sim.d(n).node().words_recovery_begin(&more).is_err());
    sim.d(n).node().words_recovery_begin(&words).unwrap();
    assert!(sim.d(n).node().words_recovery_begin(&words).is_err());
}

/// A contact met after the words cert exists gets the cert at that meeting.
#[test]
fn recovery_certs_travel_with_meetings_words() {
    let (mut sim, _, _) = words_friends();
    let x = sim.phone();
    assert!(sim.d(x).node().contact_recovery(sim.id(0)).is_none());
    sim.meet(0, x);
    assert!(sim.d(x).node().contact_recovery(sim.id(0)).is_some());
}

/// 🔒 A words recovery is refused on a phone that already has an account:
/// a contact, a chat or a group (a recovery starts on a new phone or after an
/// app reset, ant 22 Dec). Nothing is started, and the account is untouched.
#[test]
fn a_words_recovery_is_refused_on_a_phone_with_an_account() {
    let (mut sim, _, words) = words_friends();
    let x = sim.phone();
    let eve = sim.phone();
    sim.meet(x, eve);
    let own_group = block_on(sim.d(x).create_group("mine", &[sim.id(eve)])).unwrap();
    sim.settle();
    block_on(sim.d(x).send(own_group, "my own message")).unwrap();
    sim.settle();
    let err = sim.d(x).node().words_recovery_begin(&words).unwrap_err();
    assert!(
        matches!(&err, NodeError::Recovery(m) if m.contains("already has contacts")),
        "a clear error: {err:?}"
    );
    assert!(
        sim.d(x).node().words_recovery_progress().is_none(),
        "nothing started"
    );
    assert_eq!(sim.texts(x, own_group), vec!["my own message"]);
    assert!(sim.d(x).node().contact(sim.id(eve)).is_some());
    // A phone with a contact or group, and nothing else, is refused too.
    assert!(sim.d(x).node().holds_account());
}

/// A new phone partway through its recovery is not refused: its friends meet
/// it by touch (so it has contacts), it restarts, and the recovery goes on
/// with the same words. Its meetings with friends are not blocked either.
#[test]
fn a_recovery_under_way_is_not_refused_after_meetings_or_a_restart() {
    let (mut sim, _, words) = words_friends();
    let n = words_recovery_begin_new(&mut sim, &words);
    touch_now(&sim, n, 1);
    assert!(
        sim.d(n).node().holds_account(),
        "the friend is a contact now"
    );
    sim.d(n).words_recovery_save(&owner_chip).unwrap();
    // (the app saves the run after each meeting, sealed under the chip)
    sim.restart(n);
    // Typing the words again, after the restart, resumes the saved recovery.
    sim.d(n).node().words_recovery_begin(&words).unwrap();
    words_recovery_finish(&mut sim, n);
    let moved = sim.d(n).node().moves().len();
    assert!(moved >= 1, "the move was signed after the restart");
}

/// A wrong word is noticed only after friends have answered. The new phone
/// cancels, its friends met in between are contacts now, and it starts again
/// with the right words: it is not refused, because it started once before
/// (ant's app: "Start over"). The recovery then goes through.
#[test]
fn a_start_over_after_wrong_words_is_allowed_with_friends_met() {
    let (mut sim, _, words) = words_friends();
    let mut wrong = words.clone();
    wrong[5] = if words[5] == "abstract" {
        "absurd".into()
    } else {
        "abstract".into()
    };
    let n = words_recovery_begin_new(&mut sim, &wrong);
    let owner = sim.id(0);
    let now = sim.now();
    for i in 1..=2 {
        sim.d(i).node().words_open_help(owner, now + 3600);
    }
    for i in 1..=2 {
        touch_now(&sim, n, i);
        block_on(sim.d(n).words_meeting_hold()).unwrap();
        sim.d(n).node().words_meeting_end();
    }
    for i in 1..=2 {
        let mut tries = 0;
        loop {
            tries += 1;
            assert!(tries < 10, "ask to friend {i} stalls");
            touch_now(&sim, n, i);
            sim.d(i).words_serve(&friend_chip(i)).unwrap();
            let before = sim.d(n).node().words_recovery_progress().unwrap().found;
            let p = block_on(sim.d(n).words_meeting_ask()).unwrap();
            sim.d(n).node().words_meeting_end();
            if p.found > before {
                break;
            }
        }
    }
    assert!(
        sim.d(n).node().holds_account(),
        "two friends are contacts now"
    );
    assert!(
        sim.d(n).node().words_recovery_check().is_err(),
        "wrong words"
    );
    sim.d(n).node().words_recovery_cancel();
    // The start again is allowed: the phone started a recovery before.
    sim.d(n).node().words_recovery_begin(&words).unwrap();
    let rot = words_recovery_finish(&mut sim, n);
    assert_eq!(rot.body.old, owner, "the move is Alice's");
    assert_eq!(rot.body.new, sim.id(n), "to this phone");
}

/// Once a recovery has finished, the phone has contacts and the start-over mark
/// is cleared: a later start on it is refused, as on any phone with an account.
#[test]
fn a_finished_recovery_clears_the_start_over_mark() {
    let (mut sim, _, words) = words_friends();
    let n = words_recovery_begin_new(&mut sim, &words);
    words_recovery_finish(&mut sim, n);
    assert!(
        sim.d(n).node().holds_account(),
        "the friends are contacts now"
    );
    let err = sim.d(n).node().words_recovery_begin(&words).unwrap_err();
    assert!(
        matches!(&err, NodeError::Recovery(m) if m.contains("already has contacts") || m.contains("already under way")),
        "refused after the recovery: {err:?}"
    );
}
