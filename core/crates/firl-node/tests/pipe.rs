//! Phones syncing over a Bluetooth-like byte pipe (roadmap 2.2, ADR 0044):
//! the same driver and packets as over iroh, framed over in-memory pipes
//! with a BLE-sized MTU, so every frame is cut into many chunks and joined
//! again. The answerer runs inside the caller's future, so a tiny
//! `block_on` is enough.

use firl_node::driver::{Clock, Driver};
use firl_node::{Identity, Node};
use firl_ports::{
    Address, MemoryDialer, MemoryPipeNet, MemoryStore, PipeTransport, SoftwareSigner, Transport,
    TransportError,
};
use firl_protocol::records::{GroupId, Packet, PacketFrame};
use firl_protocol::to_frame;
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

/// The smallest BLE payload (ATT MTU 23 less its 3-byte header).
const BLE_MTU: usize = 20;

type Phone = Arc<Driver<PipeTransport<MemoryDialer>>>;

fn block_on<F: Future>(f: F) -> F::Output {
    let mut f = std::pin::pin!(f);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
    }
}

struct Air {
    net: MemoryPipeNet,
    clock: Arc<AtomicU64>,
    phones: Vec<(Phone, [u8; 32])>,
}

impl Air {
    fn new(n: usize) -> Air {
        let mut air = Air {
            net: MemoryPipeNet::new(BLE_MTU),
            clock: Arc::new(AtomicU64::new(1_800_000_000)),
            phones: Vec::new(),
        };
        for i in 0..n {
            let endpoint = [i as u8 + 1; 32];
            let phone = air.phone(endpoint);
            air.phones.push((phone, endpoint));
        }
        air
    }

    fn now(&self) -> u64 {
        self.clock.load(Ordering::SeqCst)
    }

    fn phone(&self, endpoint: [u8; 32]) -> Phone {
        let identity = Identity::new(Arc::new(SoftwareSigner::generate()));
        let mut node = Node::create(
            identity,
            Box::new(MemoryStore::new()),
            Node::new_pickle_key(),
            self.now(),
        )
        .unwrap();
        // Over Bluetooth there is no relay.
        node.set_endpoint(endpoint, None, self.now()).unwrap();
        let c = self.clock.clone();
        let clock: Clock = Arc::new(move || c.load(Ordering::SeqCst));
        let driver = Arc::new(Driver::new(node, self.net.transport(endpoint), clock));
        self.net.listen(endpoint, driver.clone());
        driver
    }

    fn d(&self, i: usize) -> &Phone {
        &self.phones[i].0
    }

    fn in_range(&self, i: usize, yes: bool) {
        let (driver, endpoint) = &self.phones[i];
        if yes {
            self.net.listen(*endpoint, driver.clone());
        } else {
            self.net.leave(*endpoint);
        }
    }

    fn meet(&self, i: usize, j: usize) {
        let now = self.now();
        let ci = self.d(i).node().meet_code(now).unwrap();
        let cj = self.d(j).node().meet_code(now).unwrap();
        assert!(block_on(self.d(j).meet(&ci)).unwrap().is_none());
        assert!(block_on(self.d(i).meet(&cj)).unwrap().is_some());
        self.settle();
    }

