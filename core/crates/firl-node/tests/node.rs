//! In-process tests: several nodes over an in-memory transport (fast track
//! A.2/A.3). Every future here completes at once (no real IO), so a tiny
//! `block_on` is enough.

use firl_node::driver::{Clock, Driver};
use firl_node::{Identity, Node};
use firl_ports::{
    Address, BoxFuture, Inbound, MemoryStore, SoftwareSigner, Store, Transport, TransportError,
};
use firl_protocol::records::GroupId;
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
    /// Requests that reached nobody.
    refused: usize,
}

/// An in-memory network shared by every phone.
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
            let mut w = self.world.lock().unwrap();
            if w.offline.contains(&to.endpoint) || w.offline.contains(&self.me) {
                w.refused += 1;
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
    clock: Arc<AtomicU64>,
    phones: Vec<Phone>,
}

impl Sim {
    fn new(n: usize) -> Sim {
        let net = Net::default();
        let clock = Arc::new(AtomicU64::new(1_800_000_000));
        let mut sim = Sim {
            net,
            clock,
            phones: Vec::new(),
        };
        for i in 0..n {
            let identity = Identity::new(Arc::new(SoftwareSigner::generate()));
            let store = MemoryStore::new();
            let pickle = Node::new_pickle_key();
            let mut node =
                Node::create(identity.clone(), Box::new(store.clone()), pickle, sim.now()).unwrap();
            let endpoint = [i as u8 + 1; 32];
            node.set_endpoint(endpoint, Some("http://relay.test".into()), sim.now())
                .unwrap();
            let driver = sim.attach(node, endpoint);
            sim.phones.push(Phone {
                driver,
                identity,
                store,
                pickle,
                endpoint,
            });
        }
        sim
    }

    fn clock_fn(&self) -> Clock {
        let c = self.clock.clone();
        Arc::new(move || c.load(Ordering::SeqCst))
    }

    fn now(&self) -> u64 {
        self.clock.load(Ordering::SeqCst)
    }

    fn later(&self, secs: u64) {
        self.clock.fetch_add(secs, Ordering::SeqCst);
    }

    fn attach(&self, node: Node, endpoint: [u8; 32]) -> Arc<Driver<Net>> {
        let net = Net {
            world: self.net.world.clone(),
            me: endpoint,
        };
        let driver = Arc::new(Driver::new(node, net, self.clock_fn()));
        self.net
            .world
            .lock()
            .unwrap()
            .phones
            .insert(endpoint, driver.clone() as Arc<dyn Inbound>);
        driver
    }

    fn d(&self, i: usize) -> &Driver<Net> {
        &self.phones[i].driver
    }

    fn id(&self, i: usize) -> PublicKey {
        self.phones[i].identity.id()
    }

    fn set_online(&self, i: usize, on: bool) {
        let mut w = self.net.world.lock().unwrap();
        if on {
            w.offline.remove(&self.phones[i].endpoint);
        } else {
            w.offline.insert(self.phones[i].endpoint);
        }
    }

    /// `i` and `j` meet with pasted codes (j pastes first).
    fn meet(&self, i: usize, j: usize) {
        let now = self.now();
        let ci = self.d(i).node().meet_code(now).unwrap();
        let cj = self.d(j).node().meet_code(now).unwrap();
        // j pastes i's code first: i hasn't pasted j's, so it refuses.
        assert!(block_on(self.d(j).meet(&ci)).unwrap().is_none());
        // i pastes j's code: j has i's, answers, both complete.
        let c = block_on(self.d(i).meet(&cj)).unwrap().expect("met");
        assert_eq!(c.id(), self.id(j));
        assert!(self.d(j).node().contact(self.id(i)).is_some());
        self.settle();
    }

    /// Everyone does their background work until nothing changes.
    fn settle(&self) {
        for _ in 0..6 {
            for p in &self.phones {
                block_on(p.driver.step());
                block_on(p.driver.retry_pokes());
            }
        }
    }

