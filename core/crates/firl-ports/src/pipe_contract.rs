//! The contract every [`BytePipe`] adapter must pass (PLAN.md §19.2,
//! ADR 0044). Adapters call [`check_pipe`] from their own tests (feature
//! `contract`) and run the future with their executor.

use crate::pipe::{BytePipe, PipeError};

/// Two connected ends of a fresh pipe with (at most) the given MTU.
pub type MakePair<'a> = dyn FnMut(usize) -> (Box<dyn BytePipe>, Box<dyn BytePipe>) + 'a;

/// Runs the whole contract. `pair(mtu)` gives two connected ends of a new
/// pipe; the adapter may choose a smaller MTU than asked, never 0.
pub async fn check_pipe(pair: &mut MakePair<'_>) {
    chunks_arrive_whole_and_in_order(pair).await;
    oversize_chunks_are_refused(pair).await;
    close_is_seen_after_what_was_sent(pair).await;
    either_side_can_close(pair).await;
}

async fn chunks_arrive_whole_and_in_order(pair: &mut MakePair<'_>) {
    let (mut a, mut b) = pair(20);
    let mtu = a.mtu();
    assert!(mtu >= 1, "an MTU is at least 1");
    assert_eq!(mtu, b.mtu(), "both ends have the same MTU");
    let chunks: Vec<Vec<u8>> = (0..50u8)
        .map(|i| {
            (0..(usize::from(i) % mtu + 1))
                .map(|j| i ^ j as u8)
                .collect()
        })
        .collect();
    for c in &chunks {
        a.send(c).await.unwrap();
    }
    for c in &chunks {
        assert_eq!(b.recv().await.unwrap().as_ref(), Some(c));
    }
    // And the other way.
    b.send(b"back").await.unwrap();
    let mut got = Vec::new();
    while got.len() < 4 {
        got.extend(a.recv().await.unwrap().unwrap());
    }
    assert_eq!(got, b"back");
}

async fn oversize_chunks_are_refused(pair: &mut MakePair<'_>) {
    let (mut a, mut b) = pair(20);
    let mtu = a.mtu();
    let big = vec![7u8; mtu + 1];
    assert!(matches!(
        a.send(&big).await,
        Err(PipeError::ChunkTooLarge { .. })
    ));
    // Nothing of it went through: the next chunk is the first one seen.
    a.send(b"x").await.unwrap();
    assert_eq!(b.recv().await.unwrap(), Some(b"x".to_vec()));
}

async fn close_is_seen_after_what_was_sent(pair: &mut MakePair<'_>) {
    let (mut a, mut b) = pair(20);
    a.send(b"one").await.unwrap();
    a.send(b"two").await.unwrap();
    a.close();
    assert_eq!(b.recv().await.unwrap(), Some(b"one".to_vec()));
    assert_eq!(b.recv().await.unwrap(), Some(b"two".to_vec()));
    assert_eq!(b.recv().await.unwrap(), None);
    assert_eq!(b.recv().await.unwrap(), None, "and stays closed");
    assert_eq!(b.send(b"late").await, Err(PipeError::Closed));
    assert_eq!(a.send(b"late").await, Err(PipeError::Closed));
    a.close();
}

async fn either_side_can_close(pair: &mut MakePair<'_>) {
    let (mut a, mut b) = pair(20);
    b.close();
    assert_eq!(a.recv().await.unwrap(), None);
    assert_eq!(a.send(b"x").await, Err(PipeError::Closed));
}
