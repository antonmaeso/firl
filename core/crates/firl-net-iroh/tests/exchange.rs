//! Two iroh endpoints on this machine (no relay, direct addresses).

use firl_net_iroh::IrohNet;
use firl_ports::{Address, Inbound, Transport, TransportError, MAX_FRAME};
use std::sync::{Arc, Mutex};

/// Answers `request` reversed, and remembers who called.
#[derive(Default)]
struct Echo {
    callers: Mutex<Vec<[u8; 32]>>,
}

impl Inbound for Echo {
    fn answer(&self, endpoint: [u8; 32], cert: &[u8], request: &[u8]) -> Option<Vec<u8>> {
        self.callers.lock().unwrap().push(endpoint);
        if cert == b"stranger" {
            return None;
        }
        Some(request.iter().rev().copied().collect())
    }
}

async fn pair() -> (IrohNet, IrohNet, Arc<Echo>) {
    let local = "127.0.0.1:0".parse().unwrap();
    let (a, _) = IrohNet::bind(IrohNet::new_secret(), None, Some(local))
        .await
        .unwrap();
    let (b, slot_b) = IrohNet::bind(IrohNet::new_secret(), None, Some(local))
        .await
        .unwrap();
    let echo = Arc::new(Echo::default());
    slot_b.set(echo.clone());
    let b_addr = b.local_addrs()[0];
    a.add_direct(b.endpoint_id(), b_addr);
    (a, b, echo)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_gets_its_answer_and_the_caller_is_authenticated() {
    let (a, b, echo) = pair().await;
    let to = Address {
        endpoint: b.endpoint_id(),
        relay: None,
    };
    let answer = a.request(&to, b"cert".to_vec(), b"abc".to_vec()).await;
    assert_eq!(answer.unwrap(), b"cba");
    // A second exchange reuses the connection.
    let answer = a.request(&to, b"cert".to_vec(), vec![1; 100_000]).await;
    assert_eq!(answer.unwrap().len(), 100_000);
    assert_eq!(
        *echo.callers.lock().unwrap(),
        vec![a.endpoint_id(), a.endpoint_id()],
        "the endpoint id comes from the QUIC handshake"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unanswered_request_is_an_error() {
    let (a, b, _) = pair().await;
    let to = Address {
        endpoint: b.endpoint_id(),
        relay: None,
    };
    let r = a.request(&to, b"stranger".to_vec(), b"x".to_vec()).await;
    assert!(matches!(r, Err(TransportError::Broken(_))), "{r:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unknown_endpoint_is_unreachable() {
    let (a, _b, _) = pair().await;
    let to = Address {
        endpoint: IrohNet::bind(IrohNet::new_secret(), None, None)
            .await
            .unwrap()
            .0
            .endpoint_id(),
        relay: None,
    };
    let r = a.request(&to, b"c".to_vec(), b"x".to_vec()).await;
    assert!(matches!(r, Err(TransportError::Unreachable(_))), "{r:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_frame_over_the_limit_is_never_sent() {
    // ADR 0033: each packet is at most 1 MiB.
    let (a, b, echo) = pair().await;
    let to = Address {
        endpoint: b.endpoint_id(),
        relay: None,
    };
    let r = a
        .request(&to, b"cert".to_vec(), vec![0; MAX_FRAME + 1])
        .await;
    assert!(matches!(r, Err(TransportError::Broken(_))), "{r:?}");
    assert!(echo.callers.lock().unwrap().is_empty(), "nothing reached b");
}