    fn settle(&self) {
        for _ in 0..6 {
            for (p, _) in &self.phones {
                block_on(p.step());
                block_on(p.retry());
            }
        }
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

#[test]
fn two_phones_sync_a_group_over_the_pipe() {
    let air = Air::new(2);
    air.meet(0, 1);
    assert_eq!(air.d(0).contacts().len(), 1);
    assert!(air.d(0).node().outbox_peers().is_empty(), "Hello delivered");
    let b = air.d(1).node().id();
    let g = block_on(air.d(0).create_group("over the air", &[b])).unwrap();
    air.settle();
    assert!(air.d(1).node().group(g).is_some(), "the poke brought it");
    let long = "a message longer than one chunk of twenty bytes, by far";
    block_on(air.d(0).send(g, long)).unwrap();
    air.settle();
    block_on(air.d(1).send(g, "and back")).unwrap();
    air.settle();
    for i in 0..2 {
        assert_eq!(air.texts(i, g), vec![long, "and back"], "phone {i}");
    }
}

#[test]
fn a_phone_out_of_range_catches_up_over_the_pipe() {
    let air = Air::new(3);
    air.meet(0, 1);
    air.meet(0, 2);
    air.meet(1, 2);
    let (b, c) = (air.d(1).node().id(), air.d(2).node().id());
    let g = block_on(air.d(0).create_group("three", &[b, c])).unwrap();
    air.settle();
    air.in_range(2, false);
    block_on(air.d(0).send(g, "while you were away")).unwrap();
    block_on(air.d(1).send(g, "me too")).unwrap();
    air.settle();
    assert!(air.texts(2, g).is_empty());
    air.in_range(2, true);
    // The group keys wait in the others' outboxes; background work brings
    // them, then catching up brings the messages.
    air.settle();
    block_on(air.d(2).sync_all());
    assert_eq!(air.texts(2, g), vec!["while you were away", "me too"]);
}

/// 🔒 Over a pipe as over iroh: someone who isn't a contact gets no answer,
/// only a closed pipe.
#[test]
fn a_stranger_on_the_pipe_gets_no_answer() {
    let mut air = Air::new(2);
    air.meet(0, 1);
    let b = air.d(1).node().id();
    let g = block_on(air.d(0).create_group("us", &[b])).unwrap();
    air.settle();
    let stranger = air.phone([99; 32]);
    air.phones.push((stranger.clone(), [99; 32]));
    let cert = stranger.node().endpoint().cloned().unwrap();
    let ask = to_frame(&PacketFrame::new(Packet::Ask {
        group: g,
        request: firl_protocol::encode(&firl_engine::sync::Request::Summary),
    }));
    let to = Address {
        endpoint: air.phones[0].1,
        relay: None,
    };
    let got = block_on(stranger.net().request(
        &to,
        to_frame(&PacketFrame::new(Packet::Cert(cert))),
        ask,
    ));
    assert!(matches!(got, Err(TransportError::Broken(_))), "{got:?}");
    // And a contact's cert replayed from another endpoint doesn't help.
    let b_cert = air.d(1).node().endpoint().cloned().unwrap();
    let ask = to_frame(&PacketFrame::new(Packet::Ask {
        group: g,
        request: firl_protocol::encode(&firl_engine::sync::Request::Summary),
    }));
    let got = block_on(stranger.net().request(
        &to,
        to_frame(&PacketFrame::new(Packet::Cert(b_cert))),
        ask,
    ));
    assert!(matches!(got, Err(TransportError::Broken(_))), "{got:?}");
}

/// The meeting handshake (ADR 0045) needs only a byte pipe: it runs as well
/// over a Bluetooth-like pipe with a 20-byte MTU as over iroh.
#[test]
fn two_phones_meet_by_touch_over_the_pipe() {
    let air = Air::new(2);
    let now = air.now();
    let t0 = air.d(0).node().touch_offer(now).unwrap();
    let t1 = air.d(1).node().touch_offer(now).unwrap();
    let v0 = block_on(air.d(0).touched(&t1)).unwrap();
    let v1 = block_on(air.d(1).touched(&t0)).unwrap();
    assert!(v0.is_some() != v1.is_some());
    let (v0, v1) = (
        air.d(0).node().meeting(now).unwrap(),
        air.d(1).node().meeting(now).unwrap(),
    );
    assert_eq!(v0.emoji, v1.emoji);
    assert!(block_on(air.d(0).confirm_meeting()).unwrap().is_none());
    assert!(block_on(air.d(1).confirm_meeting()).unwrap().is_some());
    let b = air.d(1).node().id();
    let g = block_on(air.d(0).create_group("touched", &[b])).unwrap();
    block_on(air.d(0).send(g, "over the air")).unwrap();
    air.settle();
    assert_eq!(air.texts(1, g), vec!["over the air"]);
}
