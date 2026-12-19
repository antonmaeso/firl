//! In-memory phones, network and directory for the Three Amigos tests
//! (`amigos.rs`, `dev_vouches.rs`); the clock is moved on by hand.
#![allow(dead_code)]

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

pub const HOUR: u64 = 60 * 60;
pub const DAY: u64 = 24 * HOUR;

pub fn block_on<F: Future>(f: F) -> F::Output {
    let mut f = std::pin::pin!(f);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
    }
}

#[derive(Default)]
pub struct World {
    pub phones: BTreeMap<[u8; 32], Arc<dyn Inbound>>,
    pub offline: BTreeSet<[u8; 32]>,
}

#[derive(Clone, Default)]
pub struct Net {
    pub world: Arc<Mutex<World>>,
    pub me: [u8; 32],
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

pub struct Phone {
    pub driver: Arc<Driver<Net>>,
    pub identity: Identity,
    pub store: MemoryStore,
    pub pickle: [u8; 32],
    pub endpoint: [u8; 32],
}

pub struct Sim {
    pub net: Net,
    pub dir: MemoryDirectory,
    pub clock: Arc<AtomicU64>,
    pub phones: Vec<Phone>,
}

impl Sim {
    pub fn new() -> Sim {
        Sim {
            net: Net::default(),
            dir: MemoryDirectory::new(),
            clock: Arc::new(AtomicU64::new(1_800_000_000)),
            phones: Vec::new(),
        }
    }

    /// A new phone; with recovery set up, its 24 words.
    pub fn phone(&mut self, recovery: bool) -> (usize, Option<String>) {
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

    pub fn attach(&self, node: Node, endpoint: [u8; 32]) -> Arc<Driver<Net>> {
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

    pub fn restart(&mut self, i: usize) {
        let p = &self.phones[i];
        let node = Node::open(p.identity.clone(), Box::new(p.store.clone()), p.pickle).unwrap();
        let driver = self.attach(node, p.endpoint);
        self.phones[i].driver = driver;
    }

    pub fn now(&self) -> u64 {
        self.clock.load(Ordering::SeqCst)
    }

    pub fn later(&self, secs: u64) {
        self.clock.fetch_add(secs, Ordering::SeqCst);
    }

    pub fn d(&self, i: usize) -> &Driver<Net> {
        &self.phones[i].driver
    }

    pub fn id(&self, i: usize) -> PublicKey {
        self.phones[i].identity.id()
    }

    pub fn lose(&self, i: usize) {
        let mut w = self.net.world.lock().unwrap();
        w.offline.insert(self.phones[i].endpoint);
    }

    pub fn meet(&self, i: usize, j: usize) {
        let now = self.now();
        let ci = self.d(i).node().meet_code(now).unwrap();
        let cj = self.d(j).node().meet_code(now).unwrap();
        assert!(block_on(self.d(j).meet(&ci)).unwrap().is_none());
        block_on(self.d(i).meet(&cj)).unwrap().expect("met");
        self.settle();
    }

    /// Background work everywhere, with time passing, until things settle.
    pub fn settle(&self) {
        for _ in 0..8 {
            self.later(40);
            for p in &self.phones {
                block_on(p.driver.step());
                block_on(p.driver.retry());
            }
        }
    }

    /// Every phone looks in the directory, then settles.
    pub fn look(&self) {
        for p in &self.phones {
            block_on(p.driver.directory_round(false));
        }
        self.settle();
        for p in &self.phones {
            block_on(p.driver.directory_round(false));
        }
        self.settle();
    }

    pub fn knows(&self, i: usize, who: usize) -> bool {
        let id = self.id(who);
        self.d(i).contacts().iter().any(|c| c.id() == id)
    }
}

/// The lost phone K (0), its friends F1–F3 (1–3), a contact C (4) in a
/// group with K and F1. K chose its friends two days ago, then was lost.
/// Returns the world and the group.
pub fn before_the_loss() -> (Sim, GroupId) {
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
pub fn vouched(sim: &mut Sim) -> usize {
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
