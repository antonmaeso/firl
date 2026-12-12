# ADR 0025: The `Store` port, the SQLCipher adapter and saving phone state

- **Status:** accepted (2026-12-12; local, not consensus-critical)
- **Date:** 2026-12-12
- **Consensus-critical:** no

## Context
Roadmap 1.7: a `Store` trait, an SQLCipher implementation (key supplied by
the app), an in-memory one for tests; done when a kill-and-restart scenario
keeps all state. PLAN.md §8 decides SQLite + SQLCipher with a random
database key wrapped by a hardware key, and no cloud backups. Storage is
local: other phones never see its format.

## Decision
- **Port (`firl-ports::Store`):** named tables of `key → value` bytes; `get`,
  `scan(table, prefix)` in byte order, and `write(Batch)` where a batch of
  puts / deletes / clears applies completely or not at all. A shared
  contract suite (`firl_ports::store_contract`, feature `contract`) runs
  against every adapter.
- **Adapters:** `MemoryStore` (clones share data, so tests can "restart"), and
  the new crate `firl-store-sqlcipher`: one SQL table `kv(tbl, k, v)` (table
  names are data, never SQL), one transaction per batch, raw 32-byte key
  (`PRAGMA key = "x'…'"`, no passphrase derivation: the key is already
  random), `cipher_memory_security` and `secure_delete` on. A wrong key or
  non-database file is `StoreError::WrongKey`. SQLCipher is built from
  source with a vendored OpenSSL so every platform runs the same engine.
- **Encryption sessions:** `Sessions::save(pickle_key)` / `restore`. Each
  vodozemac state is saved as vodozemac's own encrypted pickle under a
  separate pickle key (kept with the database key), so session secrets are
  encrypted twice at rest.
- **What a phone saves:** records (MetCerts, guardian links, approvals,
  recovery certs, device keys), held revocations and key changes, sessions,
  and every group message (stored or waiting). **Group state is not saved**:
  it is rebuilt by replaying the messages through `firl-rules`, which is
  deterministic, so a saved state can never disagree with the rules.
- **Prototype:** a full snapshot in one batch after every change
  (`firl-prototype::persist`); `Sim::restart` reloads from the store.

## Alternatives considered
- **A typed store (one method per kind of data):** ties the port to today's
  data model; tables of bytes keep adapters trivial and the contract small.
- **Saving derived group state:** faster start, but two sources of truth;
  replay is cheap for small friend groups (revisit if start-up is slow).
- **SQLCipher with the system crypto library:** differs per platform;
  vendored OpenSSL is one tested build.
- **Postcard for vodozemac state:** its Olm session state can't be read back
  with postcard (`WontImplement`); its encrypted pickles can.

## Consequences
- Good: kill-and-restart keeps everything, including pairwise and group
  sessions and keys still in the post (`tests/restart.rs`); nothing readable
  in the database file; the wrong key is refused without damage.
- Bad / costs (tracked in `docs/known-issues.md`): whole-snapshot writes
  (K25), key handling on the phone not built yet (K26), vendored OpenSSL
  untested for Android (K27), outgoing pairwise messages not saved (K28).

## Affected modules, flows and docs
- Modules: `firl-ports` (Store, MemoryStore, contract), new
  `firl-store-sqlcipher`, `firl-engine` (save/restore), `firl-rules`
  (`envelopes`), `firl-prototype` (`persist`, `Sim::restart`).
- Flows: new `docs/architecture/flows/app-restart.md`.
