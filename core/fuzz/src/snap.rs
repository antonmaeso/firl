//! A [`Store`] in memory that can be copied deeply, so every fuzz run
//! reopens the same saved phone. (`firl_ports::MemoryStore` clones share
//! their data.)

use firl_ports::{Batch, Entries, MemoryStore, Store, StoreError};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// Every table: name → key → value.
pub type Tables = BTreeMap<String, BTreeMap<Vec<u8>, Vec<u8>>>;

/// A store whose clones share data (like `MemoryStore`), with
/// [`SnapStore::tables`] to take a copy and [`SnapStore::from_tables`] to
/// start a new one from it.
#[derive(Clone, Default)]
pub struct SnapStore {
    inner: MemoryStore,
    /// Table names ever written, so the whole store can be copied.
    names: Arc<Mutex<Vec<String>>>,
}

impl SnapStore {
    /// A store holding `tables`.
    pub fn from_tables(tables: &Tables) -> Self {
        let mut s = SnapStore::default();
        let mut batch = Batch::new();
        for (t, entries) in tables {
            for (k, v) in entries {
                batch = batch.put(t, k.clone(), v.clone());
            }
        }
        s.write(batch).expect("valid batch");
        s
    }

    /// A copy of everything stored.
    pub fn tables(&self) -> Tables {
        let names = self.names.lock().unwrap().clone();
        names
            .into_iter()
            .map(|t| {
                let entries = self.inner.scan(&t, b"").expect("memory store");
                (t, entries.into_iter().collect())
            })
            .collect()
    }
}

impl Store for SnapStore {
    fn get(&self, table: &str, key: &[u8]) -> Result<Option<Vec<u8>>, StoreError> {
        self.inner.get(table, key)
    }

    fn scan(&self, table: &str, prefix: &[u8]) -> Result<Entries, StoreError> {
        self.inner.scan(table, prefix)
    }

    fn write(&mut self, batch: Batch) -> Result<(), StoreError> {
        let mut names = self.names.lock().unwrap();
        for op in &batch.ops {
            let t = match op {
                firl_ports::Op::Put { table, .. }
                | firl_ports::Op::Delete { table, .. }
                | firl_ports::Op::Clear { table } => table,
            };
            if !names.contains(t) {
                names.push(t.clone());
            }
        }
        self.inner.write(batch)
    }
}
