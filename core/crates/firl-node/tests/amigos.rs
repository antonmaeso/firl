//! Three Amigos recovery (ADR 0063): friends vouch in person for the new
//! phone of someone who lost theirs, and contacts follow the move after 48
//! hours. Phones over an in-memory transport and directory; the clock is
//! moved on by hand, so days pass in milliseconds.

use firl_node::driver::{Clock, Driver};
use firl_node::{GroupId, Identity, Node};
use firl_ports::{
    Address, BoxFuture, Inbound, MemoryDirectory, MemoryStore, SoftwareSigner, Transport,
    TransportError,
};
use firl_types::PublicKey;
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

const HOUR: u64 = 60 * 60;
const DAY: u64 = 24 * HOUR;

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

    /// A new phone; with recovery set up, its 24 words.
    fn phone(&mut self, recovery: bool) -> (usize, Option<String>) {
        let identity = Identity::new(Arc::new(SoftwareSigner::generate()));
        let store = MemoryStore::new();
        let pickle = Node::new_pickle_key();
        let now = self.now();
        let mut node =
            Node::create(identity.clone(), Box::new(store.clone()), pickle, now).unwrap();
        let endpoint = [self.phones.len() as u8 + 1; 32];
        node.set_endpoint(endpoint, Some("http://relay.test".into()), now)
            .unwrap();
        let words = recovery.then(|| node.set_up_recovery(now).unwrap().to_string());
        let driver = self.attach(node, endpoint);
        self.phones.push(Phone {
            driver,
            identity,
            store,
            pickle,
            endpoint,
        });
        (self.phones.len() - 1, words)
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

    /// Every phone looks in the directory, then settles.
    fn look(&self) {
        for p in &self.phones {
            block_on(p.driver.directory_round(false));
        }
        self.settle();
        for p in &self.phones {
            block_on(p.driver.directory_round(false));
        }
        self.settle();
    }

    fn knows(&self, i: usize, who: usize) -> bool {
        let id = self.id(who);
        self.d(i).contacts().iter().any(|c| c.id() == id)
    }
}

/// The lost phone K (0), its friends F1–F3 (1–3), a contact C (4) in a
/// group with K and F1. K chose its friends two days ago, then was lost.
/// Returns the world and the group.
fn before_the_loss() -> (Sim, GroupId) {
    let mut sim = Sim::new();
    for _ in 0..5 {
        sim.phone(false);
    }
    for i in 1..5 {
        sim.meet(0, i);
    }
    sim.meet(1, 4);
    let g = block_on(sim.d(0).create_group("us", &[sim.id(1), sim.id(4)])).unwrap();
    sim.settle();
    let friends = [sim.id(1), sim.id(2), sim.id(3)];
    block_on(sim.d(0).choose_recovery_friends(&friends, None)).unwrap();
    sim.settle();
    sim.later(2 * DAY);
    sim.settle();
    sim.lose(0);
    (sim, g)
}

/// A new phone (5) meets each friend; F1 says whose it is; all three vouch.
fn vouched(sim: &mut Sim) -> usize {
    let (n, _) = sim.phone(false);
    sim.meet(n, 1);
    block_on(sim.d(1).vouch_for(sim.id(n), sim.id(0))).unwrap();
    let lost = sim.d(n).node().lost_key().unwrap();
    assert_eq!(lost.key, sim.id(0));
    assert_eq!(lost.needed, 3);
    let vouchers = [sim.id(1), sim.id(2), sim.id(3)];
    block_on(sim.d(n).choose_vouchers(&vouchers)).unwrap();
    for f in [2, 3] {
        sim.meet(n, f);
        block_on(sim.d(f).vouch_for(sim.id(n), sim.id(0))).unwrap();
        block_on(sim.d(n).ask_vouches());
    }
    assert!(sim.d(n).node().lost_key().unwrap().done);
    n
}

#[test]
fn three_friends_vouch_and_contacts_follow_after_48_hours() {
    let (mut sim, g) = before_the_loss();
    let n = vouched(&mut sim);
    // Not yet: the move counts 48 hours after it was made.
    sim.later(3 * DAY - 2 * DAY);
    sim.look();
    assert!(sim.knows(4, 0) && !sim.knows(4, n), "too early");
    sim.later(2 * DAY);
    sim.look();
    assert!(sim.knows(4, n) && !sim.knows(4, 0), "C follows the move");
    assert!(sim.knows(n, 4), "and the new phone knows C");
    for f in 1..4 {
        assert!(
            sim.knows(f, n) && !sim.knows(f, 0),
            "friend {f} follows too"
        );
    }
    // In the group, the new phone takes the old key's place.
    let active = |i: usize, who: usize| sim.d(i).node().group(g).unwrap().is_active(sim.id(who));
    assert!(active(4, n) && !active(4, 0));
    assert!(
        sim.d(n).node().group(g).is_some(),
        "the new phone has the group"
    );
    assert!(active(n, n), "and is in it");
}

