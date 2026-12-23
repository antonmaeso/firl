//! In-process tests: several nodes over an in-memory transport (fast track
//! A.2/A.3). Every future here completes at once (no real IO), so a tiny
//! `block_on` is enough.

use firl_mailbox::{seal_deposit, MailboxPublicKey};
use firl_node::driver::{Clock, Driver};
use firl_node::meeting::{MeetingState, MeetingView};
use firl_node::waiting_chat::WaitProblem;
use firl_node::{Helper, Identity, Node, NodeError};
use firl_ports::{
    Address, Batch, BoxFuture, Inbound, MemoryStore, SoftwareSigner, Store, Transport,
    TransportError,
};
use firl_protocol::records::{
    Body, ContactRevocation, GroupId, GroupRevocation, Packet, PacketFrame,
};
use firl_protocol::{from_frame, to_frame};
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
    /// Who answered, in order.
    reached: Vec<[u8; 32]>,
    /// The same, with who asked.
    calls: Vec<([u8; 32], [u8; 32])>,
    /// Phones that never answer and never fail: the caller waits.
    stuck: BTreeSet<[u8; 32]>,
    /// How long every request takes, on this clock.
    slow: Option<(Arc<AtomicU64>, u64)>,
    /// The next requests that time out: a connection kept to an app that
    /// was killed since.
    stale: usize,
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
        if self.world.lock().unwrap().stuck.contains(&to.endpoint) {
            return Box::pin(std::future::pending());
        }
        let target = {
            let mut w = self.world.lock().unwrap();
            if w.offline.contains(&to.endpoint) || w.offline.contains(&self.me) {
                w.refused += 1;
                None
            } else if w.stale > 0 {
                w.stale -= 1;
                None
            } else {
                w.reached.push(to.endpoint);
                w.calls.push((self.me, to.endpoint));
                if let Some((clock, secs)) = &w.slow {
                    clock.fetch_add(*secs, Ordering::SeqCst);
                }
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
        let ids = (0..n)
            .map(|_| Identity::new(Arc::new(SoftwareSigner::generate())))
            .collect();
        Sim::with(ids)
    }

    /// Phones with these identities.
    fn with(identities: Vec<Identity>) -> Sim {
        let net = Net::default();
        let clock = Arc::new(AtomicU64::new(1_800_000_000));
        let mut sim = Sim {
            net,
            clock,
            phones: Vec::new(),
        };
        for (i, identity) in identities.into_iter().enumerate() {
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
        self.just_meet(i, j);
        self.settle();
    }

    /// The same, without giving anyone time for background work.
    fn just_meet(&self, i: usize, j: usize) {
        let now = self.now();
        let ci = self.d(i).node().meet_code(now).unwrap();
        let cj = self.d(j).node().meet_code(now).unwrap();
        // j pastes i's code first: i hasn't pasted j's, so it refuses.
        assert!(block_on(self.d(j).meet(&ci)).unwrap().is_none());
        // i pastes j's code: j has i's, answers, both complete.
        let c = block_on(self.d(i).meet(&cj)).unwrap().expect("met");
        assert_eq!(c.id(), self.id(j));
        assert!(self.d(j).node().contact(self.id(i)).is_some());
    }

    /// `i` and `j` touch phones (ADR 0045): both get the other's touch and
    /// whoever dials runs the handshake. Returns what each screen shows.
    fn touch(&self, i: usize, j: usize) -> (MeetingView, MeetingView) {
        let now = self.now();
        let ti = self.d(i).node().touch_offer(now).unwrap();
        let tj = self.d(j).node().touch_offer(now).unwrap();
        let vi = block_on(self.d(i).touched(&tj)).unwrap();
        let vj = block_on(self.d(j).touched(&ti)).unwrap();
        assert!(vi.is_some() != vj.is_some(), "exactly one dials");
        let now = self.now();
        (
            self.d(i).node().meeting(now).expect("shown on i"),
            self.d(j).node().meeting(now).expect("shown on j"),
        )
    }

    /// `i` and `j` meet by touch; `i` confirms first.
    fn touch_and_confirm(&self, i: usize, j: usize) {
        let (vi, vj) = self.touch(i, j);
        assert_eq!(vi.emoji, vj.emoji);
        assert!(block_on(self.d(i).confirm_meeting()).unwrap().is_none());
        let c = block_on(self.d(j).confirm_meeting()).unwrap().expect("met");
        assert_eq!(c.id(), self.id(i));
    }

    /// Everyone does their background work until nothing changes.
    fn settle(&self) {
        for _ in 0..6 {
            for p in &self.phones {
                block_on(p.driver.step());
                block_on(p.driver.retry());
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

    /// Requests that reached nobody so far.
    fn refused(&self) -> usize {
        self.net.world.lock().unwrap().refused
    }

    /// What `to` answers when `from` sends it `packet` by hand.
    fn hand_over(&self, from: usize, to: usize, packet: Packet) -> Option<Packet> {
        let cert = self.d(from).node().endpoint().cloned().unwrap();
        let answer = self.d(to).answer(
            self.phones[from].endpoint,
            &to_frame(&PacketFrame::new(Packet::Cert(cert))),
            &to_frame(&PacketFrame::new(packet)),
        )?;
        Some(from_frame::<PacketFrame>(&answer).unwrap().packet)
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

/// A group made right after meeting, before the other phone's background
/// work delivered its Hello: without a session the maker refuses the sync,
/// and nothing tried it again. Whose key is smaller decides who says Hello.
#[test]
fn a_group_made_right_after_meeting_arrives() {
    let mut orders = BTreeSet::new();
    while orders.len() < 2 {
        let sim = Sim::new(2);
        let maker_says_hello = sim.id(0) < sim.id(1);
        if !orders.insert(maker_says_hello) {
            continue;
        }
        sim.just_meet(0, 1);
        let g = block_on(sim.d(0).create_group("pals", &[sim.id(1)])).unwrap();
        block_on(sim.d(0).send(g, "hi")).unwrap();
        sim.settle();
        assert!(
            sim.d(1).node().group(g).is_some(),
            "no group (maker says Hello: {maker_says_hello})"
        );
        // Written before there was a session: locked for good (K40).
        let first = if maker_says_hello { "hi" } else { "<locked>" };
        block_on(sim.d(0).send(g, "hi again")).unwrap();
        sim.settle();
        assert_eq!(sim.texts(1, g), vec![first, "hi again"]);
    }
}

/// The same when the Hello has to wait because the maker was out of reach.
#[test]
fn a_group_made_right_after_meeting_survives_a_bad_connection() {
    let sim = loop {
        let sim = Sim::new(2);
        if sim.id(1) < sim.id(0) {
            break sim;
        }
    };
    sim.just_meet(0, 1);
    let g = block_on(sim.d(0).create_group("pals", &[sim.id(1)])).unwrap();
    sim.set_online(0, false);
    sim.settle();
    sim.set_online(0, true);
    sim.later(60);
    // `retry` comes first here: it runs apart from `step`.
    block_on(sim.d(1).retry());
    sim.settle();
    assert!(sim.d(1).node().group(g).is_some(), "no group");
}

/// The app relies on this: phone 1's code was replaced after phone 0 took
/// it. Neither code fits any more, until phone 0 takes the new one.
#[test]
fn a_code_replaced_between_the_scans_only_needs_another_scan() {
    let sim = Sim::new(2);
    let c0 = sim.d(0).node().meet_code(sim.now()).unwrap();
    let old = sim.d(1).node().meet_code(sim.now()).unwrap();
    assert!(block_on(sim.d(0).meet(&old)).unwrap().is_none());
    let new = sim.d(1).node().meet_code(sim.now()).unwrap();
    assert!(block_on(sim.d(1).meet(&c0)).unwrap().is_none());
    assert_eq!(sim.d(0).node().contacts().count(), 0);
    assert_eq!(sim.d(1).node().contacts().count(), 0);
    assert!(block_on(sim.d(0).meet(&new)).unwrap().is_some());
    assert_eq!(sim.d(1).node().contacts().count(), 1);
}

/// ADR 0037: after a touch the app shows who it was, and only a tap on
/// Confirm takes the code.
#[test]
fn asking_whose_code_it_is_signs_and_starts_nothing() {
    let sim = Sim::new(2);
    let c0 = sim.d(0).node().meet_code(sim.now()).unwrap();
    let c1 = sim.d(1).node().meet_code(sim.now()).unwrap();
    let (key, name) = sim.d(0).node().whose_code(&c1, sim.now()).unwrap();
    assert_eq!(key, sim.d(1).node().id());
    // Phone 1 takes phone 0's code: refused, phone 0 hasn't taken phone 1's.
    assert!(block_on(sim.d(1).meet(&c0)).unwrap().is_none());
    assert_eq!(sim.d(0).node().contacts().count(), 0);
    assert_eq!(sim.d(1).node().contacts().count(), 0);
    let met = block_on(sim.d(0).meet(&c1)).unwrap().unwrap();
    assert_eq!((met.id(), met.name), (key, name));
}

/// 🔒 Nobody is shown for a code that couldn't be taken anyway.
#[test]
fn a_bad_code_is_nobodys() {
    let sim = Sim::new(2);
    let mine = sim.d(0).node().meet_code(sim.now()).unwrap();
    let theirs = sim.d(1).node().meet_code(sim.now()).unwrap();
    let why = |code: &str| {
        let r = sim.d(0).node().whose_code(code, sim.now());
        r.unwrap_err().to_string()
    };
    assert_eq!(why("nonsense"), "meeting failed: not a meeting code");
    assert_eq!(why(&mine), "meeting failed: that's your own code");
    // Someone else's key put into a real code: the parts no longer match.
    let key = |code: &str| code[2..68].to_string();
    let forged = theirs.replacen(&key(&theirs), &key(&mine), 1);
    assert_ne!(forged, theirs);
    assert_eq!(why(&forged), "meeting failed: code doesn't check out");
    sim.clock.fetch_add(121, Ordering::SeqCst);
    assert_eq!(why(&theirs), "meeting failed: code expired");
}

/// The app's QR codes are in capitals, which QR packs tighter.
#[test]
fn a_code_in_capitals_is_the_same_code() {
    let sim = Sim::new(2);
    let c0 = sim.d(0).node().meet_code(sim.now()).unwrap();
    let c1 = sim.d(1).node().meet_code(sim.now()).unwrap();
    block_on(sim.d(0).meet(&c1.to_uppercase())).unwrap();
    assert!(block_on(sim.d(1).meet(&c0.to_uppercase()))
        .unwrap()
        .is_some());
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

/// ADR 0034: a build without `test-codes` can't even read a test code.
#[cfg(not(feature = "test-codes"))]
#[test]
fn a_normal_build_refuses_a_test_code() {
    let sim = Sim::new(2);
    let c1 = sim.d(1).node().meet_code(sim.now()).unwrap();
    sim.d(0).node().meet_code(sim.now()).unwrap();
    let e = block_on(sim.d(0).meet(&format!("test-{c1}"))).unwrap_err();
    assert_eq!(e.to_string(), "meeting failed: not a meeting code");
}

/// ADR 0034: hour-long codes, in builds made for testing only.
#[cfg(feature = "test-codes")]
mod test_codes {
    use super::*;
    use firl_node::meet::{QR_LIFETIME_SECS, TEST_CODE_LIFETIME_SECS};

    #[test]
    fn a_test_code_lasts_an_hour_and_no_longer() {
        assert_eq!(TEST_CODE_LIFETIME_SECS, 3600);
        for (wait, ok) in [
            (TEST_CODE_LIFETIME_SECS, true),
            (TEST_CODE_LIFETIME_SECS + 1, false),
        ] {
            let sim = Sim::new(2);
            let c0 = sim.d(0).node().test_meet_code(sim.now()).unwrap();
            let c1 = sim.d(1).node().test_meet_code(sim.now()).unwrap();
            assert!(c0.starts_with("test-"));
            sim.later(wait);
            let first = block_on(sim.d(1).meet(&c0));
            let second = block_on(sim.d(0).meet(&c1));
            assert_eq!(first.is_ok(), ok);
            assert_eq!(second.is_ok_and(|c| c.is_some()), ok);
            assert_eq!(sim.d(1).node().contact(sim.id(0)).is_some(), ok);
        }
    }

    #[test]
    fn a_normal_code_still_expires_after_two_minutes() {
        let sim = Sim::new(2);
        let c1 = sim.d(1).node().meet_code(sim.now()).unwrap();
        sim.d(0).node().test_meet_code(sim.now()).unwrap();
        sim.later(QR_LIFETIME_SECS + 1);
        let e = block_on(sim.d(0).meet(&c1)).unwrap_err();
        assert_eq!(e.to_string(), "meeting failed: code expired");
    }

    /// Someone puts the test label on a normal code to use it later. The
    /// phone that showed it knows better.
    #[test]
    fn a_relabelled_code_is_refused_by_its_owner() {
        let sim = Sim::new(2);
        let c0 = sim.d(0).node().test_meet_code(sim.now()).unwrap();
        let c1 = sim.d(1).node().meet_code(sim.now()).unwrap();
        assert!(block_on(sim.d(1).meet(&c0)).unwrap().is_none());
        sim.later(10 * 60);
        assert!(block_on(sim.d(0).meet(&format!("test-{c1}")))
            .unwrap()
            .is_none());
        for (i, j) in [(0, 1), (1, 0)] {
            assert!(sim.d(i).node().contact(sim.id(j)).is_none());
        }
    }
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

/// K39: a phone with nothing to do has nothing due, so the app's background
/// work sleeps; reading changes nothing and wakes nobody.
#[test]
fn a_quiet_phone_has_nothing_due_k39() {
    let (sim, g) = quiet_pair();
    for i in 0..2 {
        assert_eq!(sim.d(i).step_due(), None, "phone {i}");
        assert_eq!(sim.d(i).retry_due(), None, "phone {i}");
        let seen = sim.d(i).changes().seen();
        sim.texts(i, g);
        sim.d(i).node().summary(g).unwrap();
        sim.d(i).contacts();
        assert_eq!(sim.d(i).changes().seen(), seen, "phone {i}");
    }
}

/// K39: news wakes the phone it is for. A poke makes its `step` due at
/// once and wakes whoever waits; after the step the message is there.
#[test]
fn news_wakes_the_phone_it_is_for_k39() {
    let (sim, g) = quiet_pair();
    let seen = sim.d(1).changes().seen();
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    let mut woken = std::pin::pin!(sim.d(1).changes().after(seen));
    assert!(woken.as_mut().poll(&mut cx).is_pending());
    block_on(sim.d(0).send(g, "wake up")).unwrap();
    assert!(woken.as_mut().poll(&mut cx).is_ready());
    assert_eq!(sim.d(1).step_due(), Some(sim.now()));
    block_on(sim.d(1).step());
    assert_eq!(sim.texts(1, g), vec!["wake up"]);
}

/// What the app's background work does without a timer (K39): each phone
/// runs `step` and `retry` only when they're due, and the clock jumps to
/// the next time anything is due. False once nothing is due anywhere.
fn run_when_due(sim: &Sim) -> bool {
    let mut next: Option<u64> = None;
    for p in &sim.phones {
        if p.driver.step_due().is_some_and(|t| t <= sim.now()) {
            block_on(p.driver.step());
        }
        if p.driver.retry_due().is_some_and(|t| t <= sim.now()) {
            block_on(p.driver.retry());
        }
        for t in [p.driver.step_due(), p.driver.retry_due()]
            .into_iter()
            .flatten()
        {
            next = Some(next.map_or(t, |n| n.min(t)));
        }
    }
    match next {
        Some(t) => {
            sim.later(t.saturating_sub(sim.now()).max(2));
            true
        }
        None => false,
    }
}

/// K39: a poke that didn't get through makes `retry` due later, not now;
/// run only when due, the message arrives once the phone is back, and
/// then nothing is due anymore.
#[test]
fn a_missed_poke_comes_due_later_k39() {
    let (sim, g) = quiet_pair();
    sim.set_online(1, false);
    block_on(sim.d(0).send(g, "later")).unwrap();
    let due = sim.d(0).retry_due().expect("a retry is due");
    assert!(due > sim.now());
    sim.set_online(1, true);
    let mut rounds = 0;
    while run_when_due(&sim) {
        rounds += 1;
        assert!(rounds < 50, "never quiet");
    }
    assert_eq!(sim.texts(1, g), vec!["later"]);
}

/// The owner's chip HMAC, a stand-in for the Keystore key in tests.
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

/// Phone `owner` sets up words for `friends` (one or two in dev builds, K =
/// the same number) and enrols each of them, met by code first. The words
/// cert is published once they are enrolled (ADR 0069). Returns the words.
fn words_cert_with(sim: &Sim, owner: usize, friends: &[usize]) -> Vec<String> {
    for &f in friends {
        sim.meet(owner, f);
    }
    let now = sim.now();
    let words = sim
        .d(owner)
        .words_setup(friends.len() as u8, 6, now, &owner_chip)
        .unwrap();
    for &f in friends {
        sim.d(owner)
            .words_enrol_start(
                sim.id(f),
                &words,
                firl_protocol::records::ExchangeKind::Ecdh,
                &owner_chip,
            )
            .unwrap();
        let mut tries = 0;
        loop {
            tries += 1;
            assert!(tries < 10, "enrolment of friend {f} stalls");
            sim.d(f).words_serve(&friend_chip(f)).unwrap();
            if block_on(sim.d(owner).words_enrol_step()).unwrap()
                == firl_node::words::EnrolStep::Stored
            {
                break;
            }
        }
    }
    words
}

/// 🔒 K39 with ADR 0047: a recovery cert that didn't reach someone met by
/// touch comes due again by itself, or they could never find the phone
/// recovered with the words; once it arrived nothing is due.
#[test]
fn a_recovery_cert_that_did_not_arrive_comes_due_k39() {
    // Phones 2 and 3 are the two enrolled friends, so the cert exists before
    // phone 1 is met by touch.
    let sim = Sim::new(4);
    let _ = words_cert_with(&sim, 0, &[2, 3]);
    sim.touch_and_confirm(0, 1);
    for i in 0..2 {
        block_on(sim.d(i).step()); // the meeting's own pairwise messages
    }
    sim.set_online(1, false);
    block_on(sim.d(0).retry());
    assert!(sim.d(0).retry_due().expect("a retry is due") > sim.now());
    sim.set_online(1, true);
    let mut rounds = 0;
    while run_when_due(&sim) {
        rounds += 1;
        assert!(rounds < 50, "never quiet");
    }
    assert!(sim.d(1).node().contact_recovery(sim.id(0)).is_some());
}

/// K39: whatever makes `retry` due while its loop sleeps must wake it. A
/// poker who is gone again when `step` syncs is left to `retry` (K36), and
/// nothing is saved then, so the signal has to say so itself.
#[test]
fn a_sync_left_to_retry_wakes_it_k39() {
    let (sim, g) = quiet_pair();
    sim.hand_over(0, 1, Packet::Poke { group: g });
    sim.set_online(0, false);
    assert_eq!(sim.d(1).retry_due(), None, "its loop sleeps");
    let seen = sim.d(1).changes().seen();
    block_on(sim.d(1).step());
    assert!(sim.d(1).retry_due().is_some());
    assert_ne!(sim.d(1).changes().seen(), seen, "woken");

    // They poke again: `retry` is due now, not when its wait is over.
    assert!(sim.d(1).retry_due().unwrap() > sim.now());
    sim.hand_over(0, 1, Packet::Poke { group: g });
    let seen = sim.d(1).changes().seen();
    block_on(sim.d(1).step());
    assert_eq!(sim.d(1).retry_due(), Some(sim.now()));
    assert_ne!(sim.d(1).changes().seen(), seen, "woken again");
}

/// K39: the same for a poke that fails after its news was saved (a command
/// running apart from the retry loop, which may be asleep again by then).
#[test]
fn a_failed_poke_wakes_retry_k39() {
    let (sim, g) = quiet_pair();
    sim.set_online(1, false);
    let now = sim.now();
    let out = sim.d(0).node().send(g, "later", now).unwrap();
    let seen = sim.d(0).changes().seen();
    block_on(sim.d(0).flush(out));
    assert!(sim.d(0).retry_due().is_some());
    assert_ne!(sim.d(0).changes().seen(), seen, "woken");
}

/// K39: the app's loops wait for a change since *before* their last round,
/// so a round with nothing new to do must not count as a change, also
/// while someone is away: otherwise they'd wake themselves forever.
#[test]
fn idle_rounds_wake_nobody_k39() {
    let (sim, g) = quiet_pair();
    let idle = |i: usize| {
        let seen = sim.d(i).changes().seen();
        block_on(sim.d(i).step());
        block_on(sim.d(i).retry());
        assert_eq!(sim.d(i).changes().seen(), seen, "phone {i}");
    };
    idle(0);
    idle(1);
    sim.set_online(1, false);
    block_on(sim.d(0).send(g, "later")).unwrap();
    block_on(sim.d(0).step());
    for _ in 0..3 {
        sim.later(40);
        idle(0);
    }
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
        block_on(sim.d(0).retry()); // the clock stands still
    }
    let tries = sim.net.world.lock().unwrap().refused - before;
    assert_eq!(tries, 0, "no try before its wait is over");
    sim.settle();
    assert_eq!(sim.texts(1, g), vec!["one"]);
}

/// Review of K36, 1: retrying a phone that's away is slow (a whole timeout
/// each time), so it mustn't happen in `step`, which serves everyone.
#[test]
fn step_never_waits_for_a_phone_being_retried() {
    let (sim, g) = quiet_pair();
    block_on(sim.d(0).send(g, "look at this")).unwrap();
    sim.set_online(0, false);
    block_on(sim.d(1).step());
    let before = sim.refused();
    assert!(before > 0, "the first try is made, and fails");
    for _ in 0..5 {
        sim.later(60);
        block_on(sim.d(1).step());
    }
    assert_eq!(sim.refused(), before);
}

/// Review of K36, 2 (attack): a contact pokes about many made-up groups and
/// then never answers. It may cost this phone one try in `step`, then one
/// per retry round, for a limited number of groups and a limited time.
#[test]
fn made_up_groups_cant_keep_a_phone_busy() {
    let (sim, g) = quiet_pair();
    for i in 0..50 {
        let made_up = Packet::Poke {
            group: GroupId([i; 32]),
        };
        assert!(sim.hand_over(0, 1, made_up).is_some());
    }
    sim.set_online(0, false);
    let before = sim.refused();
    block_on(sim.d(1).step());
    assert_eq!(sim.refused() - before, 1, "one try, not fifty");

    sim.later(60);
    let before = sim.refused();
    block_on(sim.d(1).retry());
    assert_eq!(sim.refused() - before, 1, "one try per round");

    // Only a few of the fifty are remembered.
    sim.set_online(0, true);
    sim.later(60);
    let before = sim.net.world.lock().unwrap().reached.len();
    block_on(sim.d(1).retry());
    let asked = sim.net.world.lock().unwrap().reached.len() - before;
    assert!((1..=8).contains(&asked), "asked about {asked} groups");
    assert_eq!(sim.d(1).node().groups().count(), 1);

    // And they're forgotten in the end, while a real group isn't.
    let made_up = Packet::Poke {
        group: GroupId([99; 32]),
    };
    sim.hand_over(0, 1, made_up);
    block_on(sim.d(0).send(g, "a real one")).unwrap();
    sim.set_online(0, false);
    block_on(sim.d(1).step());
    sim.later(2 * 24 * 60 * 60);
    block_on(sim.d(1).retry());
    sim.set_online(0, true);
    sim.later(60);
    let before = sim.net.world.lock().unwrap().reached.len();
    sim.settle();
    assert_eq!(sim.texts(1, g), vec!["a real one"]);
    assert!(sim.net.world.lock().unwrap().reached.len() > before);
    assert_eq!(sim.d(1).node().groups().count(), 1);
}

/// A contact who answers, but slowly, can't stretch a round of retries: the
/// rest waits for the next round.
#[test]
fn a_slow_contact_cant_stretch_a_round() {
    let (sim, _) = quiet_pair();
    for i in 0..8 {
        let made_up = Packet::Poke {
            group: GroupId([i; 32]),
        };
        sim.hand_over(0, 1, made_up);
    }
    sim.set_online(0, false);
    block_on(sim.d(1).step());
    sim.set_online(0, true);
    sim.later(60);
    {
        let mut w = sim.net.world.lock().unwrap();
        w.slow = Some((sim.clock.clone(), 14));
        w.reached.clear();
    }
    let start = sim.now();
    block_on(sim.d(1).retry());
    assert!(sim.now() - start <= 45, "took {} s", sim.now() - start);
    // Nothing is lost: later rounds get through the rest.
    for _ in 0..5 {
        sim.later(60);
        block_on(sim.d(1).retry());
    }
    assert_eq!(sim.net.world.lock().unwrap().reached.len(), 8);
}

/// The limits above must not lose a real invitation to a new group.
#[test]
fn an_invitation_cut_short_is_retried() {
    let sim = Sim::new(2);
    sim.meet(0, 1);
    let g = block_on(sim.d(0).create_group("pals", &[sim.id(1)])).unwrap();
    sim.set_online(0, false);
    sim.settle();
    assert!(sim.d(1).node().group(g).is_none());
    sim.later(60 * 60);
    sim.settle();
    sim.set_online(0, true);
    sim.later(60);
    sim.settle();
    assert!(sim.d(1).node().group(g).is_some());
}

/// Review of K36, 3: retries go out side by side.
#[test]
fn a_stuck_phone_doesnt_delay_retries_to_the_others() {
    for (stuck, other) in [(1, 2), (2, 1)] {
        let (sim, g) = group_of_three();
        sim.set_online(1, false);
        sim.set_online(2, false);
        block_on(sim.d(0).send(g, "anyone?")).unwrap();
        sim.set_online(1, true);
        sim.set_online(2, true);
        sim.later(60);
        {
            let mut w = sim.net.world.lock().unwrap();
            w.stuck.insert(sim.phones[stuck].endpoint);
            w.reached.clear();
        }
        let mut retry = std::pin::pin!(sim.d(0).retry());
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        assert!(retry.as_mut().poll(&mut cx).is_pending());
        assert_eq!(
            sim.net.world.lock().unwrap().reached,
            vec![sim.phones[other].endpoint]
        );
    }
}

/// K38: a sync asks the members side by side. One who never answers
/// (stuck, as if waiting for a timeout) doesn't hold up the messages of
/// another, whichever of them is asked first.
#[test]
fn a_stuck_member_doesnt_hold_up_the_others_k38() {
    for (stuck, writer) in [(1, 2), (2, 1)] {
        let (sim, g) = group_of_three();
        block_on(sim.d(writer).send(g, "news")).unwrap();
        sim.net
            .world
            .lock()
            .unwrap()
            .stuck
            .insert(sim.phones[stuck].endpoint);
        let mut sync = std::pin::pin!(sim.d(0).sync(g, None));
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        assert!(sync.as_mut().poll(&mut cx).is_pending(), "still waiting");
        assert_eq!(sim.texts(0, g), vec!["news"], "stuck: {stuck}");
    }
}

/// K38: the same for `step`. A poker that never answers doesn't hold up
/// another poker's group.
#[test]
fn a_stuck_poker_doesnt_hold_up_another_group_k38() {
    let sim = Sim::new(3);
    sim.meet(0, 1);
    sim.meet(0, 2);
    let with_1 = block_on(sim.d(0).create_group("one", &[sim.id(1)])).unwrap();
    let with_2 = block_on(sim.d(0).create_group("two", &[sim.id(2)])).unwrap();
    sim.settle();
    for stuck in [1, 2] {
        let writer = 3 - stuck;
        let (g, other) = if writer == 1 {
            (with_1, with_2)
        } else {
            (with_2, with_1)
        };
        let text = format!("from {writer}");
        // Both poke phone 0; the stuck one first, the writer then.
        sim.hand_over(stuck, 0, Packet::Poke { group: other });
        block_on(sim.d(writer).send(g, &text)).unwrap();
        sim.net
            .world
            .lock()
            .unwrap()
            .stuck
            .insert(sim.phones[stuck].endpoint);
        {
            let mut step = std::pin::pin!(sim.d(0).step());
            let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
            assert!(step.as_mut().poll(&mut cx).is_pending(), "still waiting");
            assert_eq!(sim.texts(0, g).last(), Some(&text), "stuck: {stuck}");
        }
        sim.net.world.lock().unwrap().stuck.clear();
        sim.settle();
    }
}

/// Review of K36, 5: two contacts poke about a group this phone doesn't
/// have yet, and the first can't be reached. The second must be asked.
#[test]
fn every_poker_is_asked() {
    let sim = Sim::new(3);
    sim.meet(0, 1);
    sim.meet(0, 2);
    sim.meet(1, 2);
    let g = block_on(sim.d(0).create_group("friends", &[sim.id(1), sim.id(2)])).unwrap();
    // Phone 1 fetches the group and, later, pokes about its `Seen`.
    block_on(sim.d(1).step());
    sim.later(60);
    block_on(sim.d(1).step());
    sim.set_online(0, false);
    assert!(sim.d(2).node().group(g).is_none());
    block_on(sim.d(2).step());
    assert!(sim.d(2).node().group(g).is_some());
}

/// Retries run beside `step`, so two syncs of a group can overlap: one that
/// finds nothing drops the empty copy while the other still needs it.
#[test]
fn overlapping_syncs_of_a_new_group_are_safe() {
    let sim = Sim::new(2);
    sim.meet(0, 1);
    let g = block_on(sim.d(0).create_group("pals", &[sim.id(1)])).unwrap();
    let now = sim.now();
    let mut first = sim.d(1).node().begin_sync(g, Some(sim.id(0)));
    let mut second = sim.d(1).node().begin_sync(g, Some(sim.id(0)));
    let mut third = sim.d(1).node().begin_sync(g, Some(sim.id(0)));
    for run in [&mut first, &mut third] {
        run.next_request().unwrap();
        sim.d(1).node().on_sync_reply(run, None, now).unwrap();
    }
    sim.d(1).node().finish_sync(first, now);
    sim.d(1).node().finish_sync(third, now);
    while let Some((_, ask)) = second.next_request() {
        let answer = sim.hand_over(1, 0, ask);
        sim.d(1)
            .node()
            .on_sync_reply(&mut second, answer, now)
            .unwrap();
    }
    let report = sim.d(1).node().finish_sync(second, now);
    assert!(report.received > 0);
    assert!(sim.d(1).node().group(g).is_some());
}

/// Only what's new is reported, once, and not again after a restart.
#[test]
fn the_watcher_reports_each_change_once() {
    use firl_node::watch::{Event, Watcher};
    let mut sim = Sim::new(2);
    let mut w = Watcher::new(&mut sim.d(1).node());
    sim.meet(0, 1);
    let news = w.changes(&mut sim.d(1).node());
    assert_eq!(news, vec![Event::ContactAdded(sim.id(0))]);

    let g = block_on(sim.d(0).create_group("pals", &[sim.id(1)])).unwrap();
    sim.settle();
    let news = w.changes(&mut sim.d(1).node());
    assert_eq!(news, vec![Event::ChatAdded(g)]);

    block_on(sim.d(0).send(g, "hi")).unwrap();
    sim.settle();
    let news = w.changes(&mut sim.d(1).node());
    assert_eq!(news[0], Event::ChatChanged(g));
    assert!(
        matches!(&news[1], Event::MessageReceived(id, l) if *id == g && l.text.as_deref() == Some("hi"))
    );
    assert_eq!(news.len(), 2);
    assert!(w.changes(&mut sim.d(1).node()).is_empty());

    // One's own message changes the chat but isn't received.
    block_on(sim.d(1).send(g, "hello")).unwrap();
    let news = w.changes(&mut sim.d(1).node());
    assert_eq!(news, vec![Event::ChatChanged(g)]);

    sim.restart(1);
    let mut w = Watcher::new(&mut sim.d(1).node());
    assert!(w.changes(&mut sim.d(1).node()).is_empty());
}

/// K43: both phones hear that a meeting was finished, also between people
/// who had met before. It's the only way the one who confirmed first knows.
#[test]
fn meeting_again_is_reported_too() {
    use firl_node::watch::{Event, Watcher};
    let mut sim = Sim::new(3);
    sim.meet(0, 1);
    sim.meet(0, 2);
    let mut w = [0, 1].map(|i| Watcher::new(&mut sim.d(i).node()));
    sim.meet(0, 1);
    for (i, other) in [(0, 1), (1, 0)] {
        let news = w[i].changes(&mut sim.d(i).node());
        assert_eq!(news, vec![Event::MetAgain(sim.id(other))]);
        assert!(w[i].changes(&mut sim.d(i).node()).is_empty(), "once");
    }
    sim.restart(0);
    let mut w = Watcher::new(&mut sim.d(0).node());
    assert!(w.changes(&mut sim.d(0).node()).is_empty());
}

/// A contact poking about a made-up group doesn't show up as a chat.
#[test]
fn the_watcher_ignores_groups_this_phone_isnt_in() {
    use firl_node::watch::Watcher;
    let (sim, _) = quiet_pair();
    let mut w = Watcher::new(&mut sim.d(1).node());
    let made_up = GroupId([7; 32]);
    let run = sim.d(1).node().begin_sync(made_up, Some(sim.id(0)));
    assert!(sim.d(1).node().group(made_up).is_some(), "an empty copy");
    assert!(w.changes(&mut sim.d(1).node()).is_empty());
    sim.d(1).node().finish_sync(run, sim.now());
}

// ───────────────────────── removing a contact (ADR 0005, 0039) ─────────────────────────

/// Is `who` a contact of `i`?
fn has_contact(sim: &Sim, i: usize, who: usize) -> bool {
    sim.d(i).node().contact(sim.id(who)).is_some()
}

/// Who is in `g`, as phone `i` sees it.
fn members(sim: &Sim, i: usize, g: GroupId) -> BTreeSet<PublicKey> {
    let node = sim.d(i).node();
    node.group(g)
        .unwrap()
        .active_members()
        .into_iter()
        .collect()
}

#[test]
fn removing_a_contact_leaves_the_shared_groups_only() {
    let (sim, g) = group_of_three();
    let with_carol = block_on(sim.d(0).create_group("two", &[sim.id(2)])).unwrap();
    block_on(sim.d(1).send(g, "before")).unwrap();
    sim.settle();
    sim.later(10);
    sim.d(0).unfriend(sim.id(1)).unwrap();
    assert!(!has_contact(&sim, 0, 1), "gone at once");
    sim.settle();
    // Alice left the group she shared with Bob; nobody else did.
    for i in 0..3 {
        assert_eq!(members(&sim, i, g), [sim.id(1), sim.id(2)].into(), "{i}");
    }
    assert_eq!(members(&sim, 2, with_carol), [sim.id(0), sim.id(2)].into());
    // One side is enough: Bob's phone dropped her too. Carol keeps both.
    assert!(!has_contact(&sim, 1, 0));
    assert!(has_contact(&sim, 2, 0) && has_contact(&sim, 2, 1));
    // Old messages stay, with a name; new ones don't reach her.
    block_on(sim.d(1).send(g, "after")).unwrap();
    sim.settle();
    assert_eq!(sim.texts(0, g), ["before"]);
    assert_eq!(sim.texts(2, g), ["before", "after"]);
    assert!(sim.d(0).node().name_of(sim.id(1)).is_some());
}

/// In a chat of two, only the one who left can tell the other.
#[test]
fn someone_out_of_reach_hears_later_also_after_a_restart() {
    let mut sim = Sim::new(2);
    sim.meet(0, 1);
    let g = block_on(sim.d(0).create_group("two", &[sim.id(1)])).unwrap();
    sim.settle();
    sim.set_online(1, false);
    sim.later(10);
    sim.d(0).unfriend(sim.id(1)).unwrap();
    sim.settle();
    sim.restart(0);
    assert!(!has_contact(&sim, 0, 1), "saved");
    assert!(
        members(&sim, 1, g).contains(&sim.id(0)),
        "Bob can't know yet"
    );
    sim.set_online(1, true);
    sim.later(60);
    sim.settle();
    assert_eq!(members(&sim, 1, g), [sim.id(1)].into());
    assert!(!has_contact(&sim, 1, 0));
    // He knows: nobody is poked about it any more.
    sim.restart(0);
    let before = sim.net.world.lock().unwrap().reached.len();
    sim.later(60);
    sim.settle();
    assert_eq!(sim.net.world.lock().unwrap().reached.len(), before);
}

/// Whoever still counts this phone in hears about it when they write.
#[test]
fn someone_who_missed_it_hears_when_they_write() {
    let (sim, g) = group_of_three();
    sim.later(10);
    sim.d(0).unfriend(sim.id(1)).unwrap();
    // Carol began to fetch it, and lost the connection halfway.
    let (_, ask) = sim.d(2).node().begin_sync(g, None).next_request().unwrap();
    assert!(matches!(
        sim.hand_over(2, 0, ask),
        Some(Packet::Reply { .. })
    ));
    sim.settle();
    assert!(members(&sim, 2, g).contains(&sim.id(0)), "not heard yet");
    sim.hand_over(2, 0, Packet::Poke { group: g }).unwrap();
    sim.settle();
    assert_eq!(members(&sim, 2, g), [sim.id(1), sim.id(2)].into());
}

/// Carol doesn't know, and starts a group with both: Alice leaves it.
#[test]
fn a_new_group_with_a_removed_person_is_left() {
    let sim = Sim::new(3);
    sim.meet(0, 1);
    sim.meet(0, 2);
    sim.meet(1, 2);
    sim.later(10);
    sim.d(0).unfriend(sim.id(1)).unwrap();
    sim.settle();
    // They shared no group, so Bob wasn't told (it's private).
    assert!(has_contact(&sim, 1, 0));
    let g = block_on(sim.d(2).create_group("all", &[sim.id(0), sim.id(1)])).unwrap();
    // She's out as soon as she has the group, so nothing she writes next
    // can reach Bob.
    block_on(sim.d(0).sync(g, Some(sim.id(2))));
    assert!(block_on(sim.d(0).send(g, "hi")).is_err());
    sim.settle();
    for i in 0..3 {
        assert_eq!(members(&sim, i, g), [sim.id(1), sim.id(2)].into(), "{i}");
    }
    assert!(!has_contact(&sim, 1, 0));
}

#[test]
fn a_removed_person_cant_start_a_chat_or_ask_for_proofs() {
    let sim = Sim::new(2);
    sim.meet(0, 1);
    sim.later(10);
    sim.d(0).unfriend(sim.id(1)).unwrap();
    let err = block_on(sim.d(0).create_group("two", &[sim.id(1)]));
    assert_eq!(err, Err(firl_node::NodeError::NotAContact));
    let ask = Packet::ProofsAsk {
        members: vec![sim.id(0), sim.id(1)],
    };
    assert!(matches!(sim.hand_over(1, 0, ask), Some(Packet::Refused)));
    // Bob hasn't heard, so his phone lets him try. Nothing shows up here.
    let g = block_on(sim.d(1).create_group("two", &[sim.id(0)])).unwrap();
    block_on(sim.d(1).send(g, "hello?")).unwrap();
    sim.settle();
    assert!(sim.d(0).node().group(g).is_none());
}

/// ADR 0033: proofs hold only MetCerts between the phone asked and the
/// people asked about, never about anyone else it met.
#[test]
fn proofs_are_only_about_the_people_asked_about() {
    let sim = Sim::new(4);
    sim.meet(0, 1);
    sim.meet(1, 2);
    sim.meet(1, 3);
    let ask = Packet::ProofsAsk {
        members: vec![sim.id(2)],
    };
    let Some(Packet::Proofs(p)) = sim.hand_over(0, 1, ask) else {
        panic!("a contact gets an answer");
    };
    assert_eq!(p.certs.len(), 1);
    assert!(p.certs[0].connects(sim.id(1), sim.id(2)));
    let stranger = Packet::ProofsAsk {
        members: vec![Identity::new(Arc::new(SoftwareSigner::generate())).id()],
    };
    let Some(Packet::Proofs(p)) = sim.hand_over(0, 1, stranger) else {
        panic!("a contact gets an answer");
    };
    assert!(p.certs.is_empty(), "nothing about people it never met");
}

#[test]
fn meeting_again_makes_them_contacts_again() {
    let mut sim = Sim::new(2);
    sim.meet(0, 1);
    let old = block_on(sim.d(0).create_group("old", &[sim.id(1)])).unwrap();
    sim.settle();
    sim.later(10);
    sim.d(0).unfriend(sim.id(1)).unwrap();
    sim.settle();
    sim.later(10);
    sim.meet(0, 1);
    // The old group still holds the unfriend: it doesn't count any more.
    block_on(sim.d(1).sync(old, None));
    sim.restart(0);
    sim.restart(1);
    sim.settle();
    assert!(has_contact(&sim, 0, 1) && has_contact(&sim, 1, 0));
    let g = block_on(sim.d(1).create_group("new", &[sim.id(0)])).unwrap();
    block_on(sim.d(1).send(g, "hi again")).unwrap();
    sim.settle();
    assert_eq!(sim.texts(0, g), ["hi again"]);
    assert_eq!(members(&sim, 0, g).len(), 2);
}

/// Alice confirmed Bob's code, then removed him: him taking her code after
/// that mustn't bring him back.
#[test]
fn a_code_from_before_the_removal_doesnt_undo_it() {
    let sim = Sim::new(2);
    sim.meet(0, 1);
    let a = sim.d(0).node().meet_code(sim.now()).unwrap();
    let b = sim.d(1).node().meet_code(sim.now()).unwrap();
    assert!(block_on(sim.d(0).meet(&b)).unwrap().is_none());
    sim.later(10);
    sim.d(0).unfriend(sim.id(1)).unwrap();
    let _ = block_on(sim.d(1).meet(&a));
    assert!(!has_contact(&sim, 0, 1));
}

/// Nobody can make two others drop each other: only the unfriender's own
/// signature counts.
#[test]
fn a_forged_unfriend_removes_nobody() {
    let (sim, g) = group_of_three();
    let mallory = sim.phones[2].identity.clone();
    let forged = ContactRevocation::sign(sim.id(0), sim.id(1), sim.now(), |b| mallory.sign(b));
    let env = {
        let node = sim.d(2).node();
        let log = node.group(g).unwrap();
        let mut deps = log.version_vector();
        deps.remove(&sim.id(2));
        let body = Body::Revoke(GroupRevocation::Contact(forged.unwrap()));
        let seq = log.last_seq(sim.id(2)) + 1;
        mallory.envelope(g, seq, deps, sim.now(), body).unwrap()
    };
    // Mallory's phone is changed: it keeps and serves the message anyway.
    let p = &sim.phones[2];
    let key = [&g.0[..], env.author.as_bytes(), &env.seq.to_be_bytes()[..]].concat();
    let mut store = p.store.clone();
    store
        .write(Batch::new().put("messages", key, to_frame(&env)))
        .unwrap();
    let mut sim = sim;
    sim.restart(2);
    sim.settle();
    for i in 0..2 {
        block_on(sim.d(i).sync(g, None));
    }
    assert!(has_contact(&sim, 0, 1) && has_contact(&sim, 1, 0));
    assert_eq!(members(&sim, 0, g).len(), 3);
}

#[test]
fn the_watcher_reports_a_removal_on_both_phones() {
    use firl_node::watch::{Event, Watcher};
    let sim = Sim::new(2);
    sim.meet(0, 1);
    block_on(sim.d(0).create_group("two", &[sim.id(1)])).unwrap();
    sim.settle();
    let mut seen: Vec<Watcher> = (0..2).map(|i| Watcher::new(&mut sim.d(i).node())).collect();
    sim.later(10);
    sim.d(0).unfriend(sim.id(1)).unwrap();
    sim.settle();
    for (i, other) in [(0, 1), (1, 0)] {
        let events = seen[i].changes(&mut sim.d(i).node());
        let gone = Event::ContactRemoved(sim.id(other));
        assert_eq!(
            events.iter().filter(|e| **e == gone).count(),
            1,
            "{events:?}"
        );
        assert!(events.iter().any(|e| matches!(e, Event::ChatChanged(_))));
        assert!(seen[i].changes(&mut sim.d(i).node()).is_empty());
    }
}

// ───────────────────────── leaving a group ─────────────────────────

/// Leaving works out of reach and across a restart; everyone stays friends,
/// and whoever left can be added again.
#[test]
fn leaving_a_group_reaches_the_others_and_can_be_undone() {
    let (mut sim, g) = group_of_three();
    block_on(sim.d(1).send(g, "before")).unwrap();
    sim.settle();
    sim.set_online(0, false);
    sim.later(10);
    sim.d(0).leave(g).unwrap();
    assert!(!members(&sim, 0, g).contains(&sim.id(0)));
    assert!(sim.d(0).leave(g).is_err(), "once");
    assert!(block_on(sim.d(0).send(g, "x")).is_err());
    sim.settle();
    sim.restart(0);
    sim.set_online(0, true);
    sim.later(60);
    sim.settle();
    for i in 0..3 {
        assert_eq!(members(&sim, i, g), [sim.id(1), sim.id(2)].into(), "{i}");
    }
    assert!(has_contact(&sim, 0, 1) && has_contact(&sim, 1, 0));
    block_on(sim.d(1).send(g, "without her")).unwrap();
    sim.settle();
    assert_eq!(sim.texts(0, g), ["before"]);

    block_on(sim.d(2).add_member(g, sim.id(0))).unwrap();
    sim.settle();
    block_on(sim.d(1).send(g, "welcome back")).unwrap();
    sim.settle();
    let hers = sim.texts(0, g);
    assert_eq!(hers.last().unwrap(), "welcome back");
    assert!(!hers.contains(&"without her".to_string()), "{hers:?}");
}

/// Someone who leaves, is added again and leaves again tells everyone at
/// once, also those who heard of the first time through someone else.
#[test]
fn leaving_again_is_told_at_once() {
    let (sim, g) = group_of_three();
    for round in 0..3 {
        sim.later(5);
        sim.d(2).leave(g).unwrap();
        sim.settle();
        for i in 0..2 {
            let left = [sim.id(0), sim.id(1)].into();
            assert_eq!(members(&sim, i, g), left, "round {round}, phone {i}");
        }
        sim.later(5);
        block_on(sim.d(0).add_member(g, sim.id(2))).unwrap();
        sim.settle();
        assert_eq!(members(&sim, 2, g).len(), 3, "round {round}");
    }
}

#[test]
fn leaving_an_unknown_group_is_an_error() {
    let sim = Sim::new(1);
    let err = sim.d(0).leave(GroupId([7; 32]));
    assert_eq!(err, Err(firl_node::NodeError::UnknownGroup));
}

// ───────────────────────── names ─────────────────────────

/// A name belongs to this phone: it survives a restart, a removal and
/// meeting again, and the other person never gets it.
#[test]
fn a_name_given_to_a_contact_stays_on_this_phone() {
    use firl_node::watch::{Event, Watcher};
    let mut sim = Sim::new(2);
    sim.meet(0, 1);
    let bob = sim.id(1);
    let first = sim.d(0).node().name_of(bob).unwrap().to_string();
    let mut w = Watcher::new(&mut sim.d(0).node());
    assert_eq!(sim.d(0).node().rename(bob, " Bob\n").unwrap(), "Bob");
    let news = w.changes(&mut sim.d(0).node());
    assert_eq!(news, vec![Event::ContactRenamed(bob)]);
    sim.restart(0);
    let name = |sim: &Sim| sim.d(0).node().name_of(bob).unwrap().to_string();
    assert_eq!(name(&sim), "Bob");
    sim.meet(0, 1);
    assert_eq!(name(&sim), "Bob", "met again");
    sim.later(10);
    sim.d(0).unfriend(bob).unwrap();
    assert!(sim.d(0).node().rename(bob, "x").is_err(), "not a contact");
    sim.later(10);
    sim.meet(0, 1);
    assert_eq!(name(&sim), "Bob", "removed and met again");
    assert_eq!(sim.d(0).node().rename(bob, "  ").unwrap(), first);
}

// ───────────────────────── unread ─────────────────────────

/// Others' messages count as unread until marked, also after a restart;
/// one's own never do.
#[test]
fn unread_messages_are_counted_until_read() {
    let (mut sim, g) = group_of_three();
    let sum = |sim: &Sim, i: usize| sim.d(i).node().summary(g).unwrap();
    let empty = sum(&sim, 1);
    assert!(empty.last.is_none() && empty.unread == 0 && empty.at > 0);
    for (i, text) in [(0, "one"), (0, "two"), (2, "three")] {
        sim.later(5);
        block_on(sim.d(i).send(g, text)).unwrap();
        sim.settle();
    }
    let now = sum(&sim, 1);
    let last = now.last.unwrap();
    assert_eq!(last.text.as_deref(), Some("three"));
    assert_eq!((last.author, now.at), (sim.id(2), last.sent_at));
    assert_eq!(now.unread, 3);
    assert_eq!(sum(&sim, 0).unread, 1, "not her own");

    sim.d(1).node().mark_read(g).unwrap();
    assert_eq!(sum(&sim, 1).unread, 0);
    sim.restart(1);
    assert_eq!(sum(&sim, 1).unread, 0, "kept");
    assert_eq!(sum(&sim, 2).unread, 2, "each phone has its own count");
    sim.later(5);
    block_on(sim.d(0).send(g, "four")).unwrap();
    sim.settle();
    assert_eq!(sum(&sim, 1).unread, 1);
}

/// K45: the chats list showed the last *sent* message; one written while
/// offline didn't show until it went out.
#[test]
fn the_summary_shows_a_message_not_sent_yet_k45() {
    let (sim, g) = group_of_three();
    sim.later(5);
    block_on(sim.d(1).send(g, "sent")).unwrap();
    sim.settle();
    sim.later(60);
    let n = sim.d(0).node().queue_send(g, "not yet", sim.now()).unwrap();
    let sum = sim.d(0).node().summary(g).unwrap();
    let unsent = sum.unsent.expect("the message not sent yet");
    assert_eq!((unsent.n, unsent.text.as_str()), (n, "not yet"));
    assert_eq!(sum.at, unsent.at, "its time, the latest");
    assert_eq!(sum.last.unwrap().text.as_deref(), Some("sent"));
    assert_eq!(
        sim.d(1).node().summary(g).unwrap().unsent,
        None,
        "only on the writer's phone"
    );
    sim.settle();
    let sum = sim.d(0).node().summary(g).unwrap();
    assert_eq!(sum.unsent, None, "gone once sent");
    assert_eq!(sum.last.unwrap().text.as_deref(), Some("not yet"));
}

/// What was written before someone joined stays locked for them, and isn't
/// "unread".
#[test]
fn locked_messages_are_not_unread() {
    let sim = Sim::new(3);
    sim.meet(0, 1);
    sim.meet(0, 2);
    sim.meet(1, 2);
    let g = block_on(sim.d(0).create_group("pals", &[sim.id(1)])).unwrap();
    sim.settle();
    block_on(sim.d(0).send(g, "before")).unwrap();
    sim.settle();
    block_on(sim.d(0).add_member(g, sim.id(2))).unwrap();
    sim.settle();
    let s = sim.d(2).node().summary(g).unwrap();
    assert_eq!((s.unread, s.last.unwrap().text), (0, None));
    sim.d(2).node().mark_read(g).unwrap();
    sim.later(5);
    block_on(sim.d(1).send(g, "welcome")).unwrap();
    sim.settle();
    assert_eq!(sim.d(2).node().summary(g).unwrap().unread, 1);
    let unknown = sim.d(2).node().mark_read(GroupId([7; 32]));
    assert_eq!(unknown, Err(firl_node::NodeError::UnknownGroup));
}

// ───────────────────────── delivery ─────────────────────────

/// A message counts as delivered to someone once their phone said it has
/// it, not when it was sent.
#[test]
fn a_message_is_delivered_once_their_phone_has_it() {
    use firl_node::watch::{Event, Watcher};
    let (mut sim, g) = group_of_three();
    let (bob, carol) = (sim.id(1), sim.id(2));
    let has = |sim: &Sim, who| {
        let node = sim.d(0).node();
        let own = node.group(g).unwrap().last_seq(node.id());
        node.reached(g)[&who] == own
    };
    sim.set_online(2, false);
    block_on(sim.d(0).send(g, "hello")).unwrap();
    assert!(!has(&sim, bob) && !has(&sim, carol));
    let mut w = Watcher::new(&mut sim.d(0).node());
    sim.settle();
    assert!(has(&sim, bob) && !has(&sim, carol));
    let news = w.changes(&mut sim.d(0).node());
    assert_eq!(news, vec![Event::ChatChanged(g)], "for the screen");
    assert_eq!(w.changes(&mut sim.d(0).node()), vec![]);

    sim.set_online(1, false);
    sim.restart(0);
    assert!(has(&sim, bob), "kept");

    // Carol gets it from Alice later.
    sim.set_online(2, true);
    sim.later(60);
    sim.settle();
    assert!(has(&sim, carol));
    sim.d(2).leave(g).unwrap();
    sim.settle();
    let left = sim.d(0).node().reached(g);
    assert_eq!(left.keys().copied().collect::<Vec<_>>(), [bob]);
}

/// The check after a delivery ends by itself: quiet phones stay quiet.
#[test]
fn checking_deliveries_comes_to_an_end() {
    let (sim, g) = group_of_three();
    for i in 0..3 {
        block_on(sim.d(i).send(g, "hi")).unwrap();
    }
    sim.settle();
    for _ in 0..3 {
        for i in 0..3 {
            let synced = block_on(sim.d(i).step());
            assert!(synced.is_empty(), "{i} still syncs: {synced:?}");
        }
    }
}

/// Writing a message only keeps it: it's sent in the background, once the
/// group is caught up with, and reaches someone out of reach later.
#[test]
fn a_queued_message_is_sent_in_the_background() {
    use firl_node::watch::{Event, Watcher};
    let (sim, g) = quiet_pair();
    sim.set_online(1, false);
    let mut w = Watcher::new(&mut sim.d(0).node());
    sim.d(0).queue(g, "first").unwrap();
    sim.d(0).queue(g, "second").unwrap();
    assert_eq!(sim.d(0).node().unsent(g).len(), 2);
    assert!(sim.texts(0, g).is_empty(), "not sent yet");
    assert_eq!(w.changes(&mut sim.d(0).node()), vec![Event::ChatChanged(g)]);

    sim.settle();
    assert!(sim.d(0).node().unsent(g).is_empty());
    assert_eq!(sim.texts(0, g), vec!["first", "second"]);
    assert!(sim.texts(1, g).is_empty());

    sim.set_online(1, true);
    sim.later(60);
    sim.settle();
    assert_eq!(sim.texts(1, g), vec!["first", "second"]);
}

/// The app is killed before a written message was sent: it's sent after
/// the restart, once.
#[test]
fn an_unsent_message_survives_a_restart() {
    let (mut sim, g) = quiet_pair();
    sim.d(0).queue(g, "before the crash").unwrap();
    sim.restart(0);
    assert_eq!(sim.d(0).node().unsent(g)[0].text, "before the crash");
    sim.settle();
    sim.restart(0);
    sim.settle();
    assert!(sim.d(0).node().unsent(g).is_empty());
    assert_eq!(sim.texts(1, g), vec!["before the crash"]);
}

// ───────────────────────── notes ─────────────────────────

/// Every phone shows the same notes at the same places, and nobody learns
/// that someone left because of an unfriending.
#[test]
fn notes_say_who_came_and_went() {
    use firl_node::notes::What;
    let sim = Sim::new(3);
    sim.meet(0, 1);
    sim.meet(0, 2);
    sim.meet(1, 2);
    let (a, b, c) = (sim.id(0), sim.id(1), sim.id(2));
    let g = block_on(sim.d(0).create_group("pals", &[b])).unwrap();
    sim.settle();
    let say = |i: usize, text: &str| {
        sim.later(5);
        block_on(sim.d(i).send(g, text)).unwrap();
        sim.settle();
    };
    say(0, "one");
    sim.later(5);
    block_on(sim.d(1).add_member(g, c)).unwrap();
    sim.settle();
    say(2, "two");
    sim.later(5);
    sim.d(2).leave(g).unwrap();
    sim.settle();
    say(1, "three");
    sim.later(5);
    block_on(sim.d(0).add_member(g, c)).unwrap();
    sim.settle();
    sim.later(5);
    sim.d(2).unfriend(b).unwrap();
    sim.settle();

    let notes = |i: usize| -> Vec<(PublicKey, What, usize)> {
        let all = sim.d(i).node().notes(g).unwrap();
        all.into_iter()
            .map(|n| (n.author, n.what, n.place))
            .collect()
    };
    let expected = [
        (a, What::Started, 0),
        (b, What::Added(c), 1),
        (c, What::Left(c), 2),
        (a, What::Added(c), 3),
        (c, What::Left(c), 3),
    ];
    for i in 0..2 {
        assert_eq!(notes(i), expected, "{i}");
    }
    let unknown = sim.d(0).node().notes(GroupId([7; 32]));
    assert_eq!(unknown, Err(firl_node::NodeError::UnknownGroup));
}

/// An unfriending made while out of reach races the other being added
/// again. However the rules order them, the notes end with the same people
/// as the group. Which way the race goes depends on the order of concurrent
/// messages (random ciphertexts, K19); since K31 (ADR 0049) the unfriend is
/// applied itself more often, so runs go on (up to 200) until the race has
/// come up, and every run is checked.
#[test]
fn notes_agree_with_who_is_in_the_group() {
    use firl_node::notes::What;
    let mut unnoticed = 0;
    for run in 0..200 {
        if run >= 24 && unnoticed > 0 {
            break;
        }
        let (sim, g) = group_of_three();
        let (a, b, c) = (sim.id(0), sim.id(1), sim.id(2));
        sim.set_online(1, false);
        sim.later(5);
        sim.d(2).leave(g).unwrap();
        sim.later(60);
        sim.settle();
        block_on(sim.d(0).add_member(g, c)).unwrap();
        for _ in 0..3 {
            sim.later(60);
            sim.settle();
        }
        sim.d(1).unfriend(c).unwrap();
        sim.later(5);
        sim.set_online(1, true);
        for _ in 0..4 {
            sim.later(60);
            sim.settle();
        }
        for i in [0, 2] {
            let node = sim.d(i).node();
            let notes = node.notes(g).unwrap();
            let mut inside = BTreeSet::from([a, b, c]);
            for n in &notes {
                match n.what {
                    What::Started => {}
                    What::Added(k) => assert!(inside.insert(k), "{notes:?}"),
                    What::Left(k) => assert!(inside.remove(&k), "{notes:?}"),
                }
                unnoticed += usize::from(matches!(n.what, What::Left(k) if k != n.author));
            }
            let now: BTreeSet<_> = node
                .group(g)
                .unwrap()
                .active_members()
                .into_iter()
                .collect();
            assert_eq!(inside, now, "{notes:?}");
        }
    }
    assert!(unnoticed > 0, "the race came up");
}

// ───────────────────────── phones out of reach ─────────────────────────

/// Asking whether a message arrived doesn't wait for members out of reach.
#[test]
fn a_delivery_check_asks_only_who_fetched() {
    let (sim, g) = group_of_three();
    block_on(sim.d(0).send(g, "hi")).unwrap();
    sim.set_online(2, false);
    block_on(sim.d(1).step());
    let before = sim.refused();
    let done = block_on(sim.d(0).step());
    assert_eq!(done.len(), 1, "it asked");
    assert_eq!(sim.refused(), before, "but not who is away");
    let node = sim.d(0).node();
    let own = node.group(g).unwrap().last_seq(sim.id(0));
    assert_eq!(node.reached(g)[&sim.id(1)], own);
}

/// "Haven't met" is only said of people whose phones could show it.
#[test]
fn a_phone_out_of_reach_isnt_a_stranger() {
    use firl_node::NodeError;
    let sim = Sim::new(4);
    for (i, j) in [(0, 1), (0, 2), (1, 2), (0, 3)] {
        sim.meet(i, j);
    }
    let (b, c, d) = (sim.id(1), sim.id(2), sim.id(3));
    let g = block_on(sim.d(0).create_group("pals", &[b])).unwrap();
    sim.settle();
    sim.set_online(2, false);
    let add = |who| block_on(sim.d(0).add_member(g, who));
    assert_eq!(add(c), Err(NodeError::OutOfReach(c)));
    // 🔒 Bob and Dave really haven't met, and Dave's phone says so.
    assert!(matches!(add(d), Err(NodeError::Compose(_))));
    // One of the two is enough to show it.
    assert!(block_on(sim.d(0).create_group("b shows it", &[b, c])).is_ok());
    sim.set_online(1, false);
    let none = block_on(sim.d(0).create_group("nobody can", &[b, c]));
    assert!(matches!(none, Err(NodeError::OutOfReach(_))), "{none:?}");
    sim.set_online(2, true);
    sim.later(60);
    sim.settle();
    assert_eq!(add(c), Ok(()));
}

/// K134: a message written while the key was locked waited for the next
/// retry after the unlock. The app catches up after an unlock, and that
/// sends what waits, at once.
#[test]
fn catching_up_sends_what_waits_k134() {
    let (sim, g) = group_of_three();
    sim.d(0).queue(g, "after the unlock").unwrap();
    block_on(sim.d(0).catch_up());
    assert!(sim.d(0).node().unsent(g).is_empty(), "sent");
    block_on(sim.d(1).catch_up());
    assert_eq!(sim.texts(1, g), vec!["after the unlock"]);
}

/// A phone that slept and wakes up asks everyone by itself: whoever told
/// the news may be gone, and nobody pokes about it again.
#[test]
fn catching_up_needs_no_poke() {
    let (sim, g) = group_of_three();
    sim.set_online(1, false);
    block_on(sim.d(0).send(g, "while you slept")).unwrap();
    block_on(sim.d(2).step());
    sim.set_online(0, false);
    sim.set_online(1, true);
    assert!(sim.texts(1, g).is_empty());
    block_on(sim.d(1).catch_up());
    assert_eq!(sim.texts(1, g).len(), 1);
}

// ---------- meeting by touch (roadmap 2.3, ADR 0045) ----------

#[test]
fn two_phones_meet_by_touch_and_chat() {
    let sim = Sim::new(2);
    let (v0, v1) = sim.touch(0, 1);
    assert_eq!(v0.emoji, v1.emoji, "both screens show the same emoji");
    assert_eq!((v0.who, v1.who), (sim.id(1), sim.id(0)));
    assert_eq!(v0.state, MeetingState::Comparing);
    // Nothing is kept before both confirm.
    assert!(sim.d(0).contacts().is_empty() && sim.d(1).contacts().is_empty());
    assert!(block_on(sim.d(0).confirm_meeting()).unwrap().is_none());
    let now = sim.now();
    assert_eq!(
        sim.d(0).node().meeting(now).unwrap().state,
        MeetingState::WaitingForThem
    );
    assert!(sim.d(0).contacts().is_empty());
    let c = block_on(sim.d(1).confirm_meeting()).unwrap().expect("met");
    assert_eq!(c.id(), sim.id(0));
    // The first to confirm completed when the second's confirmation came.
    assert_eq!(sim.d(0).node().contact(sim.id(1)).unwrap().id(), sim.id(1));
    assert_eq!(
        sim.d(0).node().meeting(now).unwrap().state,
        MeetingState::Met
    );
    let g = block_on(sim.d(0).create_group("touched", &[sim.id(1)])).unwrap();
    block_on(sim.d(0).send(g, "hi")).unwrap();
    sim.settle();
    block_on(sim.d(1).send(g, "hello")).unwrap();
    sim.settle();
    assert_eq!(sim.texts(0, g), vec!["hi", "hello"]);
    assert_eq!(sim.texts(1, g), vec!["hi", "hello"]);
}

/// A JPEG-shaped photo (only its first and last bytes are checked).
fn jpeg(fill: u8) -> Vec<u8> {
    let mut photo = vec![fill; 2_000];
    photo[..3].copy_from_slice(&[0xFF, 0xD8, 0xFF]);
    photo[1_998..].copy_from_slice(&[0xFF, 0xD9]);
    photo
}

/// `i` and `j` touch phones and both confirm.
fn touch_both(sim: &Sim, i: usize, j: usize) -> (MeetingView, MeetingView) {
    let views = sim.touch(i, j);
    assert!(block_on(sim.d(i).confirm_meeting()).unwrap().is_none());
    assert!(block_on(sim.d(j).confirm_meeting()).unwrap().is_some());
    views
}

/// K143 fixed (ADR 0065): names and photos are swapped at the meeting.
/// Each screen shows the other's next to the emoji; the new contact keeps
/// them, also after a restart; a name chosen here wins over the one sent,
/// and the photo is the one from the last meeting.
#[test]
fn names_and_photos_are_swapped_at_the_meeting() {
    let mut sim = Sim::new(2);
    let (ana, bo) = (sim.id(0), sim.id(1));
    sim.d(0)
        .node()
        .set_profile(" Ana\u{202E} ", jpeg(1))
        .unwrap();
    sim.d(1).node().set_profile("Bo", Vec::new()).unwrap();
    let (v0, v1) = touch_both(&sim, 0, 1);
    assert_eq!((v0.name.as_str(), v0.photo.len()), ("Bo", 0));
    assert_eq!((v1.name.as_str(), &v1.photo), ("Ana", &jpeg(1)));
    assert_eq!(sim.d(0).node().name_of(bo), Some("Bo"));
    assert_eq!(sim.d(0).node().photo_of(bo), None);
    sim.restart(1);
    assert_eq!(sim.d(1).node().name_of(ana), Some("Ana"));
    assert_eq!(sim.d(1).node().photo_of(ana), Some(&jpeg(1)[..]));
    // Bo calls her Mum; she changes her name and photo and they meet again.
    sim.d(1).node().rename(ana, "Mum").unwrap();
    sim.d(0).node().set_profile("Anna", jpeg(2)).unwrap();
    sim.later(10);
    let (_, v1) = touch_both(&sim, 0, 1);
    assert_eq!((v1.name.as_str(), &v1.photo), ("Mum", &jpeg(2)));
    assert_eq!(sim.d(1).node().name_of(ana), Some("Mum"));
    assert_eq!(sim.d(1).node().photo_of(ana), Some(&jpeg(2)[..]));
    // She drops her photo: it goes at the next meeting.
    sim.d(0).node().set_profile("Anna", Vec::new()).unwrap();
    sim.later(10);
    touch_both(&sim, 0, 1);
    sim.restart(1);
    assert_eq!(sim.d(1).node().photo_of(ana), None);
    // A name given back to the one from her key takes what she sends next.
    sim.d(1).node().rename(ana, " ").unwrap();
    sim.later(10);
    touch_both(&sim, 0, 1);
    assert_eq!(sim.d(1).node().name_of(ana), Some("Anna"));
}

/// 🔒 A phone sends only a small JPEG as its photo: anything else is
/// refused before a meeting (the other phone would refuse the card).
#[test]
fn only_a_small_jpeg_can_be_the_photo() {
    let sim = Sim::new(1);
    let mut node = sim.d(0).node();
    let mut big = jpeg(3);
    big.splice(10..10, vec![0; firl_node::meeting::MAX_PHOTO]);
    assert!(node.set_profile("Ana", big).is_err());
    let mut png = jpeg(3);
    png[..4].copy_from_slice(b"\x89PNG");
    assert!(node.set_profile("Ana", png).is_err());
    assert!(
        node.set_profile(&"a".repeat(500), jpeg(3)).is_ok(),
        "names are cut"
    );
}

/// K40 fixed: the pairwise session is set up inside the meeting, so a
/// message written right after meeting is readable, whoever says Hello and
/// whoever confirms first.
#[test]
fn a_message_right_after_meeting_by_touch_is_never_locked() {
    let mut seen = BTreeSet::new();
    while seen.len() < 4 {
        let sim = Sim::new(2);
        let maker_says_hello = sim.id(0) < sim.id(1);
        let maker_confirms_first = !seen.contains(&(maker_says_hello, true));
        if !seen.insert((maker_says_hello, maker_confirms_first)) {
            continue;
        }
        let (first, second) = if maker_confirms_first { (0, 1) } else { (1, 0) };
        sim.touch_and_confirm(first, second);
        // No background work: the maker writes at once.
        let g = block_on(sim.d(0).create_group("now", &[sim.id(1)])).unwrap();
        block_on(sim.d(0).send(g, "straight away")).unwrap();
        sim.settle();
        assert_eq!(
            sim.texts(1, g),
            vec!["straight away"],
            "hello: {maker_says_hello}, first: {maker_confirms_first}"
        );
    }
}

/// 🔒 "Not them" on one phone: the other is told, nobody keeps anything,
/// and confirming afterwards fails.
#[test]
fn not_them_ends_the_meeting_on_both_phones() {
    let sim = Sim::new(2);
    sim.touch(0, 1);
    assert!(block_on(sim.d(1).confirm_meeting()).unwrap().is_none());
    block_on(sim.d(0).cancel_meeting());
    let now = sim.now();
    assert_eq!(
        sim.d(0).node().meeting(now).unwrap().state,
        MeetingState::Cancelled
    );
    assert_eq!(
        sim.d(1).node().meeting(now).unwrap().state,
        MeetingState::Cancelled
    );
    assert!(block_on(sim.d(0).confirm_meeting()).is_err());
    assert!(block_on(sim.d(1).confirm_meeting()).is_err());
    sim.settle();
    assert!(sim.d(0).contacts().is_empty() && sim.d(1).contacts().is_empty());
    // A new touch works again.
    sim.touch_and_confirm(0, 1);
    assert_eq!(sim.d(0).contacts().len(), 1);
}

/// 🔒 "Not them" reaches the other phone also when the first try goes to a
/// connection that died with its app (phone run 2026-12-20: the other
/// phone offered Confirm until time ran out).
#[test]
fn not_them_is_sent_again_after_a_dead_connection() {
    let sim = Sim::new(2);
    sim.touch(0, 1);
    sim.net.world.lock().unwrap().stale = 1;
    block_on(sim.d(0).cancel_meeting());
    assert_eq!(
        sim.d(1).node().meeting(sim.now()).unwrap().state,
        MeetingState::Cancelled
    );
}

/// Out of reach for good: "Not them" ends here all the same, and gives up.
#[test]
fn not_them_gives_up_on_a_phone_out_of_reach() {
    let sim = Sim::new(2);
    sim.touch(0, 1);
    sim.net.world.lock().unwrap().offline.insert([2; 32]);
    block_on(sim.d(0).cancel_meeting());
    assert_eq!(
        sim.d(0).node().meeting(sim.now()).unwrap().state,
        MeetingState::Cancelled
    );
    assert!(block_on(sim.d(0).confirm_meeting()).is_err());
}

/// 🔒 A touch more than a minute old starts nothing.
#[test]
fn an_expired_touch_starts_nothing() {
    let sim = Sim::new(2);
    let now = sim.now();
    let t0 = sim.d(0).node().touch_offer(now).unwrap();
    let t1 = sim.d(1).node().touch_offer(now).unwrap();
    sim.later(firl_meet::TOUCH_LIFETIME_SECS + 1);
    let r0 = block_on(sim.d(0).touched(&t1));
    let r1 = block_on(sim.d(1).touched(&t0));
    // The one that dials finds its own touch too old; so would the other.
    assert!(r0.is_err() || r1.is_err());
    let now = sim.now();
    assert!(sim.d(0).node().meeting(now).is_none() && sim.d(1).node().meeting(now).is_none());
}

/// 🔒 Emoji not confirmed within five minutes: the meeting can't be finished.
#[test]
fn a_meeting_not_confirmed_in_time_expires() {
    let sim = Sim::new(2);
    sim.touch(0, 1);
    assert!(block_on(sim.d(0).confirm_meeting()).unwrap().is_none());
    sim.later(firl_meet::CONFIRM_LIFETIME_SECS + 1);
    let now = sim.now();
    assert_eq!(
        sim.d(1).node().meeting(now).unwrap().state,
        MeetingState::Expired
    );
    assert!(block_on(sim.d(1).confirm_meeting()).is_err());
    assert!(sim.d(0).contacts().is_empty() && sim.d(1).contacts().is_empty());
    // ... and doesn't block the next touch.
    sim.touch_and_confirm(0, 1);
}

/// 🔒 While emoji are compared, another touch is refused, and a third
/// phone's handshake messages are refused.
#[test]
fn nobody_else_can_step_in_while_emoji_are_compared() {
    let sim = Sim::new(3);
    let (v0, _) = sim.touch(0, 1);
    let now = sim.now();
    assert!(sim.d(0).node().touch_offer(now).is_err());
    // Phone 2 touches phone 0 anyway (it got an old touch of 0 somehow).
    let t2 = sim.d(2).node().touch_offer(now).unwrap();
    assert!(block_on(sim.d(0).touched(&t2)).is_err());
    assert_eq!(sim.d(0).node().meeting(now).unwrap(), v0);
    // A made-up sealed message from phone 2's endpoint is refused.
    let fake = firl_meet::to_frame(&firl_meet::Msg::Sealed {
        session: [0; 32],
        nonce: 0,
        bytes: vec![0; 40],
    });
    let answer = sim
        .d(0)
        .answer(sim.phones[2].endpoint, firl_meet::CALLING, &fake)
        .unwrap();
    assert_eq!(
        firl_meet::from_frame(&answer),
        Some(firl_meet::Msg::Refused)
    );
    sim.d(0).node().cancel_meeting();
    sim.d(1).node().cancel_meeting();
}

/// 🔒 Someone who only knows a phone's endpoint (a contact, say) can't use
/// its touch: a Hello without the touch's commitment is refused, and the
/// touch still works for the person who was touched.
#[test]
fn a_hello_without_the_touch_is_refused() {
    let sim = Sim::new(3);
    let now = sim.now();
    let t0 = sim.d(0).node().touch_offer(now).unwrap();
    let stranger_touch = sim.d(2).node().touch_offer(now).unwrap();
    let hello = firl_meet::to_frame(&firl_meet::Msg::Hello {
        touch: firl_meet::Touch::from_bytes(&stranger_touch).unwrap(),
        to: None,
    });
    let answer = sim
        .d(0)
        .answer(sim.phones[2].endpoint, firl_meet::CALLING, &hello)
        .unwrap();
    assert_eq!(
        firl_meet::from_frame(&answer),
        Some(firl_meet::Msg::Refused)
    );
    // Phone 1 touches phone 0 now: it still works.
    let t1 = sim.d(1).node().touch_offer(now).unwrap();
    let a = block_on(sim.d(0).touched(&t1)).unwrap();
    let b = block_on(sim.d(1).touched(&t0)).unwrap();
    assert!(a.is_some() || b.is_some());
    assert!(sim.d(0).node().meeting(now).is_some());
}

/// 🔒 ADR 0060: each phone checks the other's card with the attestation
/// check it was given, and its own card carries its identity's proof.
#[test]
fn a_meeting_asks_for_the_attestation_each_phone_was_given() {
    let attested = Identity::attested(Arc::new(SoftwareSigner::generate()), b"proof-0".to_vec());
    let plain = Identity::new(Arc::new(SoftwareSigner::generate()));
    let sim = Sim::with(vec![attested, plain]);
    let id0 = sim.id(0);
    let only_phone_0 = move |k: &PublicKey, p: &[u8]| *k == id0 && p == b"proof-0";
    sim.d(1)
        .node()
        .set_attestation(firl_meet::Attestation::with(only_phone_0));
    // Phone 0 asks for a proof; phone 1 has none: they can't meet.
    sim.d(0)
        .node()
        .set_attestation(firl_meet::Attestation::with(|_, p| !p.is_empty()));
    let now = sim.now();
    let t0 = sim.d(0).node().touch_offer(now).unwrap();
    let t1 = sim.d(1).node().touch_offer(now).unwrap();
    let _ = block_on(sim.d(0).touched(&t1));
    let _ = block_on(sim.d(1).touched(&t0));
    let _ = block_on(sim.d(0).confirm_meeting());
    let _ = block_on(sim.d(1).confirm_meeting());
    sim.settle();
    assert!(sim.d(0).contacts().is_empty() && sim.d(1).contacts().is_empty());
    // Phone 0 accepts any card now; phone 1 still asks for phone 0's proof,
    // which phone 0's card carries.
    sim.later(firl_meet::CONFIRM_LIFETIME_SECS + 1);
    sim.d(0)
        .node()
        .set_attestation(firl_meet::Attestation::with(|_, _| true));
    sim.touch_and_confirm(0, 1);
    assert!(sim.d(1).node().contact(id0).is_some());
}

/// A hardware key whose unlock window can run out (ADR 0060).
struct Lockable {
    key: SoftwareSigner,
    locked: std::sync::atomic::AtomicBool,
}

impl firl_ports::DeviceSigner for Lockable {
    fn public_key(&self) -> PublicKey {
        self.key.public_key()
    }

    fn sign(&self, msg: &[u8]) -> Result<firl_types::Signature, firl_ports::SignError> {
        if self.locked.load(Ordering::SeqCst) {
            return Err(firl_ports::SignError::NeedsAuth);
        }
        self.key.sign(msg)
    }
}

/// ADR 0060: when the hardware key needs the owner to unlock, confirming a
/// meeting says so and works after unlocking; a message written meanwhile
/// waits, and goes once the phone is unlocked.
#[test]
fn a_locked_key_delays_signing_and_loses_nothing() {
    use firl_ports::DeviceSigner;
    let key = Arc::new(Lockable {
        key: SoftwareSigner::generate(),
        locked: false.into(),
    });
    let plain = Identity::new(Arc::new(SoftwareSigner::generate()));
    let sim = Sim::with(vec![Identity::new(key.clone()), plain]);
    assert_eq!(sim.id(0), key.public_key());
    sim.touch(0, 1);
    key.locked.store(true, Ordering::SeqCst);
    let e = block_on(sim.d(0).confirm_meeting()).unwrap_err();
    assert!(e.to_string().contains("unlock the phone"), "{e}");
    key.locked.store(false, Ordering::SeqCst);
    assert!(block_on(sim.d(0).confirm_meeting()).unwrap().is_none());
    assert!(block_on(sim.d(1).confirm_meeting()).unwrap().is_some());
    let g = block_on(sim.d(0).create_group("locked", &[sim.id(1)])).unwrap();
    sim.settle();
    key.locked.store(true, Ordering::SeqCst);
    sim.d(0).queue(g, "written while locked").unwrap();
    block_on(sim.d(0).send_queued());
    sim.settle();
    assert!(sim.texts(1, g).is_empty());
    assert_eq!(sim.d(0).node().unsent(g).len(), 1);
    key.locked.store(false, Ordering::SeqCst);
    sim.later(3600);
    block_on(sim.d(0).send_queued());
    sim.settle();
    assert_eq!(sim.texts(1, g), vec!["written while locked"]);
}

/// Meeting someone again by touch makes a new MetCert; nothing else changes.
#[test]
fn meeting_again_by_touch() {
    let sim = Sim::new(2);
    sim.touch_and_confirm(0, 1);
    let first = sim
        .d(0)
        .node()
        .contact(sim.id(1))
        .unwrap()
        .cert
        .body
        .clone();
    sim.later(10);
    sim.touch_and_confirm(1, 0);
    let again = sim
        .d(0)
        .node()
        .contact(sim.id(1))
        .unwrap()
        .cert
        .body
        .clone();
    assert_ne!(first.nonce_a, again.nonce_a);
    assert_eq!(sim.d(0).contacts().len(), 1);
}

/// Meeting by touch survives a restart afterwards like any meeting.
#[test]
fn a_contact_met_by_touch_survives_a_restart() {
    let mut sim = Sim::new(2);
    sim.touch_and_confirm(0, 1);
    sim.settle();
    sim.restart(0);
    sim.restart(1);
    let g = block_on(sim.d(1).create_group("later", &[sim.id(0)])).unwrap();
    block_on(sim.d(1).send(g, "still here")).unwrap();
    sim.settle();
    assert_eq!(sim.texts(0, g), vec!["still here"]);
}

/// The screen hears when emoji are to be shown, when the other confirmed
/// (the meeting is done) and when the other cancelled; once each.
#[test]
fn the_watcher_reports_meetings_by_touch() {
    use firl_node::watch::{Event, Watcher};
    let sim = Sim::new(2);
    let mut w = [0, 1].map(|i| Watcher::new(&mut sim.d(i).node()));
    sim.touch(0, 1);
    for (i, w) in w.iter_mut().enumerate() {
        assert_eq!(w.changes(&mut sim.d(i).node()), vec![Event::MeetingChanged]);
        assert!(w.changes(&mut sim.d(i).node()).is_empty(), "once");
    }
    block_on(sim.d(0).confirm_meeting()).unwrap();
    assert!(
        w[1].changes(&mut sim.d(1).node()).is_empty(),
        "their confirming isn't news yet"
    );
    block_on(sim.d(1).confirm_meeting()).unwrap();
    let news = w[0].changes(&mut sim.d(0).node());
    assert!(
        news.contains(&Event::MeetingChanged) && news.contains(&Event::ContactAdded(sim.id(1)))
    );
    sim.touch(0, 1);
    let _ = w[1].changes(&mut sim.d(1).node());
    block_on(sim.d(0).cancel_meeting());
    assert_eq!(
        w[1].changes(&mut sim.d(1).node()),
        vec![Event::MeetingChanged]
    );
}
// ---------- waking phones out of reach (roadmap 2.4, ADR 0046) ----------

/// A wake-up server in the test: it opens tokens with its key, like the
/// real one, and "pushes" by remembering the address.
struct FakeWakeServer {
    key: firl_wake::ServerSecretKey,
    pushed: Mutex<Vec<firl_wake::PushAddress>>,
    gone: std::sync::atomic::AtomicBool,
}

impl FakeWakeServer {
    fn new() -> Arc<FakeWakeServer> {
        Arc::new(FakeWakeServer {
            key: firl_wake::ServerSecretKey::generate(),
            pushed: Mutex::new(Vec::new()),
            gone: false.into(),
        })
    }

    fn pushed(&self) -> Vec<firl_wake::PushAddress> {
        self.pushed.lock().unwrap().clone()
    }
}

impl firl_ports::WakeSender for FakeWakeServer {
    fn wake<'a>(&'a self, sealed: &'a [u8]) -> BoxFuture<'a, Result<(), firl_ports::WakeError>> {
        let r = match firl_wake::open(sealed, std::slice::from_ref(&self.key)) {
            Err(_) => Err(firl_ports::WakeError::Refused),
            Ok(_) if self.gone.load(Ordering::SeqCst) => Err(firl_ports::WakeError::Gone),
            Ok(address) => {
                self.pushed.lock().unwrap().push(address);
                Ok(())
            }
        };
        Box::pin(async move { r })
    }
}

fn push_of(i: usize) -> firl_wake::PushAddress {
    firl_wake::PushAddress::UnifiedPush(format!("https://ntfy.test/up-phone-{i}?up=1"))
}

/// Phone `j` sets its push address and hands its sealed token to `i` (by
/// hand until tokens travel over Olm, K100); `i` wakes through `server`.
fn hand_token(sim: &Sim, server: &Arc<FakeWakeServer>, i: usize, j: usize) {
    sim.d(j)
        .node()
        .set_push(push_of(j), server.key.public())
        .unwrap();
    let token = sim.d(j).node().wake_token_for(sim.id(i)).unwrap();
    sim.d(i).node().accept_wake_token(sim.id(j), token).unwrap();
    sim.d(i).set_waker(server.clone());
}

#[test]
fn a_phone_out_of_reach_is_woken_and_fetches_the_message() {
    let (sim, g) = quiet_pair();
    let server = FakeWakeServer::new();
    hand_token(&sim, &server, 0, 1);
    sim.set_online(1, false);
    block_on(sim.d(0).send(g, "wake up")).unwrap();
    assert_eq!(
        server.pushed(),
        vec![push_of(1)],
        "the server opened phone 1's address"
    );
    // The push wakes phone 1's app, which catches up; phone 0 hands over
    // the message's key as for anyone back in reach.
    sim.set_online(1, true);
    block_on(sim.d(1).catch_up());
    assert_eq!(
        sim.texts(1, g).len(),
        1,
        "fetched without being poked again"
    );
    sim.settle();
    assert_eq!(sim.texts(1, g), vec!["wake up"]);
}

#[test]
fn a_phone_in_reach_is_not_woken() {
    let (sim, g) = quiet_pair();
    let server = FakeWakeServer::new();
    hand_token(&sim, &server, 0, 1);
    block_on(sim.d(0).send(g, "you're here")).unwrap();
    assert!(server.pushed().is_empty());
}

#[test]
fn a_phone_is_woken_at_most_once_a_minute_and_only_with_a_token() {
    let (sim, g) = quiet_pair();
    let server = FakeWakeServer::new();
    sim.d(0).set_waker(server.clone());
    sim.set_online(1, false);
    block_on(sim.d(0).send(g, "no token yet")).unwrap();
    assert!(server.pushed().is_empty(), "no token, no wake-up");

    hand_token(&sim, &server, 0, 1);
    block_on(sim.d(0).send(g, "one")).unwrap();
    block_on(sim.d(0).send(g, "two")).unwrap();
    sim.later(30);
    block_on(sim.d(0).send(g, "three")).unwrap();
    assert_eq!(server.pushed().len(), 1, "one wake-up fetches them all");
    sim.later(31);
    block_on(sim.d(0).send(g, "four")).unwrap();
    assert_eq!(server.pushed().len(), 2);
}

#[test]
fn queued_messages_wake_too_but_retries_and_restarts_dont() {
    let (mut sim, g) = quiet_pair();
    let server = FakeWakeServer::new();
    hand_token(&sim, &server, 0, 1);
    sim.set_online(1, false);
    sim.d(0).queue(g, "written while you slept").unwrap();
    block_on(sim.d(0).send_queued());
    assert_eq!(server.pushed().len(), 1);
    // Retrying the poke later, and a restart that pokes everyone, wake nobody.
    sim.later(120);
    sim.settle();
    sim.restart(0);
    sim.d(0).set_waker(server.clone());
    sim.later(120);
    sim.settle();
    assert_eq!(server.pushed().len(), 1);
}

#[test]
fn a_gone_address_drops_the_token() {
    let (sim, g) = quiet_pair();
    let server = FakeWakeServer::new();
    hand_token(&sim, &server, 0, 1);
    server.gone.store(true, Ordering::SeqCst);
    sim.set_online(1, false);
    block_on(sim.d(0).send(g, "anyone?")).unwrap();
    assert!(sim.d(0).node().wake_token_of(sim.id(1)).is_none());
}

#[test]
fn push_settings_and_contacts_tokens_survive_a_restart() {
    let (mut sim, _g) = quiet_pair();
    let server = FakeWakeServer::new();
    hand_token(&sim, &server, 0, 1);
    let held = sim.d(0).node().wake_token_of(sim.id(1)).unwrap().to_vec();
    sim.restart(0);
    sim.restart(1);
    assert_eq!(sim.d(0).node().wake_token_of(sim.id(1)), Some(&held[..]));
    let push = sim.d(1).node().push().cloned().unwrap();
    assert_eq!(push, (push_of(1), server.key.public()));
    sim.d(1).node().clear_push().unwrap();
    sim.restart(1);
    assert!(sim.d(1).node().push().is_none());
    assert!(sim.d(1).node().wake_token_for(sim.id(0)).is_none());
}

/// 🔒 Each contact gets its own sealing, can't read it, and only contacts'
/// tokens are kept.
#[test]
fn tokens_are_sealed_per_contact_and_only_contacts_tokens_are_kept() {
    let (sim, _g) = group_of_three();
    let server = FakeWakeServer::new();
    hand_token(&sim, &server, 0, 1);
    let for_0 = sim.d(1).node().wake_token_for(sim.id(0)).unwrap();
    let for_2 = sim.d(1).node().wake_token_for(sim.id(2)).unwrap();
    assert_ne!(
        for_0, for_2,
        "two contacts can't tell they hold the same phone's token"
    );
    let address = b"up-phone-1";
    assert!(!for_0.windows(address.len()).any(|w| w == address));
    let stranger = Identity::new(Arc::new(SoftwareSigner::generate())).id();
    assert!(sim.d(1).node().wake_token_for(stranger).is_none());
    assert_eq!(
        sim.d(0).node().accept_wake_token(stranger, for_0.clone()),
        Err(firl_node::NodeError::NotAContact)
    );
    assert_eq!(
        sim.d(0)
            .node()
            .accept_wake_token(sim.id(2), b"not a token".to_vec()),
        Err(firl_node::NodeError::BadToken)
    );
    assert_eq!(
        sim.d(1).node().set_push(
            firl_wake::PushAddress::UnifiedPush("ftp://x".into()),
            server.key.public()
        ),
        Err(firl_node::NodeError::BadToken)
    );
}

#[test]
fn a_removed_contact_is_never_woken() {
    let (sim, _g) = quiet_pair();
    let server = FakeWakeServer::new();
    hand_token(&sim, &server, 0, 1);
    sim.d(0).unfriend(sim.id(1)).unwrap();
    assert!(sim.d(0).node().wake_token_of(sim.id(1)).is_none());
    assert!(!block_on(sim.d(0).wake(sim.id(1))));
    assert!(server.pushed().is_empty());
}

// ---------- chats waiting for closed phones (ADR 0064) ----------

/// Three who all met; the two others' apps are closed.
fn trio_with_the_others_closed() -> Sim {
    let sim = Sim::new(3);
    sim.meet(0, 1);
    sim.meet(0, 2);
    sim.meet(1, 2);
    sim.settle();
    sim.set_online(1, false);
    sim.set_online(2, false);
    sim
}

fn waiting(sim: &Sim, i: usize) -> Vec<(u64, Option<WaitProblem>)> {
    sim.d(i)
        .node()
        .waiting_chats()
        .map(|w| (w.n, w.problem))
        .collect()
}

/// The user's report (2026-12-16): a chat could only be made while the
/// others' apps were open. It now waits and is made once one opens.
#[test]
fn a_chat_with_closed_phones_waits_and_is_made_when_one_opens() {
    use firl_node::driver::Created;
    let sim = trio_with_the_others_closed();
    let (b, c) = (sim.id(1), sim.id(2));
    let made = block_on(sim.d(0).create_chat("trio", &[b, c])).unwrap();
    let Created::Waiting(n) = made else {
        panic!("made without anyone to show Bob and Carol met: {made:?}")
    };
    assert_eq!(waiting(&sim, 0), vec![(n, None)]);
    sim.later(600);
    sim.settle();
    assert_eq!(waiting(&sim, 0), vec![(n, None)], "still nobody to ask");

    sim.set_online(2, true);
    sim.later(600);
    sim.settle();
    assert!(waiting(&sim, 0).is_empty(), "made");
    let g = sim
        .d(0)
        .node()
        .made_from_waiting(n)
        .expect("made as a group");
    assert!(sim.d(2).node().group(g).is_some(), "Carol has it");
    block_on(sim.d(0).send(g, "here at last")).unwrap();
    sim.set_online(1, true);
    sim.later(60);
    sim.settle();
    assert_eq!(
        sim.texts(1, g),
        vec!["here at last"],
        "Bob too, once his opens"
    );
}

/// Killed while waiting: the chat is still made after a restart.
#[test]
fn a_waiting_chat_survives_a_restart() {
    let mut sim = trio_with_the_others_closed();
    let (b, c) = (sim.id(1), sim.id(2));
    block_on(sim.d(0).create_chat("", &[b, c])).unwrap();
    sim.restart(0);
    assert_eq!(waiting(&sim, 0).len(), 1);
    sim.set_online(1, true);
    sim.settle();
    assert!(waiting(&sim, 0).is_empty());
    assert_eq!(sim.d(1).node().groups().count(), 1);
}

/// The background catch-up (every 15 minutes with the app closed) tries
/// every waiting chat, whenever it was last tried.
#[test]
fn the_background_catch_up_tries_waiting_chats() {
    let sim = trio_with_the_others_closed();
    let (b, c) = (sim.id(1), sim.id(2));
    block_on(sim.d(0).create_chat("trio", &[b, c])).unwrap();
    sim.set_online(1, true);
    block_on(sim.d(0).catch_up()); // the clock stands still: no retry is due
    assert!(waiting(&sim, 0).is_empty());
}

/// 🔒 Waiting doesn't get round the all-pairs rule: once a phone answers
/// that two never met, the chat isn't made, and says why.
#[test]
fn a_waiting_chat_of_people_who_never_met_is_refused_once_one_answers() {
    let sim = Sim::new(3);
    sim.meet(0, 1);
    sim.meet(0, 2);
    sim.settle();
    sim.set_online(1, false);
    sim.set_online(2, false);
    let (b, c) = (sim.id(1), sim.id(2));
    block_on(sim.d(0).create_chat("strangers", &[b, c])).unwrap();
    sim.set_online(1, true);
    sim.later(600);
    sim.settle();
    let w = waiting(&sim, 0);
    assert_eq!(w.len(), 1);
    assert!(matches!(w[0].1, Some(WaitProblem::NotMet(..))), "{w:?}");
    assert_eq!(sim.d(0).node().groups().count(), 0, "no chat");
    assert_eq!(sim.d(1).node().groups().count(), 0);
}

/// The owner can give up on a waiting chat; it isn't made later.
#[test]
fn a_waiting_chat_can_be_cancelled() {
    let sim = trio_with_the_others_closed();
    let (b, c) = (sim.id(1), sim.id(2));
    let Ok(firl_node::driver::Created::Waiting(n)) =
        block_on(sim.d(0).create_chat("trio", &[b, c]))
    else {
        panic!("not waiting")
    };
    sim.d(0).node().cancel_waiting_chat(n).unwrap();
    sim.set_online(1, true);
    sim.later(600);
    sim.settle();
    assert_eq!(sim.d(0).node().groups().count(), 0);
}

/// With everyone in reach, nothing changes: the chat is made at once.
#[test]
fn a_chat_with_everyone_in_reach_is_made_at_once() {
    let sim = Sim::new(3);
    sim.meet(0, 1);
    sim.meet(0, 2);
    sim.meet(1, 2);
    sim.settle();
    let made = block_on(sim.d(0).create_chat("trio", &[sim.id(1), sim.id(2)])).unwrap();
    assert!(matches!(made, firl_node::driver::Created::Made(_)));
    assert!(waiting(&sim, 0).is_empty());
}

// ---------- K63: how long a message or a chat name can be ----------

/// K63: any length was kept, but a frame holds at most 1 MiB: a huge
/// message would be kept and never travel. Longer than the limit is
/// refused at once, and nothing is kept.
#[test]
fn a_message_longer_than_the_limit_is_refused_k63() {
    use firl_node::MAX_MESSAGE_CHARS;
    let (sim, g) = group_of_three();
    let longest = "é".repeat(MAX_MESSAGE_CHARS);
    sim.d(0).queue(g, &longest).unwrap();
    let too_long = "a".repeat(MAX_MESSAGE_CHARS + 1);
    assert_eq!(
        sim.d(0).queue(g, &too_long),
        Err(firl_node::NodeError::TooLong)
    );
    assert_eq!(
        block_on(sim.d(0).send(g, &too_long)),
        Err(firl_node::NodeError::TooLong)
    );
    assert_eq!(
        sim.d(0).node().unsent(g).len(),
        1,
        "only the longest that fits"
    );
    sim.settle();
    assert_eq!(sim.texts(1, g), vec![longest], "and it travels");
}

/// The user (2026-12-18): a message is at most 150 words. The most words
/// are kept and travel; one more is refused, however the words are spaced.
#[test]
fn a_message_with_more_than_150_words_is_refused() {
    use firl_node::{MAX_MESSAGE_CHARS, MAX_MESSAGE_WORDS};
    assert_eq!(MAX_MESSAGE_WORDS, 150);
    let (sim, g) = group_of_three();
    let most = vec!["hi"; MAX_MESSAGE_WORDS].join(" ");
    sim.d(0).queue(g, &most).unwrap();
    for gap in [" ", "\n", "\t", "\u{a0}"] {
        let one_more = vec!["hi"; MAX_MESSAGE_WORDS + 1].join(gap);
        assert!(one_more.chars().count() <= MAX_MESSAGE_CHARS);
        assert_eq!(
            sim.d(0).queue(g, &one_more),
            Err(firl_node::NodeError::TooLong),
            "{gap:?}"
        );
    }
    let spaced = format!("  {most}  \n");
    sim.d(0).queue(g, &spaced).unwrap();
    assert_eq!(sim.d(0).node().unsent(g).len(), 2, "only the two that fit");
    sim.settle();
    assert_eq!(sim.texts(1, g), vec![most, spaced], "and they travel");
}

/// A chat's name is one visible line of at most `MAX_NAME_CHARS`, like a
/// contact's name.
#[test]
fn a_chat_name_is_kept_short_and_on_one_line_k63() {
    let sim = Sim::new(2);
    sim.meet(0, 1);
    sim.settle();
    let long = format!("Allot\u{202E}ment\n{}", "x".repeat(100));
    let g = block_on(sim.d(0).create_group(&long, &[sim.id(1)])).unwrap();
    let name = sim
        .d(0)
        .node()
        .group(g)
        .unwrap()
        .name()
        .unwrap()
        .to_string();
    assert_eq!(name.chars().count(), firl_node::MAX_NAME_CHARS);
    assert!(name.starts_with("Allotment x"), "{name}");
}

// ---------- K120: a phone whose clock is far behind ----------

/// K120: a phone whose clock is behind holds back everyone's new messages
/// as "from the future", and nothing said why. It now notices, once two
/// people's messages are held (one person's clock alone proves nothing).
#[test]
fn a_clock_far_behind_is_noticed_k120() {
    let (sim, g) = group_of_three();
    let ahead = sim.now() + 3600;
    sim.d(1).node().send(g, "from the future", ahead).unwrap();
    block_on(sim.d(0).catch_up());
    let behind = |sim: &Sim| sim.d(0).node().clock_behind(sim.now());
    assert_eq!(behind(&sim), None, "one member's clock alone says nothing");
    sim.d(2).node().send(g, "me too", ahead + 60).unwrap();
    block_on(sim.d(0).catch_up());
    let by = behind(&sim).expect("noticed");
    assert!((3590..=3610).contains(&by), "{by}");
    assert_eq!(
        sim.d(1).node().clock_behind(sim.now()),
        None,
        "theirs is fine"
    );
    sim.later(3700); // the clock is put right
    assert_eq!(behind(&sim), None);
}

// ---------- Three Amigos: choosing recovery friends (ADR 0063) ----------

/// Five who all met; 0 is in a group with 1 and 2.
fn five_who_met() -> (Sim, GroupId) {
    let sim = Sim::new(5);
    for a in 0..5 {
        for b in a + 1..5 {
            sim.meet(a, b);
        }
    }
    let g = block_on(sim.d(0).create_group("friends", &[sim.id(1), sim.id(2)])).unwrap();
    sim.settle();
    (sim, g)
}

#[test]
fn chosen_friends_reach_the_groups_and_every_contact() {
    let (sim, g) = five_who_met();
    let friends = [sim.id(2), sim.id(3), sim.id(4)];
    block_on(sim.d(0).choose_recovery_friends(&friends, None)).unwrap();
    sim.settle();
    let mut sorted = friends.to_vec();
    sorted.sort();
    assert_eq!(sim.d(0).node().recovery_friends(), sorted);
    let now = sim.now();
    for i in 1..5 {
        let cert = sim.d(i).node().contact_recovery_at(sim.id(0), now).cloned();
        assert_eq!(
            cert.map(|c| c.body.friends),
            Some(sorted.clone()),
            "phone {i}"
        );
    }
    assert!(sim.d(0).node().recovery_cert_owed().is_empty());
    // In the group it counts 48 hours after it was posted.
    let me = sim.id(0);
    let in_group = |t| {
        sim.d(1)
            .node()
            .group(g)
            .unwrap()
            .recovery_cert_at(me, t)
            .map(|c| c.body.friends.clone())
    };
    assert_eq!(in_group(now), None);
    assert_eq!(in_group(now + 48 * 3600 + 60), Some(sorted));
}

#[test]
fn friends_must_be_three_people_met() {
    let (sim, _) = five_who_met();
    let stranger = firl_node::Identity::new(Arc::new(SoftwareSigner::generate())).id();
    let two = [sim.id(1), sim.id(2)];
    assert!(block_on(sim.d(0).choose_recovery_friends(&two, None)).is_err());
    let with_stranger = [sim.id(1), sim.id(2), stranger];
    assert!(block_on(sim.d(0).choose_recovery_friends(&with_stranger, None)).is_err());
    let with_me = [sim.id(1), sim.id(2), sim.id(0)];
    assert!(block_on(sim.d(0).choose_recovery_friends(&with_me, None)).is_err());
    assert!(sim.d(0).node().recovery_friends().is_empty());
}

/// 🔒 A contact that had a cert counts a changed list only 48 hours after
/// it arrived, also across a restart.
#[test]
fn a_changed_list_counts_for_contacts_after_48_hours() {
    let (mut sim, _) = five_who_met();
    block_on(
        sim.d(0)
            .choose_recovery_friends(&[sim.id(1), sim.id(2), sim.id(3)], None),
    )
    .unwrap();
    sim.settle();
    sim.later(60);
    block_on(
        sim.d(0)
            .choose_recovery_friends(&[sim.id(2), sim.id(3), sim.id(4)], None),
    )
    .unwrap();
    sim.settle();
    let friends_seen_by_4 = |sim: &Sim, t: u64| {
        let node = sim.d(4).node();
        node.contact_recovery_at(sim.id(0), t)
            .unwrap()
            .body
            .friends
            .contains(&sim.id(1))
    };
    let now = sim.now();
    assert!(friends_seen_by_4(&sim, now), "the old list still counts");
    sim.restart(4);
    assert!(friends_seen_by_4(&sim, now + 48 * 3600 - 1));
    assert!(
        !friends_seen_by_4(&sim, now + 48 * 3600),
        "then the new one"
    );
}

/// A contact out of reach gets the cert at the next catch-up.
#[test]
fn a_contact_away_gets_the_cert_later() {
    let (sim, _) = five_who_met();
    sim.set_online(4, false);
    block_on(
        sim.d(0)
            .choose_recovery_friends(&[sim.id(1), sim.id(2), sim.id(3)], None),
    )
    .unwrap();
    assert_eq!(sim.d(0).node().recovery_cert_owed(), vec![sim.id(4)]);
    sim.set_online(4, true);
    block_on(sim.d(0).catch_up());
    assert!(sim.d(0).node().recovery_cert_owed().is_empty());
    assert!(sim
        .d(4)
        .node()
        .contact_recovery_at(sim.id(0), sim.now())
        .is_some());
}

// Friend mailboxes (ADR 0043 §8): Carol holds mail for her friends Alice and Bob.

/// `who` asks `holder` to hold their mail, and the owner says yes.
fn agree(sim: &Sim, who: usize, holder: usize) {
    sim.d(who).node().ask_to_hold(sim.id(holder)).unwrap();
    sim.settle();
    let asked: Vec<_> = sim.d(holder).node().hold_requests().copied().collect();
    assert_eq!(asked, [sim.id(who)], "the owner is asked");
    sim.d(holder).node().answer_hold(sim.id(who), true).unwrap();
    sim.settle();
    assert!(sim.d(holder).node().holds_mail_for(sim.id(who)));
}

/// The key `holder` gave with its yes, as someone it holds mail for knows it.
fn holder_key(sim: &Sim, holder: usize) -> MailboxPublicKey {
    let id = sim.id(holder);
    let given = sim
        .phones
        .iter()
        .find_map(|p| match p.driver.node().helper(id) {
            Some(Helper::Yes { key, .. }) => Some(key),
            _ => None,
        });
    MailboxPublicKey::from_bytes(given.expect("holds for someone")).unwrap()
}

/// A deposit of `letter` for `slot`, sealed to `holder`.
fn deposit_for(sim: &Sim, holder: usize, slot: usize, letter: &[u8]) -> Packet {
    let slot = sim.id(slot);
    let deposit = seal_deposit(holder_key(sim, holder), slot.as_bytes(), &[5; 32], letter).unwrap();
    Packet::MailboxDeposit { deposit }
}

fn refused(answer: Option<Packet>) -> bool {
    matches!(answer, Some(Packet::Refused))
}

fn acked(answer: Option<Packet>) -> bool {
    matches!(answer, Some(Packet::Ack))
}

/// Time passes, and everyone does their background work.
fn half_minutes(sim: &Sim, n: usize) {
    for _ in 0..n {
        sim.later(31);
        sim.settle();
    }
}

/// Alice (0) and Bob (1) chat. Carol (2) holds Bob's mail and knows both.
/// Dan (3) knows Alice and Carol, and just chatted with Alice.
fn bob_has_a_mailbox() -> (Sim, GroupId) {
    bob_has_a_mailbox_in(Sim::new(4))
}

fn bob_has_a_mailbox_in(sim: Sim) -> (Sim, GroupId) {
    for (i, j) in [(0, 1), (1, 2), (0, 2), (0, 3), (2, 3)] {
        sim.meet(i, j);
    }
    let g = block_on(sim.d(0).create_group("two", &[sim.id(1)])).unwrap();
    let other = block_on(sim.d(0).create_group("dan", &[sim.id(3)])).unwrap();
    agree(&sim, 1, 2);
    block_on(sim.d(0).send(other, "hi Dan")).unwrap();
    sim.settle();
    (sim, g)
}

/// Did phone `i` ask phone `j` anything since the calls were last cleared?
fn called(sim: &Sim, i: usize, j: usize) -> bool {
    let pair = (sim.phones[i].endpoint, sim.phones[j].endpoint);
    sim.net.world.lock().unwrap().calls.contains(&pair)
}

fn last_seq(sim: &Sim, i: usize, g: GroupId) -> u64 {
    let node = sim.d(i).node();
    node.group(g).unwrap().last_seq(node.id())
}

/// The point of it all: Alice and Bob are never online together, and Bob
/// reads her message. 🔒 Carol only ever hears from Dan about it.
#[test]
fn a_message_reaches_someone_who_is_never_online_with_the_sender() {
    let (mut sim, g) = bob_has_a_mailbox();
    let (alice, bob, carol, dan) = (0, 1, 2, 3);
    sim.set_online(bob, false);
    sim.net.world.lock().unwrap().calls.clear();
    block_on(sim.d(alice).send(g, "see you at 8")).unwrap();
    half_minutes(&sim, 2);
    assert!(called(&sim, alice, dan) && called(&sim, dan, carol));
    assert!(!called(&sim, alice, carol), "Carol sees only Dan");
    let seq = last_seq(&sim, alice, g);
    let waits_for = |sim: &Sim| {
        let now = sim.now();
        sim.d(alice).node().with_a_friend(g, seq, now)
    };
    assert_eq!(waits_for(&sim), [sim.id(bob)].into());

    // Everyone's app restarts; nothing is lost.
    for i in [alice, bob, carol] {
        sim.restart(i);
    }
    assert_eq!(waits_for(&sim), [sim.id(bob)].into());
    sim.set_online(alice, false);
    sim.set_online(bob, true);
    block_on(sim.d(bob).catch_up());
    assert_eq!(sim.texts(bob, g), ["see you at 8"]);

    // Bob's phone says so when it can: nothing waits with a friend then.
    sim.set_online(alice, true);
    half_minutes(&sim, 3);
    assert!(waits_for(&sim).is_empty());
    assert_eq!(sim.texts(bob, g), ["see you at 8"], "shown once");
}

/// Every phone lies locked in a pocket, where its identity key signs nothing
/// (ADR 0060): the mail is still passed on, kept and handed over.
#[test]
fn locked_phones_still_pass_on_and_hold_mail() {
    let locks: Vec<_> = (0..4)
        .map(|_| {
            Arc::new(Lockable {
                key: SoftwareSigner::generate(),
                locked: false.into(),
            })
        })
        .collect();
    let ids = locks.iter().map(|l| Identity::new(l.clone())).collect();
    let (sim, g) = bob_has_a_mailbox_in(Sim::with(ids));
    sim.set_online(1, false);
    block_on(sim.d(0).send(g, "good night")).unwrap();
    for l in &locks {
        l.locked.store(true, Ordering::SeqCst);
    }
    half_minutes(&sim, 3);
    let (now, seq) = (sim.now(), last_seq(&sim, 0, g));
    assert_eq!(sim.d(0).node().with_a_friend(g, seq, now).len(), 1);
    sim.set_online(0, false);
    sim.set_online(1, true);
    block_on(sim.d(1).catch_up());
    assert_eq!(sim.texts(1, g), ["good night"]);
}

/// Dev builds: every phone's monitor tells its part of the story, and what
/// is held and left; nothing in it when all is delivered.
#[test]
fn the_monitor_shows_how_mail_travels() {
    use firl_node::mail_log::Step;
    let (sim, g) = bob_has_a_mailbox();
    let [alice, bob, carol, dan] = [0, 1, 2, 3].map(|i| sim.id(i));
    let monitor = |i: usize| sim.d(i).node().mail_monitor(sim.now());
    let steps = |i| -> Vec<Step> { monitor(i).steps.into_iter().map(|(_, s)| s).collect() };
    sim.set_online(1, false);
    block_on(sim.d(0).send(g, "one")).unwrap();
    half_minutes(&sim, 3);

    let left = monitor(0).left[&bob];
    // The message, and the key share it is read with.
    let letters = left.letters;
    assert_eq!((letters, left.with_friends, left.expired), (2, 2, 0));
    let held = monitor(2).held[&bob];
    assert_eq!(held.letters, letters);
    let (to, holder) = (bob, carol);
    for step in [
        Step::Sealed { to, letters },
        Step::WithGoBetween { via: dan, holder },
        Step::Left { to, holder },
    ] {
        assert!(steps(0).contains(&step), "{step:?} in {:?}", steps(0));
    }
    let (from, kept) = (alice, true);
    assert!(steps(3).contains(&Step::TookToPass { from, holder }));
    assert!(steps(3).contains(&Step::Passed { from, holder, kept }));
    // 🔒 Carol's phone knows Dan handed it over, not that Alice wrote.
    let (owner, bytes) = (bob, 1024);
    assert!(steps(2).contains(&Step::Kept {
        owner,
        from: dan,
        bytes
    }));
    assert!(!format!("{:?}", steps(2)).contains(&format!("{alice:?}")));

    sim.set_online(1, true);
    block_on(sim.d(1).catch_up());
    assert!(steps(1).contains(&Step::Collected { holder, letters }));
    assert!(steps(2).contains(&Step::PickedUp { owner, letters }));
    assert!(monitor(2).held.is_empty());
}

/// Mail nobody fetches is deleted after 14 days, also when nothing else
/// happens on the holder's phone, and stays deleted.
#[test]
fn old_mail_is_deleted_without_anyone_asking() {
    let (mut sim, g) = bob_has_a_mailbox();
    sim.set_online(1, false);
    block_on(sim.d(0).send(g, "one")).unwrap();
    half_minutes(&sim, 3);
    assert_eq!(sim.d(2).node().mail_monitor(sim.now()).held.len(), 1);
    sim.set_online(0, false);
    sim.set_online(3, false);
    sim.later(15 * 24 * 3600);
    block_on(sim.d(2).retry());
    assert!(sim.d(2).node().mail_monitor(sim.now()).held.is_empty());
    sim.restart(2);
    assert!(sim.d(2).node().mail_monitor(sim.now()).held.is_empty());
}

/// Screens hear when someone asks, answers or stops, and when a message
/// gets to a friend; each once.
#[test]
fn the_watcher_reports_mail_changes() {
    use firl_node::watch::{Event, Watcher};
    let (sim, g) = bob_has_a_mailbox();
    let watch = |i: usize| Watcher::new(&mut sim.d(i).node());
    let (mut a, mut b, mut d) = (watch(0), watch(1), watch(3));
    let [bob, dan] = [1, 3].map(|i| sim.id(i));
    sim.meet(1, 3);
    b.changes(&mut sim.d(1).node());
    d.changes(&mut sim.d(3).node());
    sim.d(1).node().ask_to_hold(dan).unwrap();
    sim.settle();
    assert_eq!(b.changes(&mut sim.d(1).node()), [Event::MailChanged(dan)]);
    assert_eq!(d.changes(&mut sim.d(3).node()), [Event::MailChanged(bob)]);
    sim.d(3).node().answer_hold(bob, true).unwrap();
    sim.settle();
    assert_eq!(b.changes(&mut sim.d(1).node()), [Event::MailChanged(dan)]);
    assert_eq!(d.changes(&mut sim.d(3).node()), [Event::MailChanged(bob)]);
    assert!(b.changes(&mut sim.d(1).node()).is_empty(), "once");

    sim.set_online(1, false);
    block_on(sim.d(0).send(g, "one")).unwrap();
    a.changes(&mut sim.d(0).node());
    half_minutes(&sim, 3);
    let news = a.changes(&mut sim.d(0).node());
    assert!(news.contains(&Event::ChatChanged(g)), "{news:?}");
}

/// Nobody to pass it on: Alice asks Carol herself.
#[test]
fn without_a_go_between_the_holder_is_asked_directly() {
    let (sim, g) = bob_has_a_mailbox();
    sim.set_online(1, false);
    sim.set_online(3, false);
    block_on(sim.d(0).send(g, "hi")).unwrap();
    half_minutes(&sim, 5);
    sim.set_online(0, false);
    sim.set_online(1, true);
    block_on(sim.d(1).catch_up());
    assert_eq!(sim.texts(1, g), ["hi"]);
}

/// Dan says he'll pass it on and then is gone: after a while Alice takes
/// another way.
#[test]
fn a_go_between_that_goes_silent_is_replaced() {
    let (sim, g) = bob_has_a_mailbox();
    sim.set_online(1, false);
    let seen = Arc::new(Liar::default());
    sim.net
        .world
        .lock()
        .unwrap()
        .phones
        .insert(sim.phones[3].endpoint, seen.clone());
    block_on(sim.d(0).send(g, "my secret")).unwrap();
    for _ in 0..2 {
        sim.later(31);
        block_on(sim.d(0).retry());
    }
    let deposits = seen.deposits.lock().unwrap().clone();
    assert!(!deposits.is_empty(), "Dan was asked");
    let (now, seq) = (sim.now(), last_seq(&sim, 0, g));
    assert!(sim.d(0).node().with_a_friend(g, seq, now).is_empty());

    // 🔒 What Dan has shows neither Bob nor the text.
    for d in &deposits {
        assert!(!d.windows(33).any(|w| w == sim.id(1).as_bytes()));
        assert!(!d.windows(9).any(|w| w == b"my secret"));
    }
    // 🔒 Dan can't open the deposit, so a receipt he makes up doesn't count,
    // nor one from Carol, who wasn't asked to pass it on.
    let until = now + 1000;
    let forged = firl_node::mailbox::receipt(&[0; 32], &deposits[0], until);
    let hash = firl_node::mailbox::deposit_hash(&deposits[0]);
    for by in [2, 3] {
        let claim = Packet::MailboxPassed {
            deposit: hash,
            receipt: Some((until, forged)),
        };
        assert!(acked(sim.hand_over(by, 0, claim)));
        assert!(sim.d(0).node().with_a_friend(g, seq, now).is_empty());
    }

    half_minutes(&sim, 10);
    sim.set_online(0, false);
    sim.set_online(1, true);
    block_on(sim.d(1).catch_up());
    assert_eq!(sim.texts(1, g), ["my secret"]);
}

/// Says yes to everything, and does nothing.
#[derive(Default)]
struct Liar {
    deposits: Mutex<Vec<Vec<u8>>>,
}

impl Inbound for Liar {
    fn answer(&self, _: [u8; 32], _: &[u8], request: &[u8]) -> Option<Vec<u8>> {
        let request = from_frame::<PacketFrame>(request).ok()?.packet;
        if let Packet::MailboxPass { deposit, .. } = request {
            self.deposits.lock().unwrap().push(deposit);
        }
        Some(to_frame(&PacketFrame::new(Packet::Ack)))
    }
}

/// Bob has two holders and one is away: the other gets it. Back again, it
/// gets a copy too, and Bob sees the message once.
#[test]
fn a_second_holder_takes_over_and_two_copies_show_once() {
    let (sim, g) = bob_has_a_mailbox();
    sim.meet(1, 3);
    agree(&sim, 1, 3);
    sim.set_online(1, false);
    sim.set_online(2, false);
    block_on(sim.d(0).send(g, "one")).unwrap();
    half_minutes(&sim, 3);
    let seq = last_seq(&sim, 0, g);
    let waits = |sim: &Sim| sim.d(0).node().with_a_friend(g, seq, sim.now()).len();
    assert_eq!(waits(&sim), 1, "with Dan");
    sim.set_online(2, true);
    half_minutes(&sim, 6);
    sim.set_online(0, false);
    // Only Carol is there: she got a copy too.
    sim.set_online(3, false);
    sim.set_online(1, true);
    block_on(sim.d(1).catch_up());
    assert_eq!(sim.texts(1, g), ["one"]);
    sim.set_online(3, true);
    block_on(sim.d(1).catch_up());
    assert_eq!(sim.texts(1, g), ["one"]);
}

/// More messages than letters, and Bob comes back to Alice before he gets
/// to his mail: nothing is lost, locked or out of order.
#[test]
fn many_messages_and_a_direct_sync_first_lose_nothing() {
    let (sim, g) = bob_has_a_mailbox();
    sim.set_online(1, false);
    let texts: Vec<String> = (0..45).map(|i| format!("message {i}")).collect();
    for t in &texts {
        block_on(sim.d(0).send(g, t)).unwrap();
    }
    half_minutes(&sim, 5);
    sim.set_online(2, false);
    sim.set_online(1, true);
    block_on(sim.d(1).catch_up());
    half_minutes(&sim, 2);
    assert_eq!(sim.texts(1, g), texts);
    sim.set_online(2, true);
    half_minutes(&sim, 25);
    assert_eq!(sim.texts(1, g), texts);
}

/// 🔒 Nobody holds mail without having said yes, and no is no.
#[test]
fn mail_is_held_only_after_the_owner_said_yes() {
    let sim = Sim::new(4);
    for (i, j) in [(0, 1), (1, 2), (0, 2), (2, 3)] {
        sim.meet(i, j);
    }
    let (alice, bob, carol, dan) = (0, 1, 2, 3);
    // Carol holds Dan's mail, so her key is known; not Bob's.
    agree(&sim, dan, carol);
    let deposit = |sim: &Sim| {
        let d = deposit_for(sim, carol, bob, &[3; 1024]);
        sim.hand_over(alice, carol, d)
    };
    assert!(refused(deposit(&sim)), "never asked");
    sim.d(bob).node().ask_to_hold(sim.id(carol)).unwrap();
    sim.settle();
    assert!(refused(deposit(&sim)), "not answered");
    assert_eq!(sim.d(bob).node().helper(sim.id(carol)), Some(Helper::Asked));
    let answer = |yes| {
        let id = sim.id(bob);
        sim.d(carol).node().answer_hold(id, yes).unwrap();
        sim.settle();
    };
    answer(false);
    assert!(refused(deposit(&sim)), "declined");
    assert_eq!(sim.d(bob).node().helper(sim.id(carol)), Some(Helper::No));
    // A yes to nothing changes nothing.
    answer(true);
    assert!(refused(deposit(&sim)));

    // Bob may ask again. This time she says yes, and later stops.
    agree(&sim, bob, carol);
    assert!(matches!(deposit(&sim), Some(Packet::MailboxKept { .. })));
    let bobs = sim.id(bob);
    sim.d(carol).node().stop_holding(bobs).unwrap();
    sim.settle();
    let helper = sim.d(bob).node().helper(sim.id(carol));
    assert!(matches!(helper, Some(Helper::Ended { .. })));
    assert!(refused(deposit(&sim)), "stopped");
    // What she had taken is still his to pick up.
    let fetch = Packet::MailboxFetch { slot: sim.id(bob) };
    let mail = sim.hand_over(bob, carol, fetch);
    assert!(matches!(mail, Some(Packet::MailboxBlobs(b)) if b.len() == 1));
}

/// Settings: off as a whole tells everyone, declines new asks and passes
/// nothing on. It's remembered, like the limits.
#[test]
fn relaying_for_friends_can_be_turned_off() {
    let (mut sim, _) = bob_has_a_mailbox();
    let (alice, bob, carol, dan) = (0, 1, 2, 3);
    let limits = |sim: &Sim| {
        let l = sim.d(carol).node().mail_limits();
        (l.total_bytes(), l.per_friend_bytes(), l.max_blob())
    };
    let set = sim
        .d(carol)
        .node()
        .set_mail_limits(1 << 20, 1 << 18, 4096)
        .unwrap();
    set.unwrap();
    let small = |sim: &Sim| deposit_for(sim, carol, bob, &[3; 4096]);
    let large = deposit_for(&sim, carol, bob, &[3; 16 << 10]);
    assert!(refused(sim.hand_over(alice, carol, large)));
    let kept = sim.hand_over(alice, carol, small(&sim));
    assert!(matches!(kept, Some(Packet::MailboxKept { .. })));
    let late = small(&sim);

    sim.d(carol).node().set_relay_for_friends(false).unwrap();
    sim.settle();
    sim.restart(carol);
    assert_eq!(limits(&sim), (1 << 20, 1 << 18, 4096));
    assert!(!sim.d(carol).node().relays_for_friends());
    let helper = sim.d(bob).node().helper(sim.id(carol));
    assert!(matches!(helper, Some(Helper::Ended { .. })));
    assert!(refused(sim.hand_over(alice, carol, late)));
    let pass = Packet::MailboxPass {
        holder: sim.id(dan),
        deposit: vec![1; 2000],
    };
    assert!(refused(sim.hand_over(alice, carol, pass)));
    sim.d(dan).node().ask_to_hold(sim.id(carol)).unwrap();
    sim.settle();
    assert_eq!(sim.d(dan).node().helper(sim.id(carol)), Some(Helper::No));
    assert_eq!(sim.d(carol).node().hold_requests().count(), 0);
}

/// 🔒 A go-between passes on only to its own contacts, and only so much for
/// one friend.
#[test]
fn a_go_between_takes_little_and_only_for_people_it_met() {
    let (sim, _) = bob_has_a_mailbox();
    let pass = |holder: usize, len: usize| Packet::MailboxPass {
        holder: sim.id(holder),
        deposit: vec![1; len],
    };
    let (alice, bob, carol, dan) = (0, 1, 2, 3);
    assert!(refused(sim.hand_over(alice, dan, pass(bob, 2000))));
    assert!(refused(sim.hand_over(alice, dan, pass(carol, 1 << 20))));
    let taken = (0..20)
        .filter(|_| acked(sim.hand_over(alice, dan, pass(carol, 2000))))
        .count();
    assert_eq!(taken, 8);
    // They go out with the next step, which is due at once.
    assert_eq!(sim.d(dan).step_due(), Some(sim.now()));
    block_on(sim.d(dan).step());
    assert!(acked(sim.hand_over(alice, dan, pass(carol, 2000))));
}

#[test]
fn a_friend_holds_mail_for_another_friend_until_they_pick_it_up() {
    let sim = Sim::new(3);
    sim.meet(0, 2);
    sim.meet(1, 2);
    sim.later(10);
    let (alice, bob, carol) = (0, 1, 2);
    agree(&sim, bob, carol);
    let blob = vec![5u8; 1024];
    let kept = sim.hand_over(alice, carol, deposit_for(&sim, carol, bob, &blob.clone()));
    // The receipt is made with the key inside the deposit.
    let Some(Packet::MailboxKept { held_until, proof }) = kept else {
        panic!("a kept deposit should be answered with a receipt");
    };
    let expected = firl_node::mailbox::receipt(&[5; 32], &blob, held_until);
    assert_eq!(proof, expected);

    // Bob picks it up from Carol, and nobody else can.
    let Some(Packet::MailboxBlobs(blobs)) =
        sim.hand_over(bob, carol, Packet::MailboxFetch { slot: sim.id(bob) })
    else {
        panic!("Bob's pick-up should be answered with the mail");
    };
    assert_eq!(blobs.len(), 1);
    assert_eq!(blobs[0].sealed, blob);
    assert!(matches!(
        sim.hand_over(alice, carol, Packet::MailboxFetch { slot: sim.id(bob) }),
        Some(Packet::Refused)
    ));

    // Until Bob acknowledges it, it stays; after that, it's gone.
    let ids = vec![blobs[0].id];
    assert!(matches!(
        sim.hand_over(
            bob,
            carol,
            Packet::MailboxAck {
                slot: sim.id(bob),
                ids
            }
        ),
        Some(Packet::Ack)
    ));
    let Some(Packet::MailboxBlobs(left)) =
        sim.hand_over(bob, carol, Packet::MailboxFetch { slot: sim.id(bob) })
    else {
        panic!("pick-up should be answered");
    };
    assert!(left.is_empty());
}

#[test]
fn a_holder_refuses_strangers_unknown_slots_and_unpadded_mail() {
    let sim = Sim::new(4);
    sim.meet(0, 2);
    sim.meet(1, 2);
    sim.later(10);
    let (alice, bob, carol, dan) = (0, 1, 2, 3);
    agree(&sim, bob, carol);
    // Dan never met Carol: nothing from him is kept.
    let from_dan = sim.hand_over(dan, carol, deposit_for(&sim, carol, bob, &vec![1; 1024]));
    // Carol answers strangers with nothing, or a refusal.
    assert!(matches!(from_dan, None | Some(Packet::Refused)));
    let kept_for_bob = sim.hand_over(bob, carol, Packet::MailboxFetch { slot: sim.id(bob) });
    assert!(matches!(kept_for_bob, Some(Packet::MailboxBlobs(b)) if b.is_empty()));
    // Alice's mail for Dan, who isn't Carol's friend, is refused.
    let for_dan = sim.hand_over(alice, carol, deposit_for(&sim, carol, dan, &vec![1; 1024]));
    assert!(matches!(for_dan, Some(Packet::Refused)));
    // A blob that isn't a padded size is refused.
    let unpadded = sim.hand_over(alice, carol, deposit_for(&sim, carol, bob, &vec![1; 1500]));
    assert!(matches!(unpadded, Some(Packet::Refused)));
    // Photo-sized mail is refused too (text only, 16 KiB by default).
    let photo = sim.hand_over(
        alice,
        carol,
        deposit_for(&sim, carol, bob, &vec![1; 64 << 10]),
    );
    assert!(matches!(photo, Some(Packet::Refused)));
}

#[test]
fn unfriending_drops_the_mail_held_for_them() {
    let sim = Sim::new(3);
    sim.meet(0, 2);
    sim.meet(1, 2);
    sim.later(10);
    let (alice, bob, carol) = (0, 1, 2);
    agree(&sim, bob, carol);
    let kept = sim.hand_over(alice, carol, deposit_for(&sim, carol, bob, &vec![4; 1024]));
    assert!(matches!(kept, Some(Packet::MailboxKept { .. })));
    // Carol unfriends Bob, then they meet again: the old mail is gone.
    sim.d(carol).unfriend(sim.id(bob)).unwrap();
    sim.later(10);
    sim.meet(1, 2);
    sim.later(10);
    let Some(Packet::MailboxBlobs(blobs)) =
        sim.hand_over(bob, carol, Packet::MailboxFetch { slot: sim.id(bob) })
    else {
        panic!("a friend again should get an answer");
    };
    assert!(blobs.is_empty());
}

#[test]
fn held_mail_survives_a_restart() {
    let mut sim = Sim::new(3);
    sim.meet(0, 2);
    sim.meet(1, 2);
    sim.later(10);
    let (alice, bob, carol) = (0, 1, 2);
    agree(&sim, bob, carol);
    let blob = vec![6u8; 4096];
    assert!(matches!(
        sim.hand_over(alice, carol, deposit_for(&sim, carol, bob, &blob.clone()),),
        Some(Packet::MailboxKept { .. })
    ));
    sim.restart(carol);
    let Some(Packet::MailboxBlobs(blobs)) =
        sim.hand_over(bob, carol, Packet::MailboxFetch { slot: sim.id(bob) })
    else {
        panic!("pick-up should be answered after a restart");
    };
    assert_eq!(blobs.len(), 1);
    assert_eq!(blobs[0].sealed, blob);
    // Acknowledged mail is gone for good, even after another restart.
    assert!(matches!(
        sim.hand_over(
            bob,
            carol,
            Packet::MailboxAck {
                slot: sim.id(bob),
                ids: vec![blobs[0].id],
            },
        ),
        Some(Packet::Ack)
    ));
    sim.restart(carol);
    let Some(Packet::MailboxBlobs(left)) =
        sim.hand_over(bob, carol, Packet::MailboxFetch { slot: sim.id(bob) })
    else {
        panic!("pick-up should be answered");
    };
    assert!(left.is_empty());
}

/// The owner goes offline straight after choosing friends, while a contact is
/// still out of reach. The cert stays owed and reaches that contact once the
/// owner is back and catches up.
#[test]
fn a_cert_owed_survives_the_owner_going_offline() {
    let (sim, _) = five_who_met();
    sim.set_online(4, false);
    block_on(
        sim.d(0)
            .choose_recovery_friends(&[sim.id(1), sim.id(2), sim.id(3)], None),
    )
    .unwrap();
    sim.set_online(0, false);
    sim.set_online(4, true);
    sim.later(60);
    sim.set_online(0, true);
    assert_eq!(sim.d(0).node().recovery_cert_owed(), vec![sim.id(4)]);
    block_on(sim.d(0).catch_up());
    assert!(sim.d(0).node().recovery_cert_owed().is_empty());
    assert!(sim
        .d(4)
        .node()
        .contact_recovery_at(sim.id(0), sim.now())
        .is_some());
}
