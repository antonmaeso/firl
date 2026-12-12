//! A relay-only endpoint never connects directly (dev only).
//! That it does connect through a relay is checked by hand against a real
//! one: `docs/manual-testing.md`, case N9.

use firl_net_iroh::IrohNet;
use firl_ports::{Address, Inbound, Transport, TransportError};
use std::sync::Arc;

/// Nothing listens here, so the relay path can't work either.
const NO_RELAY: &str = "http://127.0.0.1:9";

struct Echo;

impl Inbound for Echo {
    fn answer(&self, _: [u8; 32], _: &[u8], request: &[u8]) -> Option<Vec<u8>> {
        Some(request.to_vec())
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_relay_only_phone_never_connects_directly() {
    let local = "127.0.0.1:0".parse().unwrap();
    let (b, slot) = IrohNet::bind(IrohNet::new_secret(), None, Some(local))
        .await
        .unwrap();
    slot.set(Arc::new(Echo));
    let to = Address {
        endpoint: b.endpoint_id(),
        relay: None,
    };

    // A normal phone that knows the direct address gets through.
    let (normal, _) = IrohNet::bind(IrohNet::new_secret(), None, Some(local))
        .await
        .unwrap();
    normal.add_direct(b.endpoint_id(), b.local_addrs()[0]);
    let r = normal.request(&to, b"c".to_vec(), b"x".to_vec()).await;
    assert_eq!(r.unwrap(), b"x");

    // A relay-only one with the same address doesn't.
    let (relayed, _) = IrohNet::bind_relay_only(IrohNet::new_secret(), NO_RELAY)
        .await
        .unwrap();
    assert!(relayed.local_addrs().is_empty(), "it has no IP sockets");
    relayed.add_direct(b.endpoint_id(), b.local_addrs()[0]);
    let r = relayed.request(&to, b"c".to_vec(), b"x".to_vec()).await;
    assert!(matches!(r, Err(TransportError::Unreachable(_))), "{r:?}");
}
