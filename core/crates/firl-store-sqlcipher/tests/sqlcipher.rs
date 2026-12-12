//! The SQLCipher store: contract, encryption at rest, wrong key.

use firl_ports::store_contract::check_store;
use firl_ports::{Batch, Store, StoreError};
use firl_store_sqlcipher::SqlCipherStore;

const KEY: [u8; 32] = [0x42; 32];

#[test]
fn sqlcipher_store_meets_the_contract() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("firl.db");
    check_store(|| SqlCipherStore::open(&path, &KEY).unwrap());
}

#[test]
fn nothing_readable_on_disk() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("firl.db");
    let mut s = SqlCipherStore::open(&path, &KEY).unwrap();
    s.write(Batch::new().put("contacts", *b"alice-key", *b"meet at the old oak"))
        .unwrap();
    drop(s);
    let raw = std::fs::read(&path).unwrap();
    let has = |needle: &[u8]| raw.windows(needle.len()).any(|w| w == needle);
    assert!(!has(b"old oak"), "values are encrypted");
    assert!(
        !has(b"alice-key") && !has(b"contacts"),
        "keys and table names too"
    );
    assert!(!has(b"SQLite format 3"), "not even the SQLite header");
    assert!(!has(&KEY), "the key isn't in the file");
}

#[test]
fn the_wrong_key_is_refused_and_destroys_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("firl.db");
    let mut s = SqlCipherStore::open(&path, &KEY).unwrap();
    s.write(Batch::new().put("t", *b"k", *b"v")).unwrap();
    drop(s);
    let mut wrong = KEY;
    wrong[31] ^= 1;
    assert_eq!(
        SqlCipherStore::open(&path, &wrong).unwrap_err(),
        StoreError::WrongKey
    );
    let s = SqlCipherStore::open(&path, &KEY).unwrap();
    assert_eq!(s.get("t", b"k").unwrap(), Some(b"v".to_vec()));
}

#[test]
fn a_file_that_isnt_a_database_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("junk.db");
    std::fs::write(&path, vec![7u8; 4096]).unwrap();
    assert_eq!(
        SqlCipherStore::open(&path, &KEY).unwrap_err(),
        StoreError::WrongKey
    );
}

#[test]
fn table_names_are_data_not_sql() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = SqlCipherStore::open(&dir.path().join("firl.db"), &KEY).unwrap();
    let evil = "t'; DROP TABLE kv; --";
    s.write(
        Batch::new()
            .put(evil, *b"k", *b"v")
            .put("t", *b"k", *b"kept"),
    )
    .unwrap();
    assert_eq!(s.get(evil, b"k").unwrap(), Some(b"v".to_vec()));
    assert_eq!(s.get("t", b"k").unwrap(), Some(b"kept".to_vec()));
}

#[test]
fn debug_output_shows_no_key() {
    let dir = tempfile::tempdir().unwrap();
    let s = SqlCipherStore::open(&dir.path().join("firl.db"), &KEY).unwrap();
    assert_eq!(format!("{s:?}"), "SqlCipherStore");
}
