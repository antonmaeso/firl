//! The `Transport` port: carrying packets between phones (ADR 0033).
//!
//! A transport moves opaque frames. Each exchange is one request and one
//! answer on its own stream; the request is preceded by the caller's
//! endpoint cert frame, so the receiver can check who is calling before it
//! reads anything else. Adapters: `firl-net-iroh` (QUIC through relays), an
//! in-memory one in `firl-node`'s tests, Bluetooth later (roadmap 2.2).

use std::future::Future;
use std::pin::Pin;

/// Where to reach a phone: its certified endpoint id and relay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address {
    /// The endpoint id (an Ed25519 public key).
    pub endpoint: [u8; 32],
    /// The relay it is reachable through, if any.
    pub relay: Option<String>,
}

/// Why an exchange failed. Every case means "try again later or ask
/// someone else"; none says anything about the other phone's honesty.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TransportError {
    /// Couldn't reach the endpoint (offline, relay down, timed out).
    Unreachable(String),
    /// The connection broke mid-exchange, or the answer was too large.
    Broken(String),
}

impl std::fmt::Display for TransportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TransportError::Unreachable(e) => write!(f, "unreachable: {e}"),
            TransportError::Broken(e) => write!(f, "connection broken: {e}"),
        }
    }
}

impl std::error::Error for TransportError {}

/// A boxed future, so the trait stays object-safe without extra crates.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Largest frame a transport carries (1 MiB, ADR 0033).
pub const MAX_FRAME: usize = 1 << 20;

/// Sends requests to other phones.
pub trait Transport: Send + Sync {
    /// Sends `cert` (this phone's endpoint cert frame) then `request` to
    /// `to`, and returns the answer frame.
    fn request<'a>(
        &'a self,
        to: &'a Address,
        cert: Vec<u8>,
        request: Vec<u8>,
    ) -> BoxFuture<'a, Result<Vec<u8>, TransportError>>;
}

/// Answers requests from other phones. The transport calls it for every
/// incoming exchange; `endpoint` is the caller's endpoint id as the
/// connection authenticated it (not as the caller claims).
pub trait Inbound: Send + Sync {
    /// The answer frame to send back. `None` closes the stream unanswered
    /// (the caller isn't a contact).
    fn answer(&self, endpoint: [u8; 32], cert: &[u8], request: &[u8]) -> Option<Vec<u8>>;
}

impl<I: Inbound + ?Sized> Inbound for std::sync::Arc<I> {
    fn answer(&self, endpoint: [u8; 32], cert: &[u8], request: &[u8]) -> Option<Vec<u8>> {
        (**self).answer(endpoint, cert, request)
    }
}
