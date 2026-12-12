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

## Commands / events
None.

## Ports
- **Uses:** none.
- **Implements:** `DeviceSigner` (`SoftwareSigner`, dev only).

## Depends on / used by
- **Depends on:** `firl-types`. External, only with `dev`: `p256` 0.14 (signing), `getrandom` 0.4 (OS randomness). Dev: `firl-crypto` (contract tests).
- **Used by:** `firl-prototype` (with `dev`).

## Invariants & security guarantees
- `SoftwareSigner` and its key code compile only with the `dev` feature; release builds must not enable it (CLAUDE.md, ADR 0019 consequences).
- `SoftwareSigner` signatures are low-S and verify with `firl_crypto::verify` (`software_signer_meets_the_contract`).
- A locked signer returns `NeedsAuth` and produces no signature (contract test).
- `Debug` never prints the secret key (`debug_never_shows_the_secret`).

## Errors
`SignError`: the app should ask the user to authenticate (`NeedsAuth`), retry (`Cancelled`, `Unavailable`), or start recovery (`KeyInvalidated`).

## Testing
- Unit tests in `src/`.
- Contract tests: `tests/device_signer_contract.rs` (`check_contract`, run for every Rust adapter).
- Run: `cd core && cargo nextest run -p firl-ports --features dev`.

## Related flows & ADRs
- Flows: `docs/architecture/flows/meeting.md` (DeviceSigner signs the MetCert).
- ADRs: 0002, 0013, 0019.
