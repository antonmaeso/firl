//! Byte pipes: firl exchanges over an ordered stream of small chunks
//! (roadmap 2.2, ADR 0044).
//!
//! A [`BytePipe`] is what a Bluetooth link gives: an ordered, reliable
//! channel between two phones that carries chunks of at most
//! [`mtu`](BytePipe::mtu) bytes (a BLE GATT characteristic or an L2CAP
//! channel). This module puts the same exchange as over iroh (ADR 0033) on
//! top of it, so the driver and the sync above it don't change:
//!
//! - One pipe per exchange. The caller writes [`PIPE_PREAMBLE`], then the
//!   cert frame and the request frame, each `length (u32 big-endian,
//!   ≤ MAX_FRAME) ‖ frame`; the answerer writes the answer frame the same
//!   way and closes the pipe. No answer: the pipe is closed unanswered.
//! - The bytes are cut into chunks of at most the MTU wherever they fall
//!   (inside a length too) and joined again on the other side.
//! - Anything else is refused at once, before reading further: other bytes
//!   than the preamble, a length over [`MAX_FRAME`], a pipe closed in the
//!   middle of a frame.
//!
//! [`PipeTransport`] is the [`Transport`] over any [`PipeDialer`];
//! [`serve_pipe`] answers one incoming pipe with an [`Inbound`]. The
//! in-memory pipe ([`memory_pipe`], [`MemoryPipeNet`]) is for tests.

use crate::transport::{Address, BoxFuture, Inbound, Transport, TransportError, MAX_FRAME};
use std::collections::{HashMap, VecDeque};
use std::future::{poll_fn, Future};
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll, Waker};

/// The first bytes the caller writes on a pipe: firl, protocol version 1
/// (the same name as the iroh ALPN). Anything else is not a firl caller.
pub const PIPE_PREAMBLE: &[u8; 6] = b"firl/1";

/// Why a pipe operation failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PipeError {
    /// The pipe is closed: either side closed it, or the link dropped.
    Closed,
    /// A chunk longer than the pipe's MTU was given to `send`.
    ChunkTooLarge {
        /// The chunk's length.
        len: usize,
        /// The pipe's MTU.
        mtu: usize,
    },
    /// The link failed otherwise (radio off, timed out).
    Link(String),
}

impl std::fmt::Display for PipeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PipeError::Closed => f.write_str("pipe closed"),
            PipeError::ChunkTooLarge { len, mtu } => {
                write!(f, "chunk of {len} bytes over the pipe's MTU of {mtu}")
            }
            PipeError::Link(e) => write!(f, "link failed: {e}"),
        }
    }
}

impl std::error::Error for PipeError {}

/// An ordered, reliable channel between two phones carrying small chunks
/// (a Bluetooth link). One pipe carries one exchange.
///
/// Contract (checked by `pipe_contract::check_pipe`, feature `contract`):
/// - chunks arrive whole, in the order sent, none lost or repeated (a link
///   that can lose or reorder data must hide that, or close the pipe);
/// - `send` refuses a chunk longer than [`mtu`](BytePipe::mtu);
/// - after either side's [`close`](BytePipe::close), the other side still
///   receives what was sent before, then `recv` returns `None`, and `send`
///   fails with [`PipeError::Closed`] on both sides;
/// - a pipe given to [`serve_pipe`] was opened by the endpoint it names:
///   the link authenticated it (as QUIC does for iroh). An adapter that
///   can't say who is at the other end mustn't offer one;
/// - a real link fails `recv` with [`PipeError::Link`] after an idle
///   timeout of its own; nothing above it waits with a timer.
pub trait BytePipe: Send {
    /// The largest chunk `send` takes, at least 1.
    fn mtu(&self) -> usize;

    /// Sends one chunk of at most [`mtu`](BytePipe::mtu) bytes.
    fn send<'a>(&'a mut self, chunk: &'a [u8]) -> BoxFuture<'a, Result<(), PipeError>>;

    /// The next chunk, or `None` once the pipe is closed and everything sent
    /// before was received.
    fn recv(&mut self) -> BoxFuture<'_, Result<Option<Vec<u8>>, PipeError>>;

    /// Closes the pipe, for both directions. Closing twice is fine.
    fn close(&mut self);
}

/// Opens pipes to other phones (the Bluetooth adapter, or
/// [`MemoryPipeNet`] in tests).
pub trait PipeDialer: Send + Sync {
    /// A new pipe to `to`, or [`TransportError::Unreachable`].
    fn open<'a>(
        &'a self,
        to: &'a Address,
    ) -> BoxFuture<'a, Result<Box<dyn BytePipe>, TransportError>>;
}

