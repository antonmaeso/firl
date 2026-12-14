//! The world the stateful targets start from: Alice and Bob met (pasted
//! codes), Alice made a group with Bob, both wrote in it and synced. Built
//! once per process; everything that crossed between them is kept as seeds.

use crate::snap::{SnapStore, Tables};
use firl_engine::sessions::Sessions;
use firl_node::{Identity, Node, Outgoing};
use firl_ports::SoftwareSigner;
use firl_protocol::records::{Direct, EndpointCert, GroupId, Packet};
use firl_rules::Group;
use firl_types::PublicKey;
use std::sync::{Arc, OnceLock};

/// The clock every target uses (codes made at this time are fresh).
pub const NOW: u64 = 1_800_000_000;

/// Alice's pickle key (fixed; nothing here is secret).
pub const PICKLE: [u8; 32] = [7; 32];

/// The saved world, shared by every run.
pub struct World {
    /// Alice's identity (the phone the targets reopen).
    pub alice: Identity,
    /// Bob's identity key.
    pub bob: PublicKey,
    /// Bob's endpoint cert.
    pub bob_cert: EndpointCert,
    /// Alice's saved store.
    pub alice_store: Tables,
    /// The group both are in.
    pub group: GroupId,
    /// A meeting code Bob showed (fresh at [`NOW`]).
    pub bob_code: String,
    /// Every packet that went from Bob to Alice or back.
    pub packets: Vec<Packet>,
    /// Every pairwise message from Bob to Alice.
    pub directs: Vec<Direct>,
    /// Alice's copy of the group.
    pub alice_group: Group,
    /// The Megolm session of Bob's chat message (Alice holds its key).
    pub bob_session: [u8; 32],
}

impl World {
    /// The shared world, built on first use.
    pub fn get() -> &'static World {
        static WORLD: OnceLock<World> = OnceLock::new();
        WORLD.get_or_init(build)
    }

    /// Alice's phone, reopened from a fresh copy of her store.
    pub fn open_alice(&self) -> Node {
        open(&self.alice, &self.alice_store)
    }

    /// Alice's encryption sessions as saved.
    pub fn alice_sessions(&self) -> Vec<u8> {
        self.alice_store["me"][b"sessions".as_slice()].clone()
    }

    /// Alice's encryption sessions, restored.
    pub fn restore_alice_sessions(&self) -> Sessions {
        Sessions::restore(self.alice.id(), &self.alice_sessions(), &PICKLE)
            .expect("the fixture's sessions restore")
    }
}

/// Opens `identity`'s phone from a copy of `tables`.
pub fn open(identity: &Identity, tables: &Tables) -> Node {
    Node::open(
        identity.clone(),
        Box::new(SnapStore::from_tables(tables)),
        PICKLE,
    )
    .expect("the fixture reopens")
}

struct Phone {
    node: Node,
    store: SnapStore,
    identity: Identity,
}

fn phone(secret: u8) -> Phone {
    let signer = SoftwareSigner::from_secret(&[secret; 32]).expect("valid secret");
    let identity = Identity::new(Arc::new(signer));
    let store = SnapStore::default();
    let mut node = Node::create(identity.clone(), Box::new(store.clone()), PICKLE, NOW).unwrap();
    node.set_endpoint([secret; 32], Some("https://relay.test".into()), NOW)
        .unwrap();
    Phone {
        node,
        store,
        identity,
    }
}

/// Records what crosses between the two phones.
#[derive(Default)]
struct Wire {
    packets: Vec<Packet>,
    directs: Vec<Direct>,
}

impl Wire {
    /// `to` handles `packet` from `from`; returns the answer.
    fn send(&mut self, from: &mut Phone, to: &mut Phone, packet: Packet) -> Packet {
        self.packets.push(packet.clone());
        let mut to_sync = Vec::new();
        let (answer, _) = to
            .node
            .handle(from.node.id(), packet, NOW, &mut to_sync)
            .expect("handled");
        self.packets.push(answer.clone());
        answer
    }

