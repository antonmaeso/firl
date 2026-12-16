//! # firl-net-iroh
//!
//! The `Transport` adapter over iroh: QUIC with hole punching, falling back
//! to a configured relay (the user's own `iroh-relay`; a Raspberry Pi during
//! the fast track). ADR 0033:
//!
//! - ALPN `firl/1`; each exchange is one bidirectional stream carrying the
//!   caller's cert frame, then one request frame, then one answer frame,
//!   each `length (u32 big-endian, ≤ 1 MiB) ‖ frame`.
//! - The receiver hands the frames to its [`Inbound`] with the endpoint id
//!   the QUIC handshake authenticated; no answer closes the stream.
//! - Only the configured relay is used: n0's address lookup stays off, and
//!   so do its public relays, except in dev builds (ADR 0040). Peers are reached by endpoint id and the relay in
//!   their cert (plus any direct address added with [`IrohNet::add_direct`]).
//!
//! Also the `Directory` adapter over the Mainline DHT
//! ([`MainlineDirectory`], ADR 0047): where recovered phones are found.
//!
//! The iroh secret key is the phone's endpoint key: random, kept in the
//! phone's database, certified by the identity key (`EndpointCert`).

mod dht;
pub use dht::MainlineDirectory;

use firl_ports::{Address, BoxFuture, Inbound, Transport, TransportError, MAX_FRAME};
use iroh::address_lookup::MemoryLookup;
use iroh::endpoint::{presets, Connection, RecvStream, SendStream};
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMode, RelayUrl, SecretKey};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

/// The protocol name on the wire.
pub const ALPN: &[u8] = b"firl/1";

/// How long one exchange may take, connecting included.
pub const EXCHANGE_TIMEOUT: Duration = Duration::from_secs(15);

/// One of the public relays iroh's makers (n0) run for testing: the European
/// one. **Dev only** (ADR 0040): they see which phones talk and from where,
/// never what is said, and promise no uptime. One fixed relay, not their
/// whole set, because a phone's relay is part of its signed endpoint cert.
#[cfg(feature = "dev")]
pub fn public_test_relay() -> String {
    format!(
        "https://{}/",
        iroh::defaults::prod::EU_RELAY_HOSTNAME.trim_end_matches('.')
    )
}

/// Why the endpoint couldn't start.
#[derive(Debug)]
pub struct BindError(pub String);

impl std::fmt::Display for BindError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "couldn't start the network endpoint: {}", self.0)
    }
}

impl std::error::Error for BindError {}

/// Where incoming exchanges go; set once the app has built its driver.
#[derive(Clone, Default)]
pub struct InboundSlot(Arc<OnceLock<Arc<dyn Inbound>>>);

impl InboundSlot {
    /// Starts answering incoming exchanges with `inbound`.
    pub fn set(&self, inbound: Arc<dyn Inbound>) {
        let _ = self.0.set(inbound);
    }
}

/// An iroh endpoint carrying firl packets.
pub struct IrohNet {
    endpoint: Endpoint,
    lookup: MemoryLookup,
    connections: Mutex<HashMap<EndpointId, Connection>>,
}

impl IrohNet {
    /// A new random endpoint key, to keep in the phone's database.
    pub fn new_secret() -> [u8; 32] {
        SecretKey::generate().to_bytes()
    }

    /// Starts the endpoint with `secret` and (optionally) `relay`, and
    /// starts accepting connections. Must run inside a tokio runtime.
    /// `bind`: a local socket address to listen on, if a fixed one is wanted.
    pub async fn bind(
        secret: [u8; 32],
        relay: Option<&str>,
        bind: Option<SocketAddr>,
    ) -> Result<(IrohNet, InboundSlot), BindError> {
        Self::start(secret, relay, bind, false).await
    }

    /// Like [`IrohNet::bind`], but with no IP sockets at all: everything
    /// goes through `relay`, even between two phones on one computer.
    /// **Dev only:** for testing a relay.
    #[cfg(feature = "dev")]
    pub async fn bind_relay_only(
        secret: [u8; 32],
        relay: &str,
    ) -> Result<(IrohNet, InboundSlot), BindError> {
        Self::start(secret, Some(relay), None, true).await
    }

