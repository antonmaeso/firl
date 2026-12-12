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
- Later: `Store`, `Transport`, `Discovery`, `WakeSender`, `Clock`, `Rng` and their in-memory adapters.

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

## Commands / events
None.

## Ports
- **Uses:** none.
- **Implements:** `DeviceSigner` (`SoftwareSigner`, dev only), `Store` (`MemoryStore`).

## Depends on / used by
- **Depends on:** `firl-types`. External, only with `dev`: `p256` 0.14 (signing), `getrandom` 0.4 (OS randomness). Dev: `firl-crypto` (contract tests).
- **Used by:** `firl-prototype` (with `dev`), `firl-store-sqlcipher` (`Store`; `contract` in its tests).

## Invariants & security guarantees
- `SoftwareSigner` and its key code compile only with the `dev` feature; release builds must not enable it (CLAUDE.md, ADR 0019 consequences).
- `SoftwareSigner` signatures are low-S and verify with `firl_crypto::verify` (`software_signer_meets_the_contract`).
- A locked signer returns `NeedsAuth` and produces no signature (contract test).
- `Debug` never prints the secret key (`debug_never_shows_the_secret`).
- `MemoryStore` meets the `Store` contract: byte-ordered prefix scans, per-table isolation, all-or-nothing batches, data kept across reopen (`memory_store_meets_the_contract`).

## Errors
`SignError`: the app should ask the user to authenticate (`NeedsAuth`), retry (`Cancelled`, `Unavailable`), or start recovery (`KeyInvalidated`).

## Testing
- Unit tests in `src/`.
- Contract tests: `tests/device_signer_contract.rs` (`check_contract`, run for every Rust adapter); `tests/store_contract.rs` (`MemoryStore`, feature `contract`).
- Run: `cd core && cargo nextest run -p firl-ports --features dev,contract`.

## Related flows & ADRs
- Flows: `docs/architecture/flows/meeting.md` (DeviceSigner signs the MetCert).
- ADRs: 0002, 0013, 0019.