    /// Delivers every waiting pairwise message, both ways, until none is left.
    fn flush(&mut self, a: &mut Phone, b: &mut Phone) {
        while self.one_way(a, b) | self.one_way(b, a) {}
    }

    /// Delivers what `x` has waiting for `y`; `true` if anything went.
    fn one_way(&mut self, x: &mut Phone, y: &mut Phone) -> bool {
        let to = y.node.id();
        let waiting = x.node.outbox_for(to);
        let moved = !waiting.is_empty();
        for (n, d) in waiting {
            self.directs.push(d.clone());
            self.send(x, y, Packet::Direct(d));
            x.node.delivered(to, &[n]).unwrap();
        }
        moved
    }

    /// `asker` syncs `group` from `other`.
    fn sync(&mut self, asker: &mut Phone, other: &mut Phone, group: GroupId) {
        let mut run = asker.node.begin_sync_from(group, other.node.id());
        while let Some((_, packet)) = run.next_request() {
            let answer = self.send(asker, other, packet);
            asker
                .node
                .on_sync_reply(&mut run, Some(answer), NOW)
                .unwrap();
        }
        asker.node.finish_sync(run, NOW);
    }
}

fn ignore(_: Outgoing) {}

fn build() -> World {
    let mut alice = phone(1);
    let mut bob = phone(2);
    let mut wire = Wire::default();

    // Meet by pasted codes: Alice scans first (Bob refuses, he hasn't
    // scanned yet), then Bob scans and Alice's answer completes both.
    let alice_code = alice.node.meet_code(NOW).unwrap();
    let bob_code = bob.node.meet_code(NOW).unwrap();
    let (_, to_bob) = alice.node.scan(&bob_code, NOW).unwrap();
    wire.send(&mut alice, &mut bob, to_bob);
    let (_, to_alice) = bob.node.scan(&alice_code, NOW).unwrap();
    let answer = wire.send(&mut bob, &mut alice, to_alice);
    bob.node.meet_answer(answer, NOW).unwrap().expect("met");
    wire.flush(&mut alice, &mut bob);

    // A group, written in by both, synced both ways.
    let proofs = bob.node.proofs_for(&[alice.node.id()]);
    let (group, out) = alice
        .node
        .create_group("fuzz", &[bob.node.id()], vec![proofs], NOW)
        .unwrap();
    ignore(out);
    wire.send(&mut alice, &mut bob, Packet::Poke { group });
    wire.flush(&mut alice, &mut bob);
    ignore(alice.node.send(group, "hello", NOW).unwrap());
    wire.flush(&mut alice, &mut bob);
    wire.sync(&mut bob, &mut alice, group);
    ignore(bob.node.send(group, "hi", NOW).unwrap());
    wire.flush(&mut alice, &mut bob);
    wire.sync(&mut alice, &mut bob, group);
    wire.flush(&mut alice, &mut bob);
    let members = vec![alice.node.id()];
    wire.send(&mut alice, &mut bob, Packet::ProofsAsk { members });

    // Bob shows a new code (for the meeting-code target).
    let bob_code = bob.node.meet_code(NOW).unwrap();
    let alice_id = alice.node.id();
    let directs = wire
        .directs
        .into_iter()
        .filter(|d| d.to == alice_id)
        .collect();
    let alice_group = alice.node.group(group).expect("Alice is in it").clone();
    let bob_id = bob.node.id();
    let bob_session = alice_group
        .chats()
        .into_iter()
        .find(|(author, _, _)| *author == bob_id)
        .map(|(_, _, sealed)| sealed.session)
        .expect("Bob wrote");
    World {
        alice_group,
        bob_session,
        bob: bob_id,
        bob_cert: bob.node.endpoint().unwrap().clone(),
        alice_store: alice.store.tables(),
        alice: alice.identity,
        group,
        bob_code,
        packets: wire.packets,
        directs,
    }
}
