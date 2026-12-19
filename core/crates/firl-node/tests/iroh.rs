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

/// Roadmap 2.3: two phones meet by touch (the touches handed over by hand),
/// run the handshake over real iroh connections, see the same emoji,
/// confirm, and chat straight away (ADR 0045).
#[tokio::test(flavor = "multi_thread")]
async fn two_phones_meet_by_touch_over_iroh_and_chat() {
    let (a, b) = (phone().await, phone().await);
    for (x, y) in [(&a, &b), (&b, &a)] {
        let id = y.node().endpoint().unwrap().endpoint;
        x.net().add_direct(id, y.net().local_addrs()[0]);
    }
    let now = (system_clock())();
    let ta = a.node().touch_offer(now).unwrap();
    let tb = b.node().touch_offer(now).unwrap();
    let va = a.touched(&tb).await.unwrap();
    let vb = b.touched(&ta).await.unwrap();
    assert!(va.is_some() != vb.is_some(), "exactly one dials");
    let now = (system_clock())();
    let (va, vb) = (
        a.node().meeting(now).unwrap(),
        b.node().meeting(now).unwrap(),
    );
    assert_eq!(va.emoji, vb.emoji);
    assert!(b.confirm_meeting().await.unwrap().is_none());
    let met = a.confirm_meeting().await.unwrap().expect("met");
    assert_eq!(met.id(), b.node().id());
    assert!(b.node().contact(a.node().id()).is_some());
    // No background work in between: the session came with the meeting.
    let a_id = a.node().id();
    let g = b.create_group("touched", &[a_id]).await.unwrap();
    b.send(g, "straight after the touch").await.unwrap();
    for _ in 0..3 {
        a.step().await;
        b.step().await;
    }
    let texts: Vec<_> = a
        .node()
        .messages(g)
        .unwrap()
        .into_iter()
        .filter_map(|l| l.text)
        .collect();
    assert_eq!(texts, vec!["straight after the touch"]);
}