    async fn start(
        secret: [u8; 32],
        relay: Option<&str>,
        bind: Option<SocketAddr>,
        relay_only: bool,
    ) -> Result<(IrohNet, InboundSlot), BindError> {
        let relay_mode = match relay {
            Some(url) => {
                let url: RelayUrl = url.parse().map_err(|e| BindError(format!("{e}")))?;
                RelayMode::Custom(url.into())
            }
            None => RelayMode::Disabled,
        };
        let lookup = MemoryLookup::new();
        let mut builder = Endpoint::builder(presets::Minimal)
            .secret_key(SecretKey::from_bytes(&secret))
            .alpns(vec![ALPN.to_vec()])
            .relay_mode(relay_mode)
            .address_lookup(lookup.clone());
        if let Some(addr) = bind {
            builder = builder
                .bind_addr(addr)
                .map_err(|e| BindError(format!("{e}")))?;
        }
        if relay_only {
            builder = builder.clear_ip_transports();
        }
        let endpoint = builder
            .bind()
            .await
            .map_err(|e| BindError(format!("{e}")))?;
        let slot = InboundSlot::default();
        tokio::spawn(accept_loop(endpoint.clone(), slot.clone()));
        Ok((
            IrohNet {
                endpoint,
                lookup,
                connections: Mutex::new(HashMap::new()),
            },
            slot,
        ))
    }

    /// This endpoint's id (to certify in an `EndpointCert`).
    pub fn endpoint_id(&self) -> [u8; 32] {
        *self.endpoint.id().as_bytes()
    }

    /// The local socket addresses the endpoint listens on.
    pub fn local_addrs(&self) -> Vec<SocketAddr> {
        self.endpoint.bound_sockets()
    }

    /// Tells the endpoint a direct address for a peer (same LAN, tests).
    pub fn add_direct(&self, endpoint: [u8; 32], addr: SocketAddr) {
        if let Ok(id) = EndpointId::from_bytes(&endpoint) {
            self.lookup
                .add_endpoint_info(EndpointAddr::new(id).with_ip_addr(addr));
        }
    }

    /// Waits until the endpoint is connected to its relay (if any).
    pub async fn online(&self) {
        self.endpoint.online().await;
    }

    /// Closes the endpoint.
    pub async fn close(&self) {
        self.endpoint.close().await;
    }

    async fn connection(&self, to: &Address) -> Result<Connection, TransportError> {
        let id = EndpointId::from_bytes(&to.endpoint)
            .map_err(|e| TransportError::Unreachable(format!("bad endpoint id: {e}")))?;
        if let Some(c) = self.connection_cached(&id) {
            return Ok(c);
        }
        let mut addr = EndpointAddr::new(id);
        if let Some(url) = to.relay.as_deref().and_then(|u| u.parse::<RelayUrl>().ok()) {
            addr = addr.with_relay_url(url);
        }
        let conn = self
            .endpoint
            .connect(addr, ALPN)
            .await
            .map_err(|e| TransportError::Unreachable(format!("{e}")))?;
        self.connections
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id, conn.clone());
        Ok(conn)
    }

    fn connection_cached(&self, id: &EndpointId) -> Option<Connection> {
        let mut map = self.connections.lock().unwrap_or_else(|e| e.into_inner());
        match map.get(id) {
            Some(c) if c.close_reason().is_none() => Some(c.clone()),
            Some(_) => {
                map.remove(id);
                None
            }
            None => None,
        }
    }

    fn forget(&self, to: &Address) {
        if let Ok(id) = EndpointId::from_bytes(&to.endpoint) {
            self.connections
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&id);
        }
    }

    async fn exchange_once(
        &self,
        to: &Address,
        cert: &[u8],
        request: &[u8],
    ) -> Result<Vec<u8>, TransportError> {
        let conn = self.connection(to).await?;
        let broken = |e: &dyn std::fmt::Display| TransportError::Broken(e.to_string());
        let (mut send, mut recv) = conn.open_bi().await.map_err(|e| broken(&e))?;
        write_frame(&mut send, cert).await?;
        write_frame(&mut send, request).await?;
        send.finish().map_err(|e| broken(&e))?;
        read_frame(&mut recv).await
    }
}

