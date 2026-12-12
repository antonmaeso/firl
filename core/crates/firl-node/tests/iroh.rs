//! Two phones chatting over real iroh connections on this machine
//! (direct addresses, no relay): fast track A.3 end to end.

use firl_net_iroh::IrohNet;
use firl_node::driver::{system_clock, Driver};
use firl_node::{Identity, Node};
use firl_ports::{MemoryStore, SoftwareSigner};
use std::sync::Arc;

async fn phone() -> Arc<Driver<IrohNet>> {
    let local = "127.0.0.1:0".parse().unwrap();
    let (net, slot) = IrohNet::bind(IrohNet::new_secret(), None, Some(local))
        .await
        .unwrap();
    let identity = Identity::new(Arc::new(SoftwareSigner::generate()));
    let now = (system_clock())();
    let mut node = Node::create(
        identity,
        Box::new(MemoryStore::new()),
        Node::new_pickle_key(),
        now,
    )
    .unwrap();
    node.set_endpoint(net.endpoint_id(), None, now).unwrap();
    let driver = Arc::new(Driver::new(node, net, system_clock()));
    slot.set(driver.clone());
    driver
}

#[tokio::test(flavor = "multi_thread")]
async fn two_phones_meet_and_chat_over_iroh() {
    let (a, b) = (phone().await, phone().await);
    for (x, y) in [(&a, &b), (&b, &a)] {
        let id = y.node().endpoint().unwrap().endpoint;
        x.net().add_direct(id, y.net().local_addrs()[0]);
    }
    let now = (system_clock())();
    let code_a = a.node().meet_code(now).unwrap();
    let code_b = b.node().meet_code(now).unwrap();
    assert!(b.meet(&code_a).await.unwrap().is_none());
    assert!(a.meet(&code_b).await.unwrap().is_some());
    for _ in 0..3 {
        a.step().await;
        b.step().await;
    }
    let b_id = b.node().id();
    let g = a.create_group("us", &[b_id]).await.unwrap();
    b.step().await;
    assert!(b.node().group(g).is_some(), "the poke brought the group");
    a.send(g, "hello over QUIC").await.unwrap();
    b.step().await;
    let lines = b.node().messages(g).unwrap();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].text.as_deref(), Some("hello over QUIC"));
    b.send(g, "and back").await.unwrap();
    a.step().await;
    let texts: Vec<_> = a
        .node()
        .messages(g)
        .unwrap()
        .into_iter()
        .filter_map(|l| l.text)
        .collect();
    assert_eq!(texts, vec!["hello over QUIC", "and back"]);
}
