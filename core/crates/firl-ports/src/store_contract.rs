//! The contract every [`Store`] adapter must pass (PLAN.md §19.2).
//! Adapters call [`check_store`] from their own tests (feature `contract`).

use crate::store::{Batch, Store, StoreError};

/// Runs the whole contract. `open` opens the adapter's store; the first call
/// must give an empty store, and every later call must reopen **the same**
/// data, as an app restart would.
pub fn check_store<S: Store>(mut open: impl FnMut() -> S) {
    let mut s = open();
    starts_empty(&s);
    put_get_overwrite_delete(&mut s);
    scan_is_ordered_prefixed_and_per_table(&mut s);
    batches_are_all_or_nothing(&mut s);
    clear_empties_one_table(&mut s);
    drop(s);
    survives_a_restart(open());
}

fn starts_empty<S: Store>(s: &S) {
    assert_eq!(s.get("t", b"k").unwrap(), None);
    assert!(s.scan("t", b"").unwrap().is_empty());
}

fn put_get_overwrite_delete<S: Store>(s: &mut S) {
    s.write(Batch::new().put("t", *b"k", *b"one")).unwrap();
    assert_eq!(s.get("t", b"k").unwrap(), Some(b"one".to_vec()));
    s.write(Batch::new().put("t", *b"k", *b"two")).unwrap();
    assert_eq!(s.get("t", b"k").unwrap(), Some(b"two".to_vec()));
    s.write(Batch::new().delete("t", *b"k")).unwrap();
    assert_eq!(s.get("t", b"k").unwrap(), None);
    // Deleting what isn't there is fine.
    s.write(Batch::new().delete("t", *b"k")).unwrap();
    // Empty keys and values, and arbitrary bytes, are kept exactly.
    s.write(Batch::new().put("t", Vec::new(), Vec::new()))
        .unwrap();
    assert_eq!(s.get("t", b"").unwrap(), Some(Vec::new()));
    let odd = vec![0u8, 255, 0, 10, 13];
    s.write(Batch::new().put("t", odd.clone(), odd.clone()))
        .unwrap();
    assert_eq!(s.get("t", &odd).unwrap(), Some(odd.clone()));
    s.write(Batch::new().delete("t", Vec::new()).delete("t", odd))
        .unwrap();
}

fn scan_is_ordered_prefixed_and_per_table<S: Store>(s: &mut S) {
    let b = Batch::new()
        .put("msgs", [1, 2, 0], *b"c")
        .put("msgs", [1, 0, 9], *b"a")
        .put("msgs", [1, 1], *b"b")
        .put("msgs", [1, 255], *b"d")
        .put("msgs", [2, 0], *b"other prefix")
        .put("msgs", [0, 255], *b"before")
        .put("other", [1, 0], *b"other table");
    s.write(b).unwrap();
    let got: Vec<Vec<u8>> = s
        .scan("msgs", &[1])
        .unwrap()
        .into_iter()
        .map(|(_, v)| v)
        .collect();
    assert_eq!(
        got,
        vec![b"a".to_vec(), b"b".to_vec(), b"c".to_vec(), b"d".to_vec()]
    );
    assert_eq!(s.scan("msgs", b"").unwrap().len(), 6);
    assert_eq!(s.scan("other", b"").unwrap().len(), 1);
    assert!(s.scan("missing", b"").unwrap().is_empty());
}

fn batches_are_all_or_nothing<S: Store>(s: &mut S) {
    // Operations apply in order within a batch.
    s.write(
        Batch::new()
            .put("t", *b"x", *b"1")
            .delete("t", *b"x")
            .put("t", *b"y", *b"2"),
    )
    .unwrap();
    assert_eq!(s.get("t", b"x").unwrap(), None);
    assert_eq!(s.get("t", b"y").unwrap(), Some(b"2".to_vec()));
    // A batch with one bad operation writes nothing.
    let bad = Batch::new().put("t", *b"z", *b"3").put("", *b"k", *b"v");
    assert!(matches!(s.write(bad), Err(StoreError::Invalid(_))));
    assert_eq!(s.get("t", b"z").unwrap(), None);
}

fn clear_empties_one_table<S: Store>(s: &mut S) {
    s.write(
        Batch::new()
            .put("gone", *b"a", *b"1")
            .put("gone", *b"b", *b"2"),
    )
    .unwrap();
    s.write(Batch::new().clear("gone").put("gone", *b"c", *b"3"))
        .unwrap();
    let left: Vec<Vec<u8>> = s
        .scan("gone", b"")
        .unwrap()
        .into_iter()
        .map(|(k, _)| k)
        .collect();
    assert_eq!(left, vec![b"c".to_vec()]);
    assert_eq!(s.scan("other", b"").unwrap().len(), 1, "other tables kept");
}

fn survives_a_restart<S: Store>(s: S) {
    assert_eq!(s.get("t", b"y").unwrap(), Some(b"2".to_vec()));
    assert_eq!(s.scan("msgs", &[1]).unwrap().len(), 4);
    assert_eq!(s.get("gone", b"c").unwrap(), Some(b"3".to_vec()));
}
