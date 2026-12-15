//! # firl-wake-server
//!
//! The stateless wake-up server (ADR 0007, ADR 0046). A phone that can't
//! reach a contact posts that contact's **sealed token** to `POST /wake`;
//! the server opens it in memory, checks the rate limit, sends a
//! content-free push (UnifiedPush or FCM) and forgets it.
//!
//! It stores nothing (no database, no files) and logs nothing (no request
//! log, no error log; not even a panic message). A restart loses nothing,
//! because there is nothing: the only state is the rate limit, in memory.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod config;
pub mod fcm;
pub mod limit;
pub mod push;

use firl_wake::{PushAddress, ServerSecretKey};
use http_body_util::{BodyExt, Full, Limited};
use hyper::body::{Bytes, Incoming};
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use limit::{Limiter, Rules};
use push::{PushError, PushSender};
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::net::TcpListener;
use tokio::sync::Semaphore;

/// The largest request body read (a token is [`firl_wake::TOKEN_LEN`]).
pub const MAX_BODY: usize = 1024;
/// Connections handled at once; more wait to be accepted.
pub const MAX_CONNECTIONS: usize = 1024;
/// How long a client may take to send its request.
const READ_TIMEOUT: Duration = Duration::from_secs(10);

/// What became of one wake-up request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The push service took it (HTTP 204).
    Sent,
    /// Not a token this server can open (HTTP 400).
    BadToken,
    /// Too many requests from this sender, or for this phone (HTTP 429).
    Limited,
    /// The phone's push address no longer exists: drop the token (HTTP 410).
    Gone,
    /// This server doesn't send this kind of push, or not to that address
    /// (HTTP 422).
    NotSupported,
    /// The push service failed; try later (HTTP 502).
    Failed,
}

impl Outcome {
    /// The HTTP status for it.
    pub fn status(self) -> StatusCode {
        match self {
            Outcome::Sent => StatusCode::NO_CONTENT,
            Outcome::BadToken => StatusCode::BAD_REQUEST,
            Outcome::Limited => StatusCode::TOO_MANY_REQUESTS,
            Outcome::Gone => StatusCode::GONE,
            Outcome::NotSupported => StatusCode::UNPROCESSABLE_ENTITY,
            Outcome::Failed => StatusCode::BAD_GATEWAY,
        }
    }
}

/// The server's whole state: its keys, its senders and the rate limit.
pub struct Wake {
    keys: Vec<ServerSecretKey>,
    sender: Box<dyn PushSender>,
    limits: Mutex<Limiter>,
    trust_proxy: bool,
}

fn address_bytes(a: &PushAddress) -> Vec<u8> {
    match a {
        PushAddress::UnifiedPush(s) => [b"u:", s.as_bytes()].concat(),
        PushAddress::Fcm(s) => [b"f:", s.as_bytes()].concat(),
    }
}

impl Wake {
    /// A server with `keys` (the current one first, then any being
    /// retired), sending with `sender`.
    pub fn new(keys: Vec<ServerSecretKey>, sender: Box<dyn PushSender>, rules: Rules) -> Self {
        assert!(!keys.is_empty(), "the server needs a key");
        Wake {
            keys,
            sender,
            limits: Mutex::new(Limiter::new(rules)),
            trust_proxy: false,
        }
    }

    /// Takes the sender's address from the last `X-Forwarded-For` entry:
    /// only behind a reverse proxy that sets it (and logs nothing).
    pub fn trusting_proxy(mut self, yes: bool) -> Self {
        self.trust_proxy = yes;
        self
    }

    /// The public key phones seal to.
    pub fn public_key(&self) -> firl_wake::ServerPublicKey {
        self.keys[0].public()
    }

    fn limits(&self) -> std::sync::MutexGuard<'_, Limiter> {
        self.limits.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Handles one sealed token from `from`. The opened address lives only
    /// in this call.
    pub async fn wake(&self, token: &[u8], from: IpAddr) -> Outcome {
        // The cheap check first: a flood costs no decryption.
        if !self.limits().sender(from, Instant::now()) {
            return Outcome::Limited;
        }
        let Ok(address) = firl_wake::open(token, &self.keys) else {
            return Outcome::BadToken;
        };
        if !self
            .limits()
            .recipient(&address_bytes(&address), Instant::now())
        {
            return Outcome::Limited;
        }
        match self.sender.send(&address).await {
            Ok(()) => Outcome::Sent,
            Err(PushError::Gone) => Outcome::Gone,
            Err(PushError::NotSupported) => Outcome::NotSupported,
            Err(PushError::Failed) => Outcome::Failed,
        }
    }

    /// Answers one HTTP request.
    pub async fn answer(&self, req: Request<Incoming>, peer: SocketAddr) -> Response<Full<Bytes>> {
        let reply = |status: StatusCode, body: Bytes| {
            let mut r = Response::new(Full::new(body));
            *r.status_mut() = status;
            r.headers_mut().insert(
                "cache-control",
                hyper::header::HeaderValue::from_static("no-store"),
            );
            r
        };
        match (req.method(), req.uri().path()) {
            (&Method::POST, "/wake") => {
                let from = if self.trust_proxy {
                    forwarded_for(&req).unwrap_or(peer.ip())
                } else {
                    peer.ip()
                };
                let Ok(body) = Limited::new(req.into_body(), MAX_BODY).collect().await else {
                    return reply(StatusCode::PAYLOAD_TOO_LARGE, Bytes::new());
                };
                let outcome = self.wake(&body.to_bytes(), from).await;
                reply(outcome.status(), Bytes::new())
            }
            (&Method::GET, "/key") => reply(
                StatusCode::OK,
                Bytes::from(format!("{}\n", self.public_key().to_hex())),
            ),
            _ => reply(StatusCode::NOT_FOUND, Bytes::new()),
        }
    }
}

/// The last address in `X-Forwarded-For` (the one the proxy added).
fn forwarded_for<B>(req: &Request<B>) -> Option<IpAddr> {
    let v = req
        .headers()
        .get_all("x-forwarded-for")
        .iter()
        .next_back()?;
    v.to_str().ok()?.rsplit(',').next()?.trim().parse().ok()
}

/// Serves `wake` on `listener` until the task is dropped.
pub async fn serve(listener: TcpListener, wake: Arc<Wake>) {
    let slots = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    loop {
        let Ok(permit) = slots.clone().acquire_owned().await else {
            return;
        };
        let Ok((stream, peer)) = listener.accept().await else {
            // Out of file descriptors or similar: wait a moment.
            tokio::time::sleep(Duration::from_millis(50)).await;
            continue;
        };
        let wake = wake.clone();
        tokio::spawn(async move {
            let service = hyper::service::service_fn(move |req| {
                let wake = wake.clone();
                async move { Ok::<_, std::convert::Infallible>(wake.answer(req, peer).await) }
            });
            let conn = hyper::server::conn::http1::Builder::new()
                .timer(TokioTimer::new())
                .header_read_timeout(READ_TIMEOUT)
                .serve_connection(TokioIo::new(stream), service);
            // A whole connection gets at most a minute.
            let _ = tokio::time::timeout(Duration::from_secs(60), conn).await;
            drop(permit);
        });
    }
}