/// 🔒 Fewer friends than needed, or someone not chosen, can't vouch.
#[test]
fn too_few_or_wrong_vouchers_are_refused() {
    let (mut sim, _) = before_the_loss();
    let (n, _) = sim.phone(false);
    sim.meet(n, 1);
    block_on(sim.d(1).vouch_for(sim.id(n), sim.id(0))).unwrap();
    let two = [sim.id(1), sim.id(2)];
    assert!(block_on(sim.d(n).choose_vouchers(&two)).is_err());
    let with_c = [sim.id(1), sim.id(2), sim.id(4)];
    assert!(block_on(sim.d(n).choose_vouchers(&with_c)).is_err());
}

/// 🔒 A contact K didn't choose can't start a recovery of K.
#[test]
fn only_a_chosen_friend_can_vouch() {
    let (mut sim, _) = before_the_loss();
    let (n, _) = sim.phone(false);
    sim.meet(n, 4);
    assert!(block_on(sim.d(4).vouch_for(sim.id(n), sim.id(0))).is_err());
    assert!(sim.d(n).node().lost_key().is_none());
}

/// 🔒 A friend vouches for one new phone of a key per 30 days: a second
/// phone claiming to be K's is refused.
#[test]
fn a_friend_vouches_for_one_new_phone_a_month() {
    let (mut sim, _) = before_the_loss();
    vouched(&mut sim);
    let (m, _) = sim.phone(false);
    sim.meet(m, 1);
    assert!(block_on(sim.d(1).vouch_for(sim.id(m), sim.id(0))).is_err());
    sim.later(31 * DAY);
    block_on(sim.d(1).vouch_for(sim.id(m), sim.id(0))).unwrap();
}

/// 🔒 A phone that is in use (it has a group) won't take another's key.
#[test]
fn a_phone_in_use_wont_take_a_lost_key() {
    let (mut sim, _) = before_the_loss();
    let (n, _) = sim.phone(false);
    sim.meet(n, 1);
    sim.meet(n, 2);
    sim.meet(1, 2);
    block_on(sim.d(n).create_group("mine", &[sim.id(1), sim.id(2)])).unwrap();
    sim.settle();
    assert!(block_on(sim.d(1).vouch_for(sim.id(n), sim.id(0))).is_err());
    assert!(sim.d(n).node().lost_key().is_none());
}

/// 🔒 Whoever holds K's unlocked phone names new friends and gets them to
/// vouch at once: contacts still go by the friends who counted when the
/// move was made, so it's refused.
#[test]
fn friends_swapped_by_a_thief_dont_count() {
    let mut sim = Sim::new();
    for _ in 0..7 {
        sim.phone(false);
    }
    // K (0), true friends 1–3, the thief's accomplices 4–6 (also K's
    // contacts), and C is 1.
    for i in 1..7 {
        sim.meet(0, i);
    }
    block_on(
        sim.d(0)
            .choose_recovery_friends(&[sim.id(1), sim.id(2), sim.id(3)], None),
    )
    .unwrap();
    sim.settle();
    sim.later(3 * DAY);
    sim.settle();
    // The thief swaps the friends and the phone goes quiet.
    block_on(
        sim.d(0)
            .choose_recovery_friends(&[sim.id(4), sim.id(5), sim.id(6)], None),
    )
    .unwrap();
    sim.settle();
    sim.lose(0);
    let (n, _) = sim.phone(false);
    // The accomplices only count for vouching after 48 hours.
    sim.meet(n, 4);
    assert!(block_on(sim.d(4).vouch_for(sim.id(n), sim.id(0))).is_err());
    let _ = n;
}

