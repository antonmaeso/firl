# firl-ports

> The interfaces ("ports") the firl core uses to reach the outside world, plus dev/test adapters.

**Consensus-critical:** no
(Adapters can be swapped as long as they pass the port's contract tests.)

## Purpose
Keeps the engine and rules sans-IO: they ask a port for a signature, storage
or the network, and each platform plugs in its own adapter
(`docs/architecture/ports.md`).

## Responsibilities
- `DeviceSigner`: the phone's hardware identity key (implemented).
- `SoftwareSigner`: an in-memory `DeviceSigner` for tests, simulators and emulators (feature `dev` only).
- `Store` and `MemoryStore`; `Transport` / `Inbound` (ADR 0033).
- Byte pipes (roadmap 2.2, ADR 0044): the `BytePipe` port (a Bluetooth-like ordered channel of small chunks), the framing that carries `Transport` exchanges over it (`PipeTransport`, `serve_pipe`), and an in-memory pipe for tests.
- `WakeSender` (roadmap 2.4, ADR 0046): asking the wake-up server to wake a contact with their sealed token; `MemoryWakeSender` for tests.
- Later: `Discovery`, `Clock`, `Rng` and their in-memory adapters.
- `Directory` and `MemoryDirectory` (roadmap 2.5, ADR 0047): a public directory of small opaque values in 32-byte slots, where recovered phones are found.
- Later: `WakeSender`, `Clock`, `Rng` and their in-memory adapters.

**Not responsible for:**
- Real hardware adapters (Kotlin `:platform-android`, Swift on iPhone).
- Deciding what's valid (`firl-crypto`, later `firl-rules`).

## Public API
- `trait DeviceSigner: Send + Sync { fn public_key(&self) -> PublicKey; fn sign(&self, msg) -> Result<Signature, SignError>; }`
- `SignError`: `NeedsAuth`, `Cancelled`, `KeyInvalidated`, `Unavailable`.
- `SoftwareSigner` (feature `dev`): `generate`, `from_secret`, `set_locked`.
- `trait Store: Send { get, scan(table, prefix) -> Entries, write(Batch) }` (1.7, ADR 0025); `Batch` (`put`, `delete`, `clear`, `validate`), `Op`, `Entries`, `StoreError` (`WrongKey`, `Invalid`, `Backend`).
- `MemoryStore`: in-memory `Store`; clones share data (tests, simulator).
- `store_contract::check_store` (feature `contract`): the contract every `Store` adapter runs.
- `trait Transport: Send + Sync { request(to: &Address, cert, request) -> BoxFuture<Result<Vec<u8>, TransportError>> }` and `trait Inbound { answer(endpoint, cert, request) -> Option<Vec<u8>> }` (fast track, ADR 0033): one request and one answer per exchange, the caller's cert frame first; `Address { endpoint, relay }`, `TransportError` (`Unreachable`, `Broken`), `BoxFuture`, `MAX_FRAME` (1 MiB). `Inbound` is implemented for `Arc<I>`.
- Byte pipes (ADR 0044): `trait BytePipe: Send { mtu, send(chunk ≤ mtu), recv -> Option<chunk>, close }`, `PipeError` (`Closed`, `ChunkTooLarge`, `Link`); `trait PipeDialer { open(to) -> Box<dyn BytePipe> }`; `PipeTransport<D>` (the `Transport`, one pipe per exchange); `exchange(pipe, cert, request)` (caller side) and `serve_pipe(pipe, peer, inbound) -> Served` (answerer side; `FrameError`: `NotFirl`, `TooLarge`, `Ended`, `Pipe`); `PIPE_PREAMBLE` (`firl/1`). For tests: `memory_pipe(mtu)` (`MemoryPipe`), `MemoryPipeNet` (`new(mtu)`, `listen`, `leave`, `transport(me)`; `MemoryDialer`).
- `pipe_contract::check_pipe` (feature `contract`): the contract every `BytePipe` adapter runs.
- `trait WakeSender: Send + Sync { wake(sealed: &[u8]) -> BoxFuture<Result<(), WakeError>> }` (ADR 0046), implemented for `Arc<W>`; `WakeError` (`Gone`, `Refused`, `Limited`, `Unavailable`); `MemoryWakeSender` (`new`, `sent`, `answer`): remembers tokens, answers as told.
- Directory (ADR 0047): `trait Directory: Send + Sync { publish(slot, value) -> BoxFuture<Result<(), DirectoryError>>, lookup(slot) -> BoxFuture<Result<Vec<Vec<u8>>, DirectoryError>> }` (implemented for `Arc<D>`), `Slot` (`[u8; 32]`), `MAX_DIRECTORY_VALUE` (990), `DirectoryError` (`Unreachable`, `TooLarge`); `MemoryDirectory` (`new`, `set_offline`, `plant`: clones share data, keeps the last 4 values per slot); `directory_contract::check_directory(&d, salt)` (feature `contract`).

## Commands / events
None.

## Ports
- **Uses:** none.
- **Implements:** `DeviceSigner` (`SoftwareSigner`, dev only), `Store` (`MemoryStore`), `Transport` over any `PipeDialer` (`PipeTransport`), `BytePipe` (`MemoryPipe`, tests), `PipeDialer` (`MemoryDialer`, tests), `Directory` (`MemoryDirectory`, tests), `WakeSender` (`MemoryWakeSender`, tests).

## Depends on / used by
- **Depends on:** `firl-types`. External, only with `dev`: `p256` 0.14 (signing), `getrandom` 0.4 (OS randomness). Dev: `firl-crypto` (contract tests).
- **Used by:** `firl-prototype` (with `dev`), `firl-store-sqlcipher` (`Store`; `contract` in its tests), `firl-net-iroh` (`Transport`, `Inbound`), `firl-node` (all ports, `WakeSender` in its driver; `MemoryPipeNet` and `MemoryDirectory` in its tests); `firl-net-iroh` also implements `Directory`.

## Depends on / used by
- **Depends on:** `firl-types`. External, only with `dev`: `p256` 0.14 (signing), `getrandom` 0.4 (OS randomness). Dev: `firl-crypto` (contract tests).

## Invariants & security guarantees
- `SoftwareSigner` and its key code compile only with the `dev` feature; release builds must not enable it (CLAUDE.md, ADR 0019 consequences).
- `SoftwareSigner` signatures are low-S and verify with `firl_crypto::verify` (`software_signer_meets_the_contract`).
- A locked signer returns `NeedsAuth` and produces no signature (contract test).
- `Debug` never prints the secret key (`debug_never_shows_the_secret`).
- `MemoryStore` meets the `Store` contract: byte-ordered prefix scans, per-table isolation, all-or-nothing batches, data kept across reopen (`memory_store_meets_the_contract`).
- Byte pipes (ADR 0044): exchanges survive any MTU from 1 byte up, with chunks cut anywhere (`an_exchange_works_at_every_mtu`, `the_answerer_joins_any_split_of_the_bytes`, `the_wire_is_preamble_then_length_prefixed_frames_in_mtu_chunks`); 🔒 garbage, a frame announced over `MAX_FRAME` and a pipe closed mid-message are refused before the `Inbound` is called and without reading on (`garbage_is_refused_before_anything_else_is_read`, `an_oversize_frame_is_refused_from_its_length_alone`, `a_pipe_closed_mid_message_is_refused_unanswered`); oversize frames are never sent (`oversize_frames_are_never_sent`, `an_oversize_answer_is_refused_by_the_caller`); the answerer is told the endpoint the link authenticated, not what the caller claims (`the_answerer_is_told_who_the_link_says_is_calling`). `MemoryPipe` meets the `BytePipe` contract (`memory_pipe_meets_the_contract`).
- `MemoryDirectory` meets the `Directory` contract (`memory_directory_meets_the_contract`); values come back byte for byte, unchecked: anyone who can compute a slot can write it, so callers seal, sign and check (ADR 0047).

## Errors
`SignError`: the app should ask the user to authenticate (`NeedsAuth`), retry (`Cancelled`, `Unavailable`), or start recovery (`KeyInvalidated`).

## Testing
- Unit tests in `src/`.
- Unit tests in `src/pipe/tests.rs`: framing over in-memory pipes (MTUs 1 to 4096, odd splits, garbage, oversize, cut-off pipes, two threads waking each other).
- Contract tests: `tests/device_signer_contract.rs` (`check_contract`, run for every Rust adapter); `tests/store_contract.rs` (`MemoryStore`, feature `contract`); `tests/pipe_contract.rs` (`MemoryPipe`, feature `contract`); `tests/directory_contract.rs` (`MemoryDirectory`, feature `contract`).
- Run: `cd core && cargo nextest run -p firl-ports --features dev,contract`.

## Related flows & ADRs
- Flows: `docs/architecture/flows/meeting.md` (DeviceSigner signs the MetCert).
- Flows: `docs/architecture/flows/sync-catch-up.md` (sync over a `Transport`, also over a byte pipe).
- Flows: `docs/architecture/flows/recovery-qr.md` (the `Directory`).
- ADRs: 0002, 0013, 0019, 0025, 0033, 0044, 0047.
