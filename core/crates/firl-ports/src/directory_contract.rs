//! The contract every [`Directory`] adapter must pass (PLAN.md §19.2).
//! Adapters call [`check_directory`] from their own tests (feature
//! `contract`).

use crate::directory::{Directory, DirectoryError, Slot, MAX_DIRECTORY_VALUE};

/// Runs the whole contract against `d`. `salt` makes the slots unique to
/// this run, so a shared directory (a real DHT) can be used.
pub async fn check_directory<D: Directory>(d: &D, salt: u8) {
    let slot = |i: u8| -> Slot {
        let mut s = [i; 32];
        s[0] = salt;
        s[31] = 0xf1;
        s
    };
    // Nothing there yet.
    assert!(d.lookup(slot(1)).await.unwrap().is_empty());
    // Published, then found byte for byte.
    let value: Vec<u8> = (0..=255u8).chain(0..=255).collect();
    d.publish(slot(2), value.clone()).await.unwrap();
    assert!(d.lookup(slot(2)).await.unwrap().contains(&value));
    // A newer value is found.
    d.publish(slot(2), b"newer".to_vec()).await.unwrap();
    assert!(d
        .lookup(slot(2))
        .await
        .unwrap()
        .contains(&b"newer".to_vec()));
    // Slots don't mix.
    assert!(d.lookup(slot(3)).await.unwrap().is_empty());
    // The largest value fits; one more byte doesn't.
    d.publish(slot(4), vec![7; MAX_DIRECTORY_VALUE])
        .await
        .unwrap();
    assert_eq!(
        d.publish(slot(5), vec![7; MAX_DIRECTORY_VALUE + 1]).await,
        Err(DirectoryError::TooLarge)
    );
    assert!(d.lookup(slot(5)).await.unwrap().is_empty());
}
