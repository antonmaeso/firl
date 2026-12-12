# firl-store-sqlcipher

> The phone's `Store`: an SQLite database encrypted with SQLCipher, opened with a key the app supplies.

**Consensus-critical:** no
(Yes = every phone must run identical logic. Changes need a protocol version, an ADR and user approval.)

## Purpose
Keeps a phone's state (records, group logs, encryption sessions) on disk,
encrypted, so it survives restarts and nothing is readable without the key
(PLAN.md §8, ADR 0025).

## Responsibilities
- Implements `firl_ports::Store` over one SQL table `kv(tbl, k, v)`.
- Opens with a raw 32-byte key; refuses a wrong key or a non-database file.
- One transaction per `Batch` (all or nothing).

**Not responsible for:**
- Making or protecting the key: the app generates it and keeps it wrapped by
  a hardware key (Android Keystore / Keychain `ThisDeviceOnly`; Phase 3).
- What is stored (the node / `firl-prototype::persist` decides).

## Public API
- `SqlCipherStore::open(path, &DbKey) -> Result<SqlCipherStore, StoreError>`.
- `DbKey` = `[u8; 32]`.
- The `Store` methods: `get`, `scan`, `write`.

## Commands / events
None.

## Ports
- **Uses:** none.
- **Implements:** `Store` (`firl-ports`).

## Depends on / used by
- **Depends on:** `firl-ports`. External: `rusqlite` 0.44 (`libsqlite3-sys` 0.41: needs ≥ 0.39 for RUSTSEC-2026-0459) with
  `bundled-sqlcipher-vendored-openssl` (SQLCipher and OpenSSL built from
  source; MIT / BSD-style / Apache-2.0), `zeroize` 1 (wipes the key text
  passed to SQLCipher). Dev: `tempfile`, `firl-ports` (feature `contract`).
- **Used by:** `firl-prototype` (dev-dependency, restart scenarios); later
  `firl-node`.

## Invariants & security guarantees
- Passes the `Store` contract (`sqlcipher_store_meets_the_contract`).
- Nothing readable on disk: values, keys, table names, even the SQLite
  header (`nothing_readable_on_disk`).
- A wrong key is refused and destroys nothing
  (`the_wrong_key_is_refused_and_destroys_nothing`,
  `a_file_that_isnt_a_database_is_refused`).
- Table names can't inject SQL (`table_names_are_data_not_sql`).
- The key is never kept or printed (`debug_output_shows_no_key`).

## Errors
- `StoreError::WrongKey`: wrong key or not a database: ask the platform for
  the right key; never overwrite the file.
- `StoreError::Backend`: disk or SQLite failure; the batch wasn't written.
- `StoreError::Invalid`: a programming error (e.g. empty table name).

## Testing
- `tests/sqlcipher.rs` (6).
- Restart scenarios on real database files:
  `core/crates/firl-prototype/tests/restart.rs`.
- Run: `cd core && cargo nextest run -p firl-store-sqlcipher`. The first
  build compiles OpenSSL and SQLCipher (a minute or two; needs `perl` and
  `make`).

## Related flows & ADRs
- Flows: `docs/architecture/flows/app-restart.md`
- ADRs: 0025
