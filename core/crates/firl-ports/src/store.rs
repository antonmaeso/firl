//! The `Store` port: where a phone keeps its state (records, group logs,
//! encryption sessions, settings) between runs (PLAN.md §8, roadmap 1.7).
//!
//! A store is a set of named tables of `key → value` byte strings. Keys are
//! kept in byte order, so a `scan` with a prefix returns, for example, one
//! group's messages in author/number order. Writes go in [`Batch`]es that
//! apply completely or not at all.
//!
//! Adapters: [`MemoryStore`] (tests, simulator) and `firl-store-sqlcipher`
//! (encrypted database, key supplied by the app). Every adapter passes
//! [`crate::store_contract`] (feature `contract`).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// Entries returned by [`Store::scan`]: `(key, value)` in key order.
pub type Entries = Vec<(Vec<u8>, Vec<u8>)>;

/// A phone's persistent key-value storage.
pub trait Store: Send {
    /// The value at `key` in `table`, if any.
    fn get(&self, table: &str, key: &[u8]) -> Result<Option<Vec<u8>>, StoreError>;

    /// Every entry in `table` whose key starts with `prefix`, in key order.
    fn scan(&self, table: &str, prefix: &[u8]) -> Result<Entries, StoreError>;

    /// Applies every operation in `batch`, or none of them.
    fn write(&mut self, batch: Batch) -> Result<(), StoreError>;
}

/// One change in a [`Batch`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    /// Set `key` in `table` to `value`.
    Put {
        /// Table name (not empty).
        table: String,
        /// Key.
        key: Vec<u8>,
        /// Value.
        value: Vec<u8>,
    },
    /// Remove `key` from `table` (nothing happens if it's absent).
    Delete {
        /// Table name (not empty).
        table: String,
        /// Key.
        key: Vec<u8>,
    },
    /// Remove everything in `table`.
    Clear {
        /// Table name (not empty).
        table: String,
    },
}

impl Op {
    fn table(&self) -> &str {
        match self {
            Op::Put { table, .. } | Op::Delete { table, .. } | Op::Clear { table } => table,
        }
    }
}

/// Changes applied together, in order: all of them or none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Batch {
    /// The operations, applied in order.
    pub ops: Vec<Op>,
}

impl Batch {
    /// An empty batch.
    pub fn new() -> Self {
        Batch::default()
    }

    /// Adds a put.
    pub fn put(mut self, table: &str, key: impl Into<Vec<u8>>, value: impl Into<Vec<u8>>) -> Self {
        self.ops.push(Op::Put {
            table: table.to_string(),
            key: key.into(),
            value: value.into(),
        });
        self
    }

    /// Adds a delete.
    pub fn delete(mut self, table: &str, key: impl Into<Vec<u8>>) -> Self {
        self.ops.push(Op::Delete {
            table: table.to_string(),
            key: key.into(),
        });
        self
    }

    /// Adds a clear of the whole table.
    pub fn clear(mut self, table: &str) -> Self {
        self.ops.push(Op::Clear {
            table: table.to_string(),
        });
        self
    }

    /// Checks the batch before anything is applied: every table named.
    pub fn validate(&self) -> Result<(), StoreError> {
        if self.ops.iter().any(|op| op.table().is_empty()) {
            return Err(StoreError::Invalid("empty table name"));
        }
        Ok(())
    }
}

/// Why the store couldn't do something.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreError {
    /// The database key is wrong (or the file isn't a database).
    WrongKey,
    /// A batch or argument that can never be valid; nothing was written.
    Invalid(&'static str),
    /// The storage backend failed (disk full, I/O error…). Nothing in the
    /// failed batch was written.
    Backend(String),
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StoreError::WrongKey => f.write_str("wrong database key"),
            StoreError::Invalid(why) => write!(f, "invalid store request: {why}"),
            StoreError::Backend(e) => write!(f, "storage failed: {e}"),
        }
    }
}

impl std::error::Error for StoreError {}

type Tables = BTreeMap<String, BTreeMap<Vec<u8>, Vec<u8>>>;

/// A store in memory. Clones share the same data, so a test can "restart"
/// a phone by dropping its state and opening the store again from a clone.
#[derive(Clone, Default)]
pub struct MemoryStore {
    tables: Arc<Mutex<Tables>>,
}

impl MemoryStore {
    /// An empty store.
    pub fn new() -> Self {
        MemoryStore::default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Tables> {
        // A panic elsewhere while holding the lock can't leave a half-applied
        // batch (batches are applied to a copy first), so the data is usable.
        self.tables.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Store for MemoryStore {
    fn get(&self, table: &str, key: &[u8]) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(self.lock().get(table).and_then(|t| t.get(key)).cloned())
    }

    fn scan(&self, table: &str, prefix: &[u8]) -> Result<Entries, StoreError> {
        let tables = self.lock();
        let Some(t) = tables.get(table) else {
            return Ok(Vec::new());
        };
        Ok(t.range(prefix.to_vec()..)
            .take_while(|(k, _)| k.starts_with(prefix))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect())
    }

    fn write(&mut self, batch: Batch) -> Result<(), StoreError> {
        batch.validate()?;
        let mut tables = self.lock();
        let mut next = tables.clone();
        for op in batch.ops {
            match op {
                Op::Put { table, key, value } => {
                    next.entry(table).or_default().insert(key, value);
                }
                Op::Delete { table, key } => {
                    if let Some(t) = next.get_mut(&table) {
                        t.remove(&key);
                    }
                }
                Op::Clear { table } => {
                    next.remove(&table);
                }
            }
        }
        *tables = next;
        Ok(())
    }
}