/// Why reading or writing frames on a pipe failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FrameError {
    /// The caller's first bytes weren't [`PIPE_PREAMBLE`].
    NotFirl,
    /// A frame longer than [`MAX_FRAME`] was announced or given to send.
    TooLarge(usize),
    /// The pipe closed in the middle of a frame (or before it).
    Ended,
    /// The pipe failed.
    Pipe(PipeError),
}

impl std::fmt::Display for FrameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FrameError::NotFirl => f.write_str("not a firl pipe"),
            FrameError::TooLarge(n) => write!(f, "frame of {n} bytes is too large"),
            FrameError::Ended => f.write_str("pipe closed mid-message"),
            FrameError::Pipe(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for FrameError {}

impl From<PipeError> for FrameError {
    fn from(e: PipeError) -> Self {
        match e {
            PipeError::Closed => FrameError::Ended,
            e => FrameError::Pipe(e),
        }
    }
}

/// `length (u32 big-endian) ‖ frame` for each frame, after `head`.
fn encode(head: &[u8], frames: &[&[u8]]) -> Result<Vec<u8>, FrameError> {
    let mut out = head.to_vec();
    for frame in frames {
        if frame.len() > MAX_FRAME {
            return Err(FrameError::TooLarge(frame.len()));
        }
        out.extend_from_slice(&(frame.len() as u32).to_be_bytes());
        out.extend_from_slice(frame);
    }
    Ok(out)
}

/// Writes `bytes` in chunks of at most the pipe's MTU.
async fn write_chunked(pipe: &mut dyn BytePipe, bytes: &[u8]) -> Result<(), FrameError> {
    let mtu = pipe.mtu().max(1);
    for chunk in bytes.chunks(mtu) {
        pipe.send(chunk).await?;
    }
    Ok(())
}

/// Joins incoming chunks back into exact byte counts, keeping what is left
/// of a chunk for the next read.
struct Reader {
    buf: Vec<u8>,
}

impl Reader {
    fn new() -> Self {
        Reader { buf: Vec::new() }
    }

    async fn exact(&mut self, pipe: &mut dyn BytePipe, n: usize) -> Result<Vec<u8>, FrameError> {
        while self.buf.len() < n {
            match pipe.recv().await? {
                Some(chunk) => self.buf.extend_from_slice(&chunk),
                None => return Err(FrameError::Ended),
            }
        }
        let rest = self.buf.split_off(n);
        Ok(std::mem::replace(&mut self.buf, rest))
    }

    async fn frame(&mut self, pipe: &mut dyn BytePipe) -> Result<Vec<u8>, FrameError> {
        let len = self.exact(pipe, 4).await?;
        let len = u32::from_be_bytes([len[0], len[1], len[2], len[3]]) as usize;
        if len > MAX_FRAME {
            return Err(FrameError::TooLarge(len));
        }
        self.exact(pipe, len).await
    }
}

/// One exchange on an open pipe, as the caller: writes the preamble, `cert`
/// and `request`, and returns the answer frame. Closes the pipe.
pub async fn exchange(
    pipe: &mut dyn BytePipe,
    cert: &[u8],
    request: &[u8],
) -> Result<Vec<u8>, TransportError> {
    let result = async {
        let bytes = encode(PIPE_PREAMBLE, &[cert, request])?;
        write_chunked(pipe, &bytes).await?;
        Reader::new().frame(pipe).await
    }
    .await;
    pipe.close();
    result.map_err(|e| TransportError::Broken(e.to_string()))
}

/// How an incoming pipe ended when nothing went wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Served {
    /// The answer was sent.
    Answered,
    /// The [`Inbound`] gave no answer; the pipe was closed unanswered.
    Unanswered,
}

