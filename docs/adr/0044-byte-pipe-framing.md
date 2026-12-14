# ADR 0044: Exchanges over a byte pipe (Bluetooth), framed in `firl-ports`

- **Status:** accepted (roadmap 2.2; accepted by the user 2026-12-14)
- **Date:** 2026-12-14
- **Consensus-critical:** no. No record, frame kind, signed bytes or rule changes; the packets are ADR 0033's kind 16 `Packet`s, byte for byte. Only how they are carried over a new kind of link. The protocol version stays 1.

## Context
Roadmap 2.2 asks for a `Transport` over Bluetooth (a "byte pipe"), with an
in-memory one for tests, so phones next to each other can sync without the
internet. The Bluetooth link itself (spike S4, Android) comes later. A BLE
GATT characteristic or L2CAP channel gives an ordered stream of small chunks
(20 bytes with the smallest ATT MTU, a few hundred at best), not QUIC
streams: no per-exchange streams, no ALPN, no peer authentication of its own,
and chunk sizes that cut every frame into pieces. The sync above it
(`firl-node`'s `Driver`, ADR 0033) must not change.

## Decision
1. **Where:** a `pipe` module in `firl-ports` (non-consensus, no new
   dependencies): the `BytePipe` port (`mtu`, `send` one chunk of at most
   the MTU, `recv` the next chunk or `None` once closed, `close`), a
   `PipeDialer` that opens a pipe to an `Address`, `PipeTransport` (the
   `Transport` over any dialer) and `serve_pipe` (answers one incoming pipe
   with an `Inbound`). The platform adapter (Kotlin/Swift, through the FFI)
   only has to move chunks.
2. **One pipe per exchange,** as one QUIC stream per exchange (ADR 0033 §3).
   The caller writes the 6-byte preamble `firl/1` (as the ALPN), then the
   cert frame and the request frame; the answerer writes the answer frame
   and closes the pipe. No answer: the pipe closes unanswered and the caller
   sees `TransportError::Broken`, as over iroh. Each frame is
   `length (u32 big-endian, ≤ 1 MiB) ‖ frame`, the same bytes as on a QUIC
   stream. Pipes have no half-close (L2CAP has none), so nothing waits for
   one.
3. **Fragmentation:** the sender cuts the whole byte string into chunks of at
   most the MTU wherever they fall; the receiver joins chunks and reads exact
   byte counts. No per-chunk header: the pipe is ordered and reliable, and a
   link that can lose or reorder chunks must hide that or close the pipe.
4. **Refusals, before reading on:** first bytes other than the preamble
   (garbage), a length over `MAX_FRAME` (refused from the length alone, before
   any allocation or read), a pipe closed mid-message. The `Inbound` is not
   called for any of them. Frames too large to send are never sent.
5. **Who is calling is the link's job.** `serve_pipe` takes the peer's
   endpoint id from the adapter, which must have authenticated the link (as
   QUIC does for iroh); the node then checks, as always, that the cert is a
   contact's and names that endpoint. An adapter that can't say who is at
   the other end mustn't offer pipes.
6. **Timeouts are the link's job too:** a real pipe fails `recv` after an
   idle timeout of its own; the port stays free of clocks and runtimes.
7. **For tests:** `memory_pipe(mtu)` (two connected ends) and
   `MemoryPipeNet` (phones listen with their `Inbound`; each exchange runs a
   fresh pipe, the answerer inside the caller's future, so tests need no
   executor and every run is the same). A `BytePipe` contract
   (`pipe_contract::check_pipe`, feature `contract`) for every adapter.

## Alternatives considered
- **A new crate (`firl-net-pipe`):** one more boundary for ~400 lines with no
  dependencies; `firl-ports` already holds the port traits and their
  in-memory adapters (`MemoryStore`).
- **In `firl-protocol`:** it is consensus-critical; carrying bytes isn't.
- **One long-lived pipe, many exchanges with ids:** fewer link set-ups on
  Bluetooth, but needs multiplexing and both sides calling on one pipe. Left
  until spike S4 measures what opening an L2CAP channel costs (K80).
- **Per-chunk headers (sequence numbers, checksums):** only needed over an
  unreliable link; BLE's link layer already retransmits and checks, and
  every frame inside is signed or sealed.
- **A smaller `MAX_FRAME` for Bluetooth:** a sync answer must fit either
  link; 1 MiB at BLE speeds is slow but correct, and splitting answers would
  change the sync protocol.

## Consequences
- Good: sync, pokes, Olm messages and the dev meeting run unchanged over
  any pipe; the Bluetooth adapter only moves chunks; strangers get nothing,
  as over iroh.
- Bad / costs: a link set-up per exchange; the security of "who is calling"
  rests on the Bluetooth adapter authenticating the link (roadmap 2.3's Noise
  handshake, or a later ADR), so no real Bluetooth adapter can ship before
  that.
- Follow-up: the Bluetooth adapter (S4, Phase 3) with link authentication;
  K80.

## Affected modules, flows and docs
- Modules: `firl-ports` (new `pipe` module, `pipe_contract`), `firl-node` (tests only).
- Flows: `docs/architecture/flows/sync-catch-up.md`.
- Protocol docs: `docs/protocol/wire-format.md` (byte pipes).
