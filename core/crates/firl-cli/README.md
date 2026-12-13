# firl-cli

> `firl`: a firl phone in the terminal, for chatting between two computers through a relay (dev only).

**Consensus-critical:** no (a thin shell over `firl-node`)

## Purpose
Fast track A.4: prove the core works between real machines before there is
an app. A slice of roadmap 2.6; the full CLI (recovery, unfriend, guardians)
comes later.

## Responsibilities
- Opens (or creates) a phone in a folder (`firl_node::host::open_dev_phone`):
  software identity key and database/pickle/endpoint keys in `secrets`
  (mode 0600), SQLCipher database `firl.db`, iroh endpoint.
- Commands: `id`, `code`, `meet`, `contacts`, `direct`, `create`, `groups`,
  `add`, `say`, `read`, `sync`, `quit` (`help` lists them).
- In the background every 2 s: delivers what waits, syncs groups contacts
  poked about, posts due acknowledgements, prints new messages. A second
  loop retries pokes and syncs that didn't get through.

**Not responsible for:** anything a release build needs. It is dev-only
throughout (software keys in a file, pasted codes instead of meeting in
person).

## Public API
The `firl` binary: `firl --dir <folder> [--relay <url>] [--relay-only] [--bind <ip:port>]`.
`--relay-only` never connects directly, to prove a relay works.

## Commands / events
The terminal commands above, and `testcode` with the feature `test-codes`
(ADR 0034; only with `--profile testing`).

## Ports
- **Uses:** everything through `firl-node` (`host`): `DeviceSigner` (software), `Store` (SQLCipher), `Transport` (iroh).

## Depends on / used by
- **Depends on:** `firl-node` (features `dev`, `host`); external: `tokio`.
- **Used by:** people testing (see `docs/running.md` §4).

## Invariants & security guarantees
- Never prints message content other than to its own user, and never keys.
- Dev only: must never be packaged for users (K26: keys not hardware-protected).

## Errors
Each failed command prints `! <reason>` (from `NodeError`) and the prompt continues.

## Testing
- Manual: `docs/manual-testing.md` cases N1–N9 (two computers).
- The node underneath is tested in `firl-node/tests` (in-memory and iroh).

## Related flows & ADRs
- Flows: `docs/architecture/flows/sync-catch-up.md`.
- ADRs: 0033.