/// Answers one incoming pipe from `peer` (the endpoint the link
/// authenticated) with `inbound`, then closes it. Refuses, without calling
/// `inbound`, a pipe that doesn't start with [`PIPE_PREAMBLE`], announces a
/// frame over [`MAX_FRAME`] or closes mid-message. `inbound` runs on the
/// calling task: run this where blocking briefly is fine.
pub async fn serve_pipe(
    pipe: &mut dyn BytePipe,
    peer: [u8; 32],
    inbound: &dyn Inbound,
) -> Result<Served, FrameError> {
    let result = async {
        let mut reader = Reader::new();
        if reader.exact(pipe, PIPE_PREAMBLE.len()).await? != PIPE_PREAMBLE {
            return Err(FrameError::NotFirl);
        }
        let cert = reader.frame(pipe).await?;
        let request = reader.frame(pipe).await?;
        let Some(answer) = inbound.answer(peer, &cert, &request) else {
            return Ok(Served::Unanswered);
        };
        let bytes = encode(&[], &[&answer])?;
        write_chunked(pipe, &bytes).await?;
        Ok(Served::Answered)
    }
    .await;
    pipe.close();
    result
}

/// The [`Transport`] over byte pipes: one pipe per exchange.
pub struct PipeTransport<D> {
    dialer: D,
}

impl<D: PipeDialer> PipeTransport<D> {
    /// A transport opening its pipes with `dialer`.
    pub fn new(dialer: D) -> Self {
        PipeTransport { dialer }
    }

    /// The dialer.
    pub fn dialer(&self) -> &D {
        &self.dialer
    }
}

impl<D: PipeDialer> Transport for PipeTransport<D> {
    fn request<'a>(
        &'a self,
        to: &'a Address,
        cert: Vec<u8>,
        request: Vec<u8>,
    ) -> BoxFuture<'a, Result<Vec<u8>, TransportError>> {
        Box::pin(async move {
            if cert.len().max(request.len()) > MAX_FRAME {
                return Err(TransportError::Broken("frame too large".into()));
            }
            let mut pipe = self.dialer.open(to).await?;
            exchange(&mut *pipe, &cert, &request).await
        })
    }
}

// ---------------------------------------------------------------------------
// In memory, for tests.

#[derive(Default)]
struct Direction {
    chunks: VecDeque<Vec<u8>>,
    waker: Option<Waker>,
}

#[derive(Default)]
struct Shared {
    /// `dirs[0]`: from the first end to the second; `dirs[1]`: back.
    dirs: [Direction; 2],
    closed: bool,
}

/// One end of an in-memory [`BytePipe`] ([`memory_pipe`]). Unbounded, so
/// `send` never waits. Dropping an end closes the pipe.
pub struct MemoryPipe {
    shared: Arc<Mutex<Shared>>,
    side: usize,
    mtu: usize,
}

/// Two connected in-memory pipe ends with the given MTU (at least 1).
pub fn memory_pipe(mtu: usize) -> (MemoryPipe, MemoryPipe) {
    let shared = Arc::new(Mutex::new(Shared::default()));
    let mtu = mtu.max(1);
    (
        MemoryPipe {
            shared: shared.clone(),
            side: 0,
            mtu,
        },
        MemoryPipe {
            shared,
            side: 1,
            mtu,
        },
    )
}

impl MemoryPipe {
    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn send_now(&self, chunk: &[u8]) -> Result<(), PipeError> {
        if chunk.len() > self.mtu {
            return Err(PipeError::ChunkTooLarge {
                len: chunk.len(),
                mtu: self.mtu,
            });
        }
        let mut s = self.lock();
        if s.closed {
            return Err(PipeError::Closed);
        }
        let dir = &mut s.dirs[self.side];
        dir.chunks.push_back(chunk.to_vec());
        if let Some(w) = dir.waker.take() {
            w.wake();
        }
        Ok(())
    }

    fn poll_recv(&self, cx: &mut Context<'_>) -> Poll<Result<Option<Vec<u8>>, PipeError>> {
        let mut s = self.lock();
        let closed = s.closed;
        let dir = &mut s.dirs[1 - self.side];
        if let Some(chunk) = dir.chunks.pop_front() {
            return Poll::Ready(Ok(Some(chunk)));
        }
        if closed {
            return Poll::Ready(Ok(None));
        }
        dir.waker = Some(cx.waker().clone());
        Poll::Pending
    }

    fn close_now(&self) {
        let mut s = self.lock();
        s.closed = true;
        for dir in &mut s.dirs {
            if let Some(w) = dir.waker.take() {
                w.wake();
            }
        }
    }
}

impl BytePipe for MemoryPipe {
    fn mtu(&self) -> usize {
        self.mtu
    }

    fn send<'a>(&'a mut self, chunk: &'a [u8]) -> BoxFuture<'a, Result<(), PipeError>> {
        let result = self.send_now(chunk);
        Box::pin(std::future::ready(result))
    }

