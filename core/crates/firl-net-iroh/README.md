# firl-net-iroh

> The iroh (QUIC) adapter for the `Transport` port: phones reach each other directly or through the user's own relay.

**Consensus-critical:** no (carries opaque frames; what they mean and who may send them is checked by `firl-node` and the core crates)

## Purpose
Fast track A.3 (ADR 0033): two real devices must exchange firl packets
across the internet. iroh gives QUIC with hole punching and a fallback relay
(`iroh-relay`, self-hosted: the user's Raspberry Pi during the fast track).

## Responsibilities
- `IrohNet`: an iroh endpoint with ALPN `firl/1`, the configured relay only
  (n0's address lookup off, its public relays only in dev builds), a connection cache.
- `Transport::request`: one bidirectional stream per exchange: caller's
  cert frame, request frame, answer frame, each `u32` big-endian length
  (≤ 1 MiB) then the bytes; 15 s timeout; one retry on a broken cached
  connection.
- Accepting: every stream's two frames go to the `Inbound` set in the
  `InboundSlot`, with the endpoint id the QUIC handshake authenticated.

- `MainlineDirectory` (roadmap 2.5, ADR 0047): the `Directory` port over the Mainline DHT (BEP 44 mutable items; the item's Ed25519 key is seeded with the slot, salt `firl/1`, `seq` the time and above what's there). `public()` joins through Mainline's usual bootstrap nodes, `with_bootstrap(nodes)` through others (e.g. the user's relay machine), `local(nodes)` on localhost for tests.

**Not responsible for:** deciding whom to answer (the `Inbound`, i.e.
`firl-node`), certifying the endpoint key (`EndpointCert`, signed by the
identity key), storing the endpoint secret (the app keeps it with its data),
Bluetooth (roadmap 2.2).

## Public API
- `IrohNet::bind(secret, relay, bind_addr) -> (IrohNet, InboundSlot)`, `IrohNet::bind_relay_only(secret, relay)` (feature `dev` only: no IP sockets, everything through the relay), `public_test_relay()` (feature `dev` only, ADR 0040), `IrohNet::new_secret()`, `endpoint_id()`, `local_addrs()`, `add_direct(endpoint, addr)`, `online()`, `close()`; implements `Transport`.
- `InboundSlot::set(Arc<dyn Inbound>)`: start answering (set once the driver exists).
- `ALPN`, `EXCHANGE_TIMEOUT`, `BindError`.
- `MainlineDirectory::{public, with_bootstrap, local}`; implements `Directory`.

## Commands / events
None.

## Ports
- **Implements:** `Transport` (and calls an `Inbound`), `Directory`.

## Depends on / used by
- **Depends on:** `firl-ports`; external: `iroh` 1.7 (QUIC, relays), `tokio`, `mainline` 8 (the Mainline DHT, feature `async` only), `futures-lite` 2 (reading its streams). Dev: `mainline`'s local `Testnet`.
- **Used by:** `firl-cli` (through `firl-node`'s driver); `firl-node`'s tests.

## Invariants & security guarantees
- The endpoint id handed to `Inbound` is the QUIC-authenticated one, never a claimed one (`a_request_gets_its_answer_and_the_caller_is_authenticated`).
- Frames over 1 MiB are refused before allocating.
- A relay-only endpoint never connects directly (`a_relay_only_phone_never_connects_directly`); dev builds only.
- No relay or lookup service other than the configured relay is contacted by the transport. The directory talks to DHT nodes only (no company service): it publishes and looks up only the sealed values `firl-node` hands it (ADR 0047).

## Errors
`TransportError::Unreachable` (no address, relay down, timeout) or `Broken` (stream failed, no answer). `BindError` at start-up.

## Testing
- `tests/exchange.rs`: two endpoints on localhost: answers, authenticated caller, large frames, frames over the 1 MiB limit (`a_frame_over_the_limit_is_never_sent`), unanswered streams, unknown endpoints.
- `tests/relay_only.rs` (feature `dev`): a relay-only endpoint has no IP sockets and ignores direct addresses. Traffic through a real relay is manual (N9).
- `tests/dht.rs`: `MainlineDirectory` on a local 10-node DHT (`mainline::Testnet`): the `Directory` contract, and one client finding what another published.
- `firl-node/tests/iroh.rs`: two phones meet and chat over real iroh connections; a recovered phone is found through the local DHT and chats again.
- Run: `cd core && cargo nextest run -p firl-net-iroh` and `cargo nextest run -p firl-node --features dev`.

## Related flows & ADRs
- Flows: `docs/architecture/flows/sync-catch-up.md`.
- Flows: `docs/architecture/flows/recovery-qr.md`.
- ADRs: 0033, 0047.
