# firl-cli

> `firl`: a firl phone in the terminal, for chatting between two computers through a relay (dev only).

**Consensus-critical:** no (a thin shell over `firl-node`)

## Purpose
Fast track A.4: prove the core works between real machines before there is
an app. A slice of roadmap 2.6; recovery with the words since 2.5 (ADR 0047); the
full CLI (unfriend, guardians) comes later.

## Responsibilities
- Opens (or creates) a phone in a folder (`firl_node::host::open_dev_phone`):
  software identity key and database/pickle/endpoint keys in `secrets`
  (mode 0600), SQLCipher database `firl.db`, iroh endpoint.
- Commands: `id`, `code`, `meet`, `contacts`, `direct`, `create`, `groups`,
  `add`, `say`, `read`, `sync`, `recovery <file>` (set up recovery: the 24
  words go into a new 0600 file, never on screen), `restore <file>` (on a new,
  empty `--dir`: recover from the words in the file), `find` (look in the
  directory now for contacts who moved), `quit` (`help` lists them).
- The directory: the Mainline DHT (`--dht host:port,...` for other
  bootstrap nodes, `--no-directory` for none). Once a minute it republishes
  a recovered phone's card and looks up contacts out of reach (ADR 0047).
- In the background every 2 s: delivers what waits, syncs groups contacts
  poked about, posts due acknowledgements, prints new messages. A second
  loop retries pokes and syncs that didn't get through.

**Not responsible for:** anything a release build needs. It is dev-only
throughout (software keys in a file, pasted codes instead of meeting in
person).
- Three Amigos (ADR 0063): `friends <contact#>...`, `vouch <new#|last> <lost#>`, `lost`, `vouchers <friend#>...`, `ask`; dev only `later <hours>` (moves this phone's clock on).
- Meeting by touch, by hand (ADR 0045): `touch`, `touched <hex>`, `emoji`, `confirm`.
- A recovery friend (ADR 0069), dev only: `pieces <modulus>`, `piece <id> <answer>`, `help <contact#>`. The friend's RSA key stays outside this program; dev builds take one no chip vouches for. `scripts/maestro-peer.py` drives these for `e2e/one-phone/recovery-friends.yaml`.
- Dev: `needed <1|2|3>` (ADR 0066): how many friends must vouch on this terminal phone.

## Public API
The `firl` binary: `firl --dir <folder> [--relay <url>] [--relay-only] [--bind <ip:port>] [--dht <host:port,...> | --no-directory]`.
`--relay-only` never connects directly, to prove a relay works.

## Commands / events
The terminal commands above, and `testcode` with the feature `test-codes`
(ADR 0034; only with `--profile testing`).

## Ports
- **Uses:** everything through `firl-node` (`host`): `DeviceSigner` (software), `Store` (SQLCipher), `Transport` (iroh), `Directory` (Mainline DHT).

## Depends on / used by
- **Depends on:** `firl-node` (features `dev`, `host`); external: `tokio`.
- **Used by:** people testing (see `docs/running.md` §4).

## Invariants & security guarantees
- Never prints message content other than to its own user, and never keys or recovery words: `recovery` writes them to a new file only its user can read (it refuses an existing file), and `restore` reads them from one.
- Dev only: must never be packaged for users (K26: keys not hardware-protected).

## Errors
Each failed command prints `! <reason>` (from `NodeError`) and the prompt continues.

## Testing
- Manual: `docs/manual-testing.md` cases N1–N9 (two computers), R1–R5 (recovery and discovery).
- The node underneath is tested in `firl-node/tests` (in-memory and iroh).
- Driven by the Maestro flows (`docs/testing.md`).

## Related flows & ADRs
- Flows: `docs/architecture/flows/sync-catch-up.md`.
- Flows: `docs/architecture/flows/recovery-qr.md`.
- ADRs: 0045, 0063, 0066, 0069, 0033, 0047.