    fn recv(&mut self) -> BoxFuture<'_, Result<Option<Vec<u8>>, PipeError>> {
        Box::pin(poll_fn(move |cx| self.poll_recv(cx)))
    }

    fn close(&mut self) {
        self.close_now();
    }
}

impl Drop for MemoryPipe {
    fn drop(&mut self) {
        self.close_now();
    }
}

type ServeFuture = Pin<Box<dyn Future<Output = Result<Served, FrameError>> + Send>>;

/// The caller's end of an in-memory pipe, carrying the answerer's side with
/// it: polling this end also runs the answerer, so no executor or thread is
/// needed and every run is the same.
struct Joined {
    pipe: MemoryPipe,
    server: Option<ServeFuture>,
}

impl Joined {
    fn drive(&mut self, cx: &mut Context<'_>) {
        if let Some(server) = &mut self.server {
            if server.as_mut().poll(cx).is_ready() {
                self.server = None;
            }
        }
    }
}

impl BytePipe for Joined {
    fn mtu(&self) -> usize {
        self.pipe.mtu
    }

    fn send<'a>(&'a mut self, chunk: &'a [u8]) -> BoxFuture<'a, Result<(), PipeError>> {
        Box::pin(poll_fn(move |cx| {
            let sent = self.pipe.send_now(chunk);
            self.drive(cx);
            Poll::Ready(sent)
        }))
    }

    fn recv(&mut self) -> BoxFuture<'_, Result<Option<Vec<u8>>, PipeError>> {
        Box::pin(poll_fn(move |cx| {
            self.drive(cx);
            self.pipe.poll_recv(cx)
        }))
    }

    fn close(&mut self) {
        self.pipe.close_now();
        // The answerer sees the pipe closed and ends with it.
        self.server = None;
    }
}

#[derive(Default)]
struct World {
    phones: HashMap<[u8; 32], Arc<dyn Inbound>>,
    mtu: usize,
}

/// An in-memory "Bluetooth" between phones, for tests: each phone listens
/// with its [`Inbound`] and calls through [`MemoryPipeNet::transport`]. Every
/// exchange runs over a fresh [`memory_pipe`] with the net's MTU, through
/// the same framing as a real link; the answerer runs inside the caller's
/// future. The answerer is told the caller's real endpoint, as an
/// authenticated link would.
#[derive(Clone)]
pub struct MemoryPipeNet {
    world: Arc<Mutex<World>>,
}

impl MemoryPipeNet {
    /// An empty net whose pipes carry chunks of at most `mtu` bytes.
    pub fn new(mtu: usize) -> Self {
        MemoryPipeNet {
            world: Arc::new(Mutex::new(World {
                phones: HashMap::new(),
                mtu: mtu.max(1),
            })),
        }
    }

    fn lock(&self) -> MutexGuard<'_, World> {
        self.world.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `endpoint` comes in range and answers with `inbound`.
    pub fn listen(&self, endpoint: [u8; 32], inbound: Arc<dyn Inbound>) {
        self.lock().phones.insert(endpoint, inbound);
    }

    /// `endpoint` goes out of range: pipes to it can't be opened.
    pub fn leave(&self, endpoint: [u8; 32]) {
        self.lock().phones.remove(&endpoint);
    }

    /// The transport `me` calls others with.
    pub fn transport(&self, me: [u8; 32]) -> PipeTransport<MemoryDialer> {
        PipeTransport::new(MemoryDialer {
            net: self.clone(),
            me,
        })
    }
}

/// Opens in-memory pipes from one phone ([`MemoryPipeNet::transport`]).
pub struct MemoryDialer {
    net: MemoryPipeNet,
    me: [u8; 32],
}

impl PipeDialer for MemoryDialer {
    fn open<'a>(
        &'a self,
        to: &'a Address,
    ) -> BoxFuture<'a, Result<Box<dyn BytePipe>, TransportError>> {
        let (target, mtu) = {
            let w = self.net.lock();
            (w.phones.get(&to.endpoint).cloned(), w.mtu)
        };
        let me = self.me;
        Box::pin(async move {
            let inbound = target.ok_or(TransportError::Unreachable("out of range".into()))?;
            let (near, mut far) = memory_pipe(mtu);
            let server: ServeFuture =
                Box::pin(async move { serve_pipe(&mut far, me, &*inbound).await });
            Ok(Box::new(Joined {
                pipe: near,
                server: Some(server),
            }) as Box<dyn BytePipe>)
        })
    }
}

#[cfg(test)]
mod tests;
