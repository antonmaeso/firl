//! # firl-store-sqlcipher
//!
//! The [`Store`] adapter for phones: one SQLite database encrypted with
//! SQLCipher (PLAN.md §8, roadmap 1.7). The 32-byte database key comes from
//! the app, which keeps it wrapped by a hardware key (Android Keystore /
//! Keychain `ThisDeviceOnly`); this crate never stores or prints it.
//!
//! All tables live in one SQL table `kv(tbl, k, v)`, so table names are data,
//! never SQL. Each [`Batch`] is one transaction.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use firl_ports::{Batch, Entries, Op, Store, StoreError};
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;
use zeroize::Zeroizing;

/// The database key: 32 random bytes from the app.
pub type DbKey = [u8; 32];

/// An encrypted database file.
pub struct SqlCipherStore {
    conn: Connection,
}

// The connection holds no secrets we'd print; the key is never kept.
impl std::fmt::Debug for SqlCipherStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SqlCipherStore")
    }
}

fn backend(e: rusqlite::Error) -> StoreError {
    StoreError::Backend(e.to_string())
}

impl SqlCipherStore {
    /// Opens (or creates) the database at `path` with `key`. Fails with
    /// [`StoreError::WrongKey`] if the file was made with another key or
    /// isn't a database.
    pub fn open(path: &Path, key: &DbKey) -> Result<Self, StoreError> {
        let conn = Connection::open(path).map_err(backend)?;
        Self::unlock(conn, key)
    }

    fn unlock(conn: Connection, key: &DbKey) -> Result<Self, StoreError> {
        // Raw key (no passphrase derivation): `x'<64 hex digits>'`.
        let hex: Zeroizing<String> =
            Zeroizing::new(key.iter().map(|b| format!("{b:02x}")).collect());
        let pragma = Zeroizing::new(format!("PRAGMA key = \"x'{}'\";", hex.as_str()));
        conn.execute_batch(&pragma).map_err(backend)?;
        // The first read decrypts page 1: a wrong key fails here.
        conn.query_row("SELECT count(*) FROM sqlite_master", [], |r| {
            r.get::<_, i64>(0)
        })
        .map_err(|_| StoreError::WrongKey)?;
        conn.execute_batch(
            "PRAGMA cipher_memory_security = ON;
             PRAGMA secure_delete = ON;
             CREATE TABLE IF NOT EXISTS kv (
                 tbl TEXT NOT NULL,
                 k   BLOB NOT NULL,
                 v   BLOB NOT NULL,
                 PRIMARY KEY (tbl, k)
             ) WITHOUT ROWID;",
        )
        .map_err(backend)?;
        Ok(SqlCipherStore { conn })
    }
}

impl Store for SqlCipherStore {
    fn get(&self, table: &str, key: &[u8]) -> Result<Option<Vec<u8>>, StoreError> {
        self.conn
            .query_row(
                "SELECT v FROM kv WHERE tbl = ?1 AND k = ?2",
                params![table, key],
                |r| r.get(0),
            )
            .optional()
            .map_err(backend)
    }

    fn scan(&self, table: &str, prefix: &[u8]) -> Result<Entries, StoreError> {
        // BLOBs compare bytewise (memcmp), so `k >= prefix` in key order,
        // stopping at the first key that no longer starts with it.
        let mut stmt = self
            .conn
            .prepare_cached("SELECT k, v FROM kv WHERE tbl = ?1 AND k >= ?2 ORDER BY k")
            .map_err(backend)?;
        let rows = stmt
            .query_map(params![table, prefix], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(backend)?;
        let mut out = Vec::new();
        for row in rows {
            let (k, v): (Vec<u8>, Vec<u8>) = row.map_err(backend)?;
            if !k.starts_with(prefix) {
                break;
            }
            out.push((k, v));
        }
        Ok(out)
    }

    fn write(&mut self, batch: Batch) -> Result<(), StoreError> {
        batch.validate()?;
        // Dropping the transaction without commit rolls everything back.
        let tx = self.conn.transaction().map_err(backend)?;
        for op in &batch.ops {
            match op {
                Op::Put { table, key, value } => tx.execute(
                    "INSERT OR REPLACE INTO kv (tbl, k, v) VALUES (?1, ?2, ?3)",
                    params![table, key, value],
                ),
                Op::Delete { table, key } => tx.execute(
                    "DELETE FROM kv WHERE tbl = ?1 AND k = ?2",
                    params![table, key],
                ),
                Op::Clear { table } => tx.execute("DELETE FROM kv WHERE tbl = ?1", params![table]),
            }
            .map_err(backend)?;
        }
        tx.commit().map_err(backend)
    }
}