/// The recovery under way survives the new phone restarting.
#[test]
fn a_recovery_under_way_survives_a_restart() {
    let (mut sim, _) = before_the_loss();
    let (n, _) = sim.phone(false);
    sim.meet(n, 1);
    block_on(sim.d(1).vouch_for(sim.id(n), sim.id(0))).unwrap();
    block_on(sim.d(n).choose_vouchers(&[sim.id(1), sim.id(2), sim.id(3)])).unwrap();
    sim.restart(n);
    let lost = sim.d(n).node().lost_key().unwrap();
    assert_eq!(lost.signed, vec![sim.id(1)]);
    assert_eq!(lost.vouchers.len(), 3);
}

/// 🔒 A rotation signed by people K didn't choose, left in K's vouched
/// slots, is ignored by contacts.
#[test]
fn a_forged_rotation_in_the_directory_is_ignored() {
    use firl_node::directory;
    use firl_ports::Directory;
    use firl_protocol::records::{Authority, KeyRotation, RotationBody};
    use firl_protocol::ProtocolVersion;
    let mut sim = Sim::new();
    for _ in 0..8 {
        sim.phone(false);
    }
    // K (0), friends 1–3, contact C (4), forgers 5–7 (K's contacts too).
    for i in 1..8 {
        sim.meet(0, i);
    }
    block_on(
        sim.d(0)
            .choose_recovery_friends(&[sim.id(1), sim.id(2), sim.id(3)], None),
    )
    .unwrap();
    sim.settle();
    sim.lose(0);
    let (n, _) = sim.phone(false);
    let mut forgers = vec![sim.id(5), sim.id(6), sim.id(7)];
    forgers.sort();
    let body = RotationBody {
        version: ProtocolVersion::CURRENT,
        old: sim.id(0),
        new: sim.id(n),
        created_at: sim.now(),
        authority: Authority::Friends(forgers),
    };
    let by: BTreeMap<PublicKey, Identity> = (5..8)
        .chain([n])
        .map(|i| (sim.id(i), sim.phones[i].identity.clone()))
        .collect();
    let rotation = KeyRotation::sign(body, |k, b| by[&k].sign(b)).unwrap();
    for f in 1..4 {
        let (slot, value) = directory::seal_vouched(&sim.id(f), &rotation).unwrap();
        block_on(sim.dir.publish(slot, value)).unwrap();
    }
    sim.later(4 * DAY);
    // What C finds in K's vouched slots: the forged rotation, and nothing
    // that counts.
    let k = sim.id(0);
    let found: Vec<_> = (1..4)
        .map(|f| {
            let slot = directory::vouched_slot(&k, &sim.id(f));
            (slot, block_on(sim.dir.lookup(slot)).unwrap())
        })
        .collect();
    assert_eq!(
        directory::open_vouched(&k, &found[0].0, &found[0].1).len(),
        1
    );
    let now = sim.now();
    assert_eq!(sim.d(4).node().on_vouched_lookup(k, &found, now), None);
    // The same rotation by the chosen friends would count (the control).
    let mut friends = vec![sim.id(1), sim.id(2), sim.id(3)];
    friends.sort();
    let mut body = rotation.body.clone();
    body.authority = Authority::Friends(friends);
    let by: BTreeMap<PublicKey, Identity> = (1..4)
        .chain([n])
        .map(|i| (sim.id(i), sim.phones[i].identity.clone()))
        .collect();
    let real = KeyRotation::sign(body, |k, b| by[&k].sign(b)).unwrap();
    let (slot, value) = directory::seal_vouched(&sim.id(1), &real).unwrap();
    let found = vec![(slot, vec![value])];
    assert_eq!(
        sim.d(4).node().on_vouched_lookup(k, &found, now),
        Some(sim.id(n))
    );
}

/// 🔒 In a group made before the friends were chosen, they count two days
/// later: a move vouched for at once is refused there.
#[test]
fn friends_chosen_just_now_dont_move_an_older_group() {
    let mut sim = Sim::new();
    for _ in 0..5 {
        sim.phone(false);
    }
    for i in 1..5 {
        sim.meet(0, i);
    }
    sim.meet(1, 4);
    let g = block_on(sim.d(0).create_group("us", &[sim.id(1), sim.id(4)])).unwrap();
    sim.settle();
    block_on(
        sim.d(0)
            .choose_recovery_friends(&[sim.id(1), sim.id(2), sim.id(3)], None),
    )
    .unwrap();
    sim.settle();
    sim.lose(0);
    let n = vouched(&mut sim);
    sim.later(4 * DAY);
    sim.look();
    let active = |i: usize, who: usize| sim.d(i).node().group(g).unwrap().is_active(sim.id(who));
    assert!(!active(4, n), "the group refuses the move");
    assert!(active(4, 0));
}