/// Roadmap 2.5 over real connections: a phone restored from the words is
/// found through the Mainline DHT (a local test network) and chats again.
#[tokio::test(flavor = "multi_thread")]
async fn a_recovered_phone_is_found_through_the_dht_and_chats_again() {
    use firl_net_iroh::MainlineDirectory;
    use std::time::Duration;
    let dht = mainline::Testnet::builder(10)
        .bind_address(std::net::Ipv4Addr::LOCALHOST)
        .build()
        .unwrap();
    let directory = || Arc::new(MainlineDirectory::local(&dht.bootstrap).unwrap());
    let (a, b) = (phone().await, phone().await);
    let now = (system_clock())();
    let words = a.node().set_up_recovery(now).unwrap().to_string();
    let _ = b.node().set_up_recovery(now).unwrap();
    let link = |x: &Driver<IrohNet>, y: &Driver<IrohNet>| {
        let id = y.node().endpoint().unwrap().endpoint;
        x.net().add_direct(id, y.net().local_addrs()[0]);
    };
    link(&a, &b);
    link(&b, &a);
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
    for _ in 0..20 {
        a.step().await;
        b.step().await;
        a.retry().await;
        if b.node().group(g).is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    assert!(b.node().group(g).is_some());
    // Alice loses her phone; a new one restores from her words.
    a.net().close().await;
    let n = phone().await;
    link(&n, &b);
    link(&b, &n);
    b.set_directory(directory());
    n.set_directory(directory());
    n.recover(&words).await.unwrap();
    let new = n.node().id();
    let mut back = false;
    for _ in 0..30 {
        b.directory_round(true).await;
        n.directory_round(true).await;
        for d in [&b, &n] {
            d.step().await;
            d.retry().await;
        }
        let in_group = n.node().group(g).is_some_and(|x| x.is_active(new));
        let has_bob = n.node().contact(b_id).is_some();
        if in_group && has_bob {
            back = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    assert!(back, "the new phone got its contact and group back");
    assert!(b.node().contact(new).is_some());
    n.send(g, "found me").await.unwrap();
    for _ in 0..10 {
        b.step().await;
        let lines = b.node().messages(g).unwrap();
        if lines.iter().any(|l| l.text.as_deref() == Some("found me")) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    panic!("Bob never read the recovered phone's message");
}

/// Three Amigos recovery (ADR 0063) over real connections and a local
/// Mainline DHT: six phones on this computer whose clocks move on
/// together (the 48-hour rule itself is never shortened). Run it alone
/// with `scripts/three-amigos.sh`.
#[tokio::test(flavor = "multi_thread")]
async fn three_amigos_over_real_connections_and_the_dht() {
    use firl_net_iroh::MainlineDirectory;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::Duration;
    const DAY: u64 = 24 * 60 * 60;
    let dht = mainline::Testnet::builder(10)
        .bind_address(std::net::Ipv4Addr::LOCALHOST)
        .build()
        .unwrap();
    // Every phone's clock: the computer's, moved on by `ahead`.
    let ahead = Arc::new(AtomicU64::new(0));
    let clock: firl_node::driver::Clock = {
        let ahead = ahead.clone();
        Arc::new(move || (system_clock())() + ahead.load(Ordering::SeqCst))
    };
    let phone = || async {
        let local = "127.0.0.1:0".parse().unwrap();
        let (net, slot) = IrohNet::bind(IrohNet::new_secret(), None, Some(local))
            .await
            .unwrap();
        let identity = Identity::new(Arc::new(SoftwareSigner::generate()));
        let now = clock();
        let store = Box::new(MemoryStore::new());
        let mut node = Node::create(identity, store, Node::new_pickle_key(), now).unwrap();
        node.set_endpoint(net.endpoint_id(), None, now).unwrap();
        let driver = Arc::new(Driver::new(node, net, clock.clone()));
        slot.set(driver.clone());
        driver.set_directory(Arc::new(MainlineDirectory::local(&dht.bootstrap).unwrap()));
        driver
    };
    let mut phones = Vec::new();
    for _ in 0..5 {
        phones.push(phone().await);
    }
    let link_all = |phones: &[Arc<Driver<IrohNet>>]| {
        for x in phones {
            for y in phones {
                if !Arc::ptr_eq(x, y) {
                    let id = y.node().endpoint().unwrap().endpoint;
                    x.net().add_direct(id, y.net().local_addrs()[0]);
                }
            }
        }
    };
    link_all(&phones);
    let meet = |x: Arc<Driver<IrohNet>>, y: Arc<Driver<IrohNet>>| {
        let clock = clock.clone();
        async move {
            let cx = x.node().meet_code(clock()).unwrap();
            let cy = y.node().meet_code(clock()).unwrap();
            assert!(y.meet(&cx).await.unwrap().is_none());
            assert!(x.meet(&cy).await.unwrap().is_some());
        }
    };
    let settle = |phones: Vec<Arc<Driver<IrohNet>>>| async move {
        for _ in 0..3 {
            for p in &phones {
                p.step().await;
                p.retry().await;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    };
    // K (0) met friends F1–F3 (1–3) and C (4); C met F1. A group of K, F1, C.
    let (k, c) = (phones[0].clone(), phones[4].clone());
    for friend in &phones[1..5] {
        meet(k.clone(), friend.clone()).await;
    }
    meet(c.clone(), phones[1].clone()).await;
    settle(phones.clone()).await;
    let ids: Vec<_> = phones.iter().map(|p| p.node().id()).collect();
    let g = k.create_group("us", &[ids[1], ids[4]]).await.unwrap();
    k.choose_recovery_friends(&ids[1..4], None).await.unwrap();
    settle(phones.clone()).await;
    assert!(c.node().group(g).is_some(), "C has the group");
    // In a group made before, the friends count two days after they were
    // chosen (ADR 0063): a thief can't swap them in and move at once.
    ahead.fetch_add(2 * DAY + 60, Ordering::SeqCst);
    settle(phones.clone()).await;
    // K is lost. A new phone N meets the three friends; each vouches.
    k.net().close().await;
    let n = phone().await;
    // (Never hold a phone's lock across an `.await`: it couldn't answer.)
    let new = n.node().id();
    let mut alive: Vec<_> = phones[1..].to_vec();
    alive.push(n.clone());
    link_all(&alive);
    meet(n.clone(), phones[1].clone()).await;
    phones[1].vouch_for(new, ids[0]).await.unwrap();
    n.choose_vouchers(&ids[1..4]).await.unwrap();
    for friend in &phones[2..4] {
        meet(n.clone(), friend.clone()).await;
        friend.vouch_for(new, ids[0]).await.unwrap();
        n.ask_vouches().await;
    }
    assert!(n.node().lost_key().unwrap().done, "all three vouched");
    // Four days on: K silent for three, the move's 48 hours passed.
    ahead.fetch_add(4 * DAY, Ordering::SeqCst);
    let (mut c_follows, mut in_group) = (false, false);
    for _ in 0..20 {
        for p in &alive {
            p.directory_round(false).await;
            p.step().await;
            p.retry().await;
        }
        c_follows = c.node().contact(new).is_some() && c.node().contact(ids[0]).is_none();
        in_group = n.node().group(g).is_some_and(|x| x.is_active(new));
        if c_follows && in_group {
            break;
        }
        // A day passes: each silent contact is looked up again.
        ahead.fetch_add(DAY, Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    assert!(c_follows, "C followed the move");
    assert!(in_group, "the new phone is in the group");
    n.send(g, "the amigos got me back").await.unwrap();
    for _ in 0..10 {
        c.step().await;
        let lines = c.node().messages(g).unwrap();
        if lines
            .iter()
            .any(|l| l.text.as_deref() == Some("the amigos got me back"))
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    panic!("C never read the new phone's message");
}
