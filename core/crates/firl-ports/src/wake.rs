//! The `WakeSender` port: asking the wake-up server to wake a contact's
//! phone with the sealed token that contact gave (ADR 0007, ADR 0046).
//!
//! The token is opaque here: sealed to the server's key, so neither this
//! phone nor this port can read it. Adapters: an HTTP client on phones
//! (posts it to `POST /wake`), [`MemoryWakeSender`] in tests.

use crate::transport::BoxFuture;
use std::sync::{Arc, Mutex};

/// Why a wake-up wasn't sent. None of these is worth an immediate retry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WakeError {
    /// The phone's push address no longer exists: drop the token and wait
    /// for a new one from its owner.
    Gone,
    /// The server refused the token (not one it can open).
    Refused,
    /// Too many wake-ups for now (from this phone's network, or for that
    /// phone).
    Limited,
    /// The server or the push service couldn't be reached, or failed.
    Unavailable,
}

impl std::fmt::Display for WakeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            WakeError::Gone => "their push address is gone",
            WakeError::Refused => "the wake-up server refused the token",
            WakeError::Limited => "too many wake-ups for now",
            WakeError::Unavailable => "the wake-up server is unavailable",
        })
    }
}

impl std::error::Error for WakeError {}

/// Asks the wake-up server to wake a phone.
///
/// Contract: the token is sent unchanged and never logged; the server's
/// refusals come back as [`WakeError`]s; nothing is retried by the adapter.
pub trait WakeSender: Send + Sync {
    /// Sends `sealed` (a contact's sealed token) to the server.
    fn wake<'a>(&'a self, sealed: &'a [u8]) -> BoxFuture<'a, Result<(), WakeError>>;
}

impl<W: WakeSender + ?Sized> WakeSender for Arc<W> {
    fn wake<'a>(&'a self, sealed: &'a [u8]) -> BoxFuture<'a, Result<(), WakeError>> {
        (**self).wake(sealed)
    }
}

/// An in-memory `WakeSender` for tests: remembers every token and answers
/// what it was told to. Clones share everything.
#[derive(Clone, Default)]
pub struct MemoryWakeSender {
    sent: Arc<Mutex<Vec<Vec<u8>>>>,
    answer: Arc<Mutex<Option<WakeError>>>,
}

impl MemoryWakeSender {
    /// A sender that accepts everything.
    pub fn new() -> Self {
        Self::default()
    }

    /// Every token sent so far, oldest first.
    pub fn sent(&self) -> Vec<Vec<u8>> {
        self.sent.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// From now on, fail with `error` (or succeed, with `None`).
    pub fn answer(&self, error: Option<WakeError>) {
        *self.answer.lock().unwrap_or_else(|e| e.into_inner()) = error;
    }
}

impl WakeSender for MemoryWakeSender {
    fn wake<'a>(&'a self, sealed: &'a [u8]) -> BoxFuture<'a, Result<(), WakeError>> {
        self.sent
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(sealed.to_vec());
        let answer = *self.answer.lock().unwrap_or_else(|e| e.into_inner());
        Box::pin(async move { answer.map_or(Ok(()), Err) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now<F: std::future::Future>(f: F) -> F::Output {
        let mut f = std::pin::pin!(f);
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        match f.as_mut().poll(&mut cx) {
            std::task::Poll::Ready(v) => v,
            std::task::Poll::Pending => panic!("the memory sender never waits"),
        }
    }

    #[test]
    fn the_memory_sender_keeps_tokens_unchanged_and_answers_as_told() {
        let w = MemoryWakeSender::new();
        let shared: Arc<dyn WakeSender> = Arc::new(w.clone());
        assert_eq!(now(shared.wake(b"sealed-1")), Ok(()));
        w.answer(Some(WakeError::Gone));
        assert_eq!(now(shared.wake(b"sealed-2")), Err(WakeError::Gone));
        assert_eq!(w.sent(), vec![b"sealed-1".to_vec(), b"sealed-2".to_vec()]);
    }
}
