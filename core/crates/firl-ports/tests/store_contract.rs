//! `MemoryStore` passes the `Store` contract.

use firl_ports::store_contract::check_store;
use firl_ports::MemoryStore;

#[test]
fn memory_store_meets_the_contract() {
    let shared = MemoryStore::new();
    check_store(|| shared.clone());
}