impl Transport for IrohNet {
    fn request<'a>(
        &'a self,
        to: &'a Address,
        cert: Vec<u8>,
        request: Vec<u8>,
    ) -> BoxFuture<'a, Result<Vec<u8>, TransportError>> {
        Box::pin(async move {
            let attempt =
                tokio::time::timeout(EXCHANGE_TIMEOUT, self.exchange_once(to, &cert, &request))
                    .await;
            match attempt {
                Ok(Ok(answer)) => Ok(answer),
                // A cached connection may have died quietly: try a fresh one.
                Ok(Err(TransportError::Broken(_))) => {
                    self.forget(to);
                    tokio::time::timeout(EXCHANGE_TIMEOUT, self.exchange_once(to, &cert, &request))
                        .await
                        .map_err(|_| TransportError::Unreachable("timed out".into()))?
                }
                Ok(Err(e)) => {
                    self.forget(to);
                    Err(e)
                }
                Err(_) => {
                    self.forget(to);
                    Err(TransportError::Unreachable("timed out".into()))
                }
            }
        })
    }
}

async fn write_frame(send: &mut SendStream, frame: &[u8]) -> Result<(), TransportError> {
    if frame.len() > MAX_FRAME {
        return Err(TransportError::Broken("frame too large".into()));
    }
    let len = (frame.len() as u32).to_be_bytes();
    send.write_all(&len)
        .await
        .map_err(|e| TransportError::Broken(e.to_string()))?;
    send.write_all(frame)
        .await
        .map_err(|e| TransportError::Broken(e.to_string()))
}

async fn read_frame(recv: &mut RecvStream) -> Result<Vec<u8>, TransportError> {
    let mut len = [0u8; 4];
    recv.read_exact(&mut len)
        .await
        .map_err(|e| TransportError::Broken(e.to_string()))?;
    let len = u32::from_be_bytes(len) as usize;
    if len > MAX_FRAME {
        return Err(TransportError::Broken("frame too large".into()));
    }
    let mut buf = vec![0u8; len];
    recv.read_exact(&mut buf)
        .await
        .map_err(|e| TransportError::Broken(e.to_string()))?;
    Ok(buf)
}

async fn accept_loop(endpoint: Endpoint, slot: InboundSlot) {
    while let Some(incoming) = endpoint.accept().await {
        let slot = slot.clone();
        tokio::spawn(async move {
            let Ok(conn) = incoming.await else {
                return;
            };
            let remote = *conn.remote_id().as_bytes();
            while let Ok((mut send, mut recv)) = conn.accept_bi().await {
                let slot = slot.clone();
                tokio::spawn(async move {
                    let frames = tokio::time::timeout(EXCHANGE_TIMEOUT, async {
                        let cert = read_frame(&mut recv).await?;
                        let request = read_frame(&mut recv).await?;
                        Ok::<_, TransportError>((cert, request))
                    })
                    .await;
                    let Ok(Ok((cert, request))) = frames else {
                        return;
                    };
                    let Some(inbound) = slot.0.get().cloned() else {
                        return;
                    };
                    // The node's work is short and never waits on the network.
                    let answer = tokio::task::spawn_blocking(move || {
                        inbound.answer(remote, &cert, &request)
                    })
                    .await
                    .ok()
                    .flatten();
                    if let Some(answer) = answer {
                        if write_frame(&mut send, &answer).await.is_ok() {
                            let _ = send.finish();
                            // Let the answer reach the caller before the
                            // stream is dropped.
                            let _ = send.stopped().await;
                        }
                    }
                });
            }
        });
    }
}