    /// The app is killed and restarted: the node reloads from its store.
    fn restart(&mut self, i: usize) {
        let p = &self.phones[i];
        let node = Node::open(p.identity.clone(), Box::new(p.store.clone()), p.pickle).unwrap();
        let driver = self.attach(node, p.endpoint);
        self.phones[i].driver = driver;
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
}

fn group_of_three() -> (Sim, GroupId) {
    let sim = Sim::new(3);
    sim.meet(0, 1);
    sim.meet(0, 2);
    sim.meet(1, 2);
    let g = block_on(sim.d(0).create_group("friends", &[sim.id(1), sim.id(2)])).unwrap();
    sim.settle();
    (sim, g)
}

#[test]
fn two_phones_meet_and_set_up_a_pairwise_session() {
    let sim = Sim::new(2);
    sim.meet(0, 1);
    assert_eq!(sim.d(0).contacts().len(), 1);
    assert_eq!(sim.d(1).contacts().len(), 1);
    assert!(sim.d(0).node().outbox_peers().is_empty(), "Hello delivered");
    assert!(sim.d(1).node().outbox_peers().is_empty(), "reply delivered");
}

#[test]
fn a_stale_meeting_code_is_refused() {
    let sim = Sim::new(2);
    let now = sim.now();
    let c1 = sim.d(1).node().meet_code(now).unwrap();
    sim.d(0).node().meet_code(now).unwrap();
    sim.later(firl_node::meet::QR_LIFETIME_SECS + 1);
    assert!(block_on(sim.d(0).meet(&c1)).is_err());
}

#[test]
fn three_friends_chat_in_a_group() {
    let (sim, g) = group_of_three();
    for i in 0..3 {
        assert!(
            sim.d(i).node().group(g).is_some(),
            "phone {i} has the group"
        );
    }
    block_on(sim.d(0).send(g, "hello both")).unwrap();
    sim.settle();
    block_on(sim.d(1).send(g, "hi from 1")).unwrap();
    sim.settle();
    for i in 0..3 {
        assert_eq!(
            sim.texts(i, g),
            vec!["hello both", "hi from 1"],
            "phone {i}"
        );
    }
}

#[test]
fn a_phone_that_was_offline_catches_up() {
    let (sim, g) = group_of_three();
    sim.set_online(2, false);
    block_on(sim.d(0).send(g, "while you were out")).unwrap();
    sim.settle();
    assert!(sim.texts(2, g).is_empty());
    sim.set_online(2, true);
    sim.settle();
    block_on(sim.d(2).sync_all());
    assert_eq!(sim.texts(2, g), vec!["while you were out"]);
}

#[test]
fn a_restarted_phone_keeps_contacts_groups_and_sessions() {
    let (mut sim, g) = group_of_three();
    block_on(sim.d(0).send(g, "one")).unwrap();
    sim.settle();
    sim.restart(1);
    assert_eq!(sim.d(1).contacts().len(), 2);
    assert_eq!(sim.texts(1, g), vec!["one"]);
    block_on(sim.d(1).send(g, "two")).unwrap();
    sim.settle();
    assert_eq!(sim.texts(0, g), vec!["one", "two"]);
}

#[test]
fn a_responder_restarted_after_answering_can_still_answer_k32() {
    let (mut sim, g) = group_of_three();
    block_on(sim.d(1).send(g, "from 1")).unwrap();
    sim.settle();
    // 1 answers 0's sync (its Olm ratchet moves), then its app is killed.
    block_on(sim.d(0).sync(g, None));
    sim.restart(1);
    block_on(sim.d(1).send(g, "after crash")).unwrap();
    sim.set_online(2, false);
    let report = block_on(sim.d(0).sync(g, None));
    assert!(report.responders.contains(&sim.id(1)), "{report:?}");
    assert_eq!(sim.texts(0, g), vec!["from 1", "after crash"]);
}

#[test]
fn own_numbers_never_go_back_k33() {
    let (mut sim, g) = group_of_three();
    block_on(sim.d(0).send(g, "a")).unwrap();
    sim.settle();
    // Phone 0 loses its copy of its own latest message ("a", number 2),
    // but not its table of own numbers.
    let me = sim.id(0);
    let lost: Vec<Vec<u8>> = sim.phones[0]
        .store
        .scan("messages", &g.0)
        .unwrap()
        .into_iter()
        .map(|(k, _)| k)
        .filter(|k| k[32..65] == me.as_bytes()[..] && k[65..] == 2u64.to_be_bytes())
        .collect();
    assert_eq!(lost.len(), 1);
    let mut b = firl_ports::Batch::new();
    for k in lost {
        b = b.delete("messages", k);
    }
    sim.phones[0].store.write(b).unwrap();
    sim.restart(0);
    assert_eq!(sim.d(0).node().group(g).unwrap().last_seq(me), 1);
    // Nobody reachable to fetch it back from: it refuses to post, since
    // its next number would reuse 2.
    sim.set_online(1, false);
    sim.set_online(2, false);
    assert_eq!(
        block_on(sim.d(0).send(g, "b")),
        Err(firl_node::NodeError::Behind)
    );
    // Back online: sending syncs first, fetches "a", then posts number 3.
    sim.set_online(1, true);
    sim.set_online(2, true);
    block_on(sim.d(0).send(g, "b")).unwrap();
    sim.settle();
    block_on(sim.d(1).sync(g, None));
    let mine: Vec<u64> = sim
        .d(1)
        .node()
        .messages(g)
        .unwrap()
        .iter()
        .filter(|l| l.author == me)
        .map(|l| l.seq)
        .collect();
    assert_eq!(mine, vec![2, 3], "number 2 not reused");
    assert_eq!(sim.texts(1, g), vec!["a", "b"]);
}

#[test]
fn undelivered_keys_survive_a_restart_k28() {
    let (mut sim, g) = group_of_three();
    sim.set_online(1, false);
    block_on(sim.d(0).send(g, "key waits")).unwrap();
    assert!(sim.d(0).node().outbox_peers().contains(&sim.id(1)));
    sim.restart(0);
    assert!(sim.d(0).node().outbox_peers().contains(&sim.id(1)));
    sim.set_online(1, true);
    sim.settle();
    block_on(sim.d(1).sync(g, None));
    assert_eq!(sim.texts(1, g), vec!["key waits"]);
}

#[test]
fn a_stranger_gets_no_answer() {
    let (sim, g) = group_of_three();
    let mut stranger_sim = Sim::new(1);
    // The stranger joins the same network.
    stranger_sim.net = sim.net.clone();
    let p = &stranger_sim.phones[0];
    let s = sim.attach(
        Node::open(p.identity.clone(), Box::new(p.store.clone()), p.pickle).unwrap(),
        [99; 32],
    );
    s.node().set_endpoint([99; 32], None, sim.now()).unwrap();
    let cert = s.node().endpoint().cloned().unwrap();
    let ask = firl_protocol::to_frame(&firl_protocol::records::PacketFrame::new(
        firl_protocol::records::Packet::Ask {
            group: g,
            request: firl_protocol::encode(&firl_engine::sync::Request::Summary),
        },
    ));
    let cert_frame = firl_protocol::to_frame(&firl_protocol::records::PacketFrame::new(
        firl_protocol::records::Packet::Cert(cert),
    ));
    assert_eq!(
        sim.phones[0].driver.answer([99; 32], &cert_frame, &ask),
        None
    );
}

#[test]
fn a_contacts_cert_from_another_endpoint_gets_no_answer() {
    let sim = Sim::new(2);
    sim.meet(0, 1);
    let cert = sim.d(1).node().endpoint().cloned().unwrap();
    let cert_frame = firl_protocol::to_frame(&firl_protocol::records::PacketFrame::new(
        firl_protocol::records::Packet::Cert(cert),
    ));
    let poke = firl_protocol::to_frame(&firl_protocol::records::PacketFrame::new(
        firl_protocol::records::Packet::Poke {
            group: GroupId([0; 32]),
        },
    ));
    // Someone replays phone 1's cert from their own endpoint.
    assert_eq!(
        sim.phones[0].driver.answer([77; 32], &cert_frame, &poke),
        None
    );
    // From phone 1's real endpoint it is answered.
    assert!(sim.phones[0]
        .driver
        .answer(sim.phones[1].endpoint, &cert_frame, &poke)
        .is_some());
}

#[test]
fn a_member_added_later_reads_new_messages() {
    let sim = Sim::new(3);
    sim.meet(0, 1);
    sim.meet(0, 2);
    sim.meet(1, 2);
    let g = block_on(sim.d(0).create_group("pair", &[sim.id(1)])).unwrap();
    sim.settle();
    block_on(sim.d(0).add_member(g, sim.id(2))).unwrap();
    sim.settle();
    assert!(sim.d(2).node().group(g).unwrap().is_active(sim.id(2)));
    block_on(sim.d(1).send(g, "welcome")).unwrap();
    sim.settle();
    assert_eq!(sim.texts(2, g), vec!["welcome"]);
}

#[test]
fn a_group_needs_everyone_to_have_met() {
    let sim = Sim::new(3);
    sim.meet(0, 1);
    sim.meet(0, 2);
    // 1 and 2 never met.
    let r = block_on(sim.d(0).create_group("no", &[sim.id(1), sim.id(2)]));
    assert!(r.is_err(), "{r:?}");
}

/// Two phones in a group with nothing left to acknowledge, so no later
/// `Seen` can wake the other phone by accident (which hides K36).
fn quiet_pair() -> (Sim, GroupId) {
    let sim = Sim::new(2);
    sim.meet(0, 1);
    let g = block_on(sim.d(0).create_group("pals", &[sim.id(1)])).unwrap();
    for _ in 0..3 {
        sim.settle();
        sim.later(60);
    }
    sim.settle();
    (sim, g)
}

/// K36: the poke failed because the other phone was out of reach. It must
/// get the message once it's back, without anyone doing anything.
#[test]
fn a_missed_poke_is_retried_k36() {
    let (sim, g) = quiet_pair();
    sim.set_online(1, false);
    block_on(sim.d(0).send(g, "are you there?")).unwrap();
    sim.settle();
    assert!(sim.texts(1, g).is_empty());

    sim.set_online(1, true);
    sim.later(60);
    sim.settle();
    assert_eq!(sim.texts(1, g), vec!["are you there?"]);
}

/// K36: the sender is killed while the poke still waits.
#[test]
fn a_missed_poke_survives_a_restart_k36() {
    let (mut sim, g) = quiet_pair();
    sim.set_online(0, false);
    block_on(sim.d(0).send(g, "sent in a tunnel")).unwrap();
    sim.restart(0);
    sim.set_online(0, true);
    sim.settle();
    assert_eq!(sim.texts(1, g), vec!["sent in a tunnel"]);
}

/// K36: the poke arrived, but the connection broke before the receiver
/// could fetch what it was about.
#[test]
fn a_sync_that_fails_after_a_poke_is_retried_k36() {
    let (sim, g) = quiet_pair();
    block_on(sim.d(0).send(g, "look at this")).unwrap();
    sim.set_online(0, false);
    sim.settle();
    assert!(sim.texts(1, g).is_empty());

    sim.set_online(0, true);
    sim.later(60);
    sim.settle();
    assert_eq!(sim.texts(1, g), vec!["look at this"]);
}

/// K36: a phone that stays away is tried less and less often, not on every
/// round, and someone else's messages still get through meanwhile.
#[test]
fn a_phone_that_stays_away_is_not_hammered() {
    let (sim, g) = group_of_three();
    sim.set_online(2, false);
    block_on(sim.d(0).send(g, "one")).unwrap();
    let before = sim.net.world.lock().unwrap().refused;
    for _ in 0..50 {
        block_on(sim.d(0).retry_pokes()); // the clock stands still
    }
    let tries = sim.net.world.lock().unwrap().refused - before;
    assert_eq!(tries, 0, "no try before its wait is over");
    sim.settle();
    assert_eq!(sim.texts(1, g), vec!["one"]);
}
