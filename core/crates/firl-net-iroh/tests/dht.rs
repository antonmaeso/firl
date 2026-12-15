//! The Mainline DHT directory on a local test network (no internet):
//! the `Directory` contract, and one phone finding what another published.

use firl_net_iroh::MainlineDirectory;
use firl_ports::directory_contract::check_directory;
use firl_ports::Directory;
use mainline::Testnet;
use std::net::Ipv4Addr;

fn testnet() -> Testnet {
    Testnet::builder(10)
        .bind_address(Ipv4Addr::LOCALHOST)
        .build()
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_dht_directory_meets_the_contract() {
    let net = testnet();
    let d = MainlineDirectory::local(&net.bootstrap).unwrap();
    check_directory(&d, 1).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn one_phone_finds_what_another_published() {
    let net = testnet();
    let a = MainlineDirectory::local(&net.bootstrap).unwrap();
    let b = MainlineDirectory::local(&net.bootstrap).unwrap();
    let slot = [42; 32];
    a.publish(slot, b"moved card".to_vec()).await.unwrap();
    assert_eq!(b.lookup(slot).await.unwrap(), vec![b"moved card".to_vec()]);
    // Anyone who knows the slot can write there too: the newest wins, and
    // readers check what they find (ADR 0047, K110).
    b.publish(slot, b"someone else".to_vec()).await.unwrap();
    assert!(a
        .lookup(slot)
        .await
        .unwrap()
        .contains(&b"someone else".to_vec()));
    assert!(a.lookup([43; 32]).await.unwrap().is_empty());
}
