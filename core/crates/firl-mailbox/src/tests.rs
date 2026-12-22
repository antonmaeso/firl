use super::*;

const KB: usize = 1 << 10;
const MB: u64 = 1 << 20;

thread_local! {
    static SEQ: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// A blob of `size` bytes, different from every blob made before it, so
/// the repeat check doesn't merge the blobs these tests count.
fn blob(size: usize) -> Vec<u8> {
    let n = SEQ.with(|c| {
        let v = c.get();
        c.set(v + 1);
        v
    });
    let mut out = vec![0xAB; size];
    if size >= 8 {
        out[..8].copy_from_slice(&n.to_le_bytes());
    }
    out
}

fn holder() -> Holder<&'static str, &'static str> {
    Holder::new(Limits::default())
}

#[test]
fn padded_size_rounds_up_to_a_bucket() {
    assert_eq!(padded_size(1), Some(KB));
    assert_eq!(padded_size(KB), Some(KB));
    assert_eq!(padded_size(KB + 1), Some(4 * KB));
    assert_eq!(padded_size(64 * KB), Some(64 * KB));
    assert_eq!(padded_size(64 * KB + 1), None);
}

#[test]
fn limits_match_the_settings_range() {
    assert!(Limits::new(MIN_TOTAL_BYTES, MIN_TOTAL_BYTES).is_ok());
    assert!(Limits::new(MAX_TOTAL_BYTES, MB).is_ok());
    assert_eq!(
        Limits::new(MIN_TOTAL_BYTES - 1, 1),
        Err(LimitError::TotalOutOfRange)
    );
    assert_eq!(
        Limits::new(MAX_TOTAL_BYTES + 1, MB),
        Err(LimitError::TotalOutOfRange)
    );
    assert_eq!(Limits::new(5 * MB, 0), Err(LimitError::PerFriendOutOfRange));
    assert_eq!(
        Limits::new(2 * MB, 3 * MB),
        Err(LimitError::PerFriendOutOfRange)
    );
    assert_eq!(Limits::default().total_bytes(), 5 * MB);
    assert_eq!(Limits::default().per_friend_bytes(), MB);
}

#[test]
fn only_padded_sizes_are_kept() {
    let mut h = holder();
    assert_eq!(
        h.deposit(0, "bob", "alice", blob(KB + 1)),
        Err(Refusal::NotPadded)
    );
    assert_eq!(
        h.deposit(0, "bob", "alice", blob(0)),
        Err(Refusal::NotPadded)
    );
    assert!(h.is_empty());
}

#[test]
fn photo_sized_blobs_are_refused_text_is_kept() {
    let mut h = holder();
    assert_eq!(
        h.deposit(0, "bob", "alice", blob(64 * KB)),
        Err(Refusal::TooLarge)
    );
    assert!(h.deposit(0, "bob", "alice", blob(16 * KB)).is_ok());
    assert!(h.deposit(0, "bob", "alice", blob(KB)).is_ok());
}

#[test]
fn the_largest_blob_is_adjustable_in_settings() {
    assert_eq!(Limits::default().max_blob(), 16 * KB);
    let small = Limits::default().with_max_blob(4 * KB).unwrap();
    let mut h = Holder::new(small);
    assert_eq!(
        h.deposit(0, "bob", "alice", blob(16 * KB)),
        Err(Refusal::TooLarge)
    );
    assert!(h.deposit(0, "bob", "alice", blob(4 * KB)).is_ok());

    let mut h = Holder::new(Limits::default().with_max_blob(KB).unwrap());
    assert_eq!(
        h.deposit(0, "bob", "alice", blob(4 * KB)),
        Err(Refusal::TooLarge)
    );
}

#[test]
fn the_largest_blob_must_be_a_text_size() {
    assert_eq!(
        Limits::default().with_max_blob(64 * KB),
        Err(LimitError::MaxBlobNotAHeldSize)
    );
    assert_eq!(
        Limits::default().with_max_blob(2 * KB),
        Err(LimitError::MaxBlobNotAHeldSize)
    );
    assert!(Limits::default().with_max_blob(16 * KB).is_ok());
}

#[test]
fn deposit_returns_a_receipt_with_the_expiry_time() {
    let mut h = holder();
    let receipt = h.deposit(100, "bob", "alice", blob(KB)).unwrap();
    assert_eq!(receipt.held_until, 100 + EXPIRY_SECS);
    assert_eq!(h.total_used(), KB as u64);
    assert_eq!(h.slot_used(&"bob"), KB as u64);
}

#[test]
fn a_full_friend_share_refuses_new_mail_and_keeps_old() {
    let mut h = Holder::new(Limits::new(5 * MB, MB).unwrap());
    // Three senders, so no single sender reaches its half of the share.
    for i in 0..(MB as usize / (4 * KB)) {
        let sender = ["alice", "carol", "dan"][i % 3];
        h.deposit(0, "bob", sender, blob(4 * KB)).unwrap();
    }
    assert_eq!(
        h.deposit(0, "bob", "dan", blob(4 * KB)),
        Err(Refusal::FriendFull)
    );
    // Old mail is still there and still fetchable: nothing was dropped.
    assert_eq!(h.fetch(0, &"bob").len(), 256);
}

#[test]
fn one_sender_can_use_at_most_half_a_friend_share() {
    let mut h = Holder::new(Limits::new(5 * MB, MB).unwrap());
    let half = MB / 2;
    for _ in 0..(half / (4 * KB as u64)) {
        h.deposit(0, "bob", "alice", blob(4 * KB)).unwrap();
    }
    assert_eq!(
        h.deposit(0, "bob", "alice", blob(4 * KB)),
        Err(Refusal::SenderFull)
    );
    // Another sender still has room in the same slot.
    assert!(h.deposit(0, "bob", "carol", blob(4 * KB)).is_ok());
}

#[test]
fn the_total_limit_applies_across_friends() {
    let mut h = Holder::new(Limits::new(2 * MB, MB).unwrap());
    // Alternating senders keep each one under half of each friend's share.
    for i in 0..(MB as usize / (4 * KB)) {
        let sender = if i % 2 == 0 { "alice" } else { "dan" };
        h.deposit(0, "bob", sender, blob(4 * KB)).unwrap();
        h.deposit(0, "carol", sender, blob(4 * KB)).unwrap();
    }
    assert_eq!(h.total_used(), 2 * MB);
    assert_eq!(
        h.deposit(0, "dan", "alice", blob(KB)),
        Err(Refusal::TotalFull)
    );
}

#[test]
fn mail_expires_after_fourteen_days_and_frees_its_space() {
    let mut h = Holder::new(Limits::new(MB, MB).unwrap());
    h.deposit(0, "bob", "alice", blob(16 * KB)).unwrap();
    assert_eq!(h.fetch(EXPIRY_SECS - 1, &"bob").len(), 1);
    assert!(h.fetch(EXPIRY_SECS, &"bob").is_empty());
    assert_eq!(h.total_used(), 0);
    assert_eq!(h.slot_used(&"bob"), 0);
}

#[test]
fn expired_mail_is_deleted_before_a_new_deposit_is_judged() {
    let mut h = Holder::new(Limits::new(5 * MB, MB).unwrap());
    // Two senders, so neither reaches its half of the share.
    for i in 0..(MB as usize / (16 * KB)) {
        let sender = if i % 2 == 0 { "alice" } else { "carol" };
        h.deposit(0, "bob", sender, blob(16 * KB)).unwrap();
    }
    assert_eq!(
        h.deposit(1, "bob", "alice", blob(16 * KB)),
        Err(Refusal::FriendFull)
    );
    // After expiry the old mail is gone, so there is room again.
    assert!(h
        .deposit(EXPIRY_SECS, "bob", "alice", blob(16 * KB))
        .is_ok());
}

#[test]
fn fetch_keeps_mail_until_it_is_acknowledged() {
    let mut h = holder();
    h.deposit(0, "bob", "alice", blob(KB)).unwrap();
    h.deposit(0, "bob", "carol", blob(4 * KB)).unwrap();
    let first = h.fetch(1, &"bob");
    assert_eq!(first.len(), 2);
    assert_eq!(h.fetch(2, &"bob").len(), 2, "fetching doesn't delete");

    let ids: Vec<u64> = first.iter().map(|(id, _)| *id).collect();
    assert_eq!(h.ack(&"bob", &ids), 2);
    assert!(h.fetch(3, &"bob").is_empty());
    assert_eq!(h.total_used(), 0);
}

#[test]
fn an_ack_only_deletes_mail_held_for_that_slot() {
    let mut h = holder();
    h.deposit(0, "bob", "alice", blob(KB)).unwrap();
    let carols = h.deposit(0, "carol", "alice", blob(KB)).unwrap();
    // Bob's slot can't delete Carol's blob by naming its id.
    assert_eq!(h.ack(&"bob", &[carols.deposit_id]), 0);
    assert_eq!(h.fetch(1, &"carol").len(), 1);
}

#[test]
fn a_deleted_blob_frees_the_sender_share_too() {
    let mut h = Holder::new(Limits::new(5 * MB, MB).unwrap());
    let half = MB / 2;
    let mut ids = Vec::new();
    for _ in 0..(half / (4 * KB as u64)) {
        ids.push(
            h.deposit(0, "bob", "alice", blob(4 * KB))
                .unwrap()
                .deposit_id,
        );
    }
    assert_eq!(
        h.deposit(0, "bob", "alice", blob(4 * KB)),
        Err(Refusal::SenderFull)
    );
    assert_eq!(h.ack(&"bob", &ids[..1]), 1);
    assert!(h.deposit(0, "bob", "alice", blob(4 * KB)).is_ok());
}

#[test]
fn lowering_the_limit_refuses_new_mail_but_keeps_old() {
    let mut h = holder();
    h.deposit(0, "bob", "alice", blob(16 * KB)).unwrap();
    h.set_limits(Limits::new(MIN_TOTAL_BYTES, MIN_TOTAL_BYTES).unwrap());
    assert_eq!(h.fetch(1, &"bob").len(), 1);
    assert_eq!(h.limits().total_bytes(), MIN_TOTAL_BYTES);
}

#[test]
fn the_same_blob_left_twice_is_kept_once() {
    let mut h = holder();
    let sealed = blob(KB);
    let first = h.deposit(0, "bob", "alice", sealed.clone()).unwrap();
    let again = h.deposit(5, "bob", "alice", sealed).unwrap();
    assert_eq!(first, again, "a repeat gets the first receipt");
    assert_eq!(h.len(), 1);
    assert_eq!(h.total_used(), KB as u64);
    // A different blob for the same slot is still kept.
    h.deposit(5, "bob", "alice", vec![2; KB]).unwrap();
    assert_eq!(h.len(), 2);
}

#[test]
fn dropping_a_slot_deletes_only_its_mail() {
    let mut h = holder();
    h.deposit(0, "bob", "alice", blob(KB)).unwrap();
    h.deposit(0, "bob", "carol", blob(4 * KB)).unwrap();
    h.deposit(0, "dan", "alice", blob(KB)).unwrap();
    assert_eq!(h.drop_slot(&"bob"), 2);
    assert_eq!(h.slot_used(&"bob"), 0);
    assert_eq!(h.fetch(1, &"dan").len(), 1);
    assert_eq!(h.total_used(), KB as u64);
}

#[test]
fn a_saved_holder_restores_its_mail_and_ids() {
    let mut h = holder();
    let a = h.deposit(0, "bob", "alice", blob(KB)).unwrap();
    h.deposit(0, "bob", "carol", blob(4 * KB)).unwrap();
    let back = Holder::restore(h.limits(), h.stored());
    assert_eq!(back.total_used(), h.total_used());
    assert_eq!(back.slot_used(&"bob"), h.slot_used(&"bob"));
    assert_eq!(back.len(), 2);
    let mut back = back;
    let next = back.deposit(0, "bob", "alice", blob(KB)).unwrap();
    assert!(next.deposit_id > a.deposit_id, "ids keep counting up");
}

#[test]
fn a_receipt_message_covers_the_time_and_the_exact_bytes() {
    let sealed = vec![3u8; KB];
    let m = receipt_message(&sealed, 100);
    assert!(m.starts_with(RECEIPT_LABEL));
    assert_ne!(m, receipt_message(&sealed, 101), "the time is covered");
    let mut changed = sealed.clone();
    changed[0] ^= 1;
    assert_ne!(m, receipt_message(&changed, 100), "the bytes are covered");
}

#[test]
fn a_letter_opens_only_for_its_receiver_and_is_padded() {
    let (bob, eve) = (MailboxSecretKey::generate(), MailboxSecretKey::generate());
    for (len, size) in [
        (0, KB),
        (max_letter_in(KB), KB),
        (max_letter_in(KB) + 1, 4 * KB),
        (MAX_LETTER, 16 * KB),
    ] {
        let message = vec![7u8; len];
        let letter = seal_letter(bob.public(), &message).unwrap();
        assert_eq!(letter.len(), size, "{len} bytes");
        assert_eq!(open_letter(&bob, &letter).unwrap(), message);
        assert_eq!(open_letter(&eve, &letter), Err(SealError::Forged));
    }
    let long = vec![0; MAX_LETTER + 1];
    assert_eq!(seal_letter(bob.public(), &long), Err(SealError::TooLong));
}

#[test]
fn a_changed_or_made_up_letter_doesnt_open() {
    let bob = MailboxSecretKey::generate();
    let letter = seal_letter(bob.public(), b"hi").unwrap();
    for i in [0, 40, letter.len() - 1] {
        let mut bad = letter.clone();
        bad[i] ^= 1;
        assert_eq!(open_letter(&bob, &bad), Err(SealError::Forged), "{i}");
    }
    for bad in [vec![], vec![1; 31], vec![1; KB]] {
        assert_eq!(open_letter(&bob, &bad), Err(SealError::Forged));
    }
}

#[test]
fn a_deposit_hides_the_slot_from_everyone_but_the_holder() {
    let (bob, carol, dan) = (
        MailboxSecretKey::generate(),
        MailboxSecretKey::generate(),
        MailboxSecretKey::generate(),
    );
    let slot = [2u8; SLOT_LEN];
    let letter = seal_letter(bob.public(), b"hi").unwrap();
    let deposit = seal_deposit(carol.public(), &slot, &letter).unwrap();
    assert!(deposit.len() <= MAX_DEPOSIT);
    assert_eq!(
        open_deposit(&carol, &deposit).unwrap(),
        (slot, letter.clone())
    );
    // The go-between can't open it, and the slot isn't in it.
    assert_eq!(open_deposit(&dan, &deposit), Err(SealError::Forged));
    assert!(!deposit.windows(SLOT_LEN).any(|w| w == slot));
    // One seal isn't the other: a letter to Carol isn't a deposit.
    let to_carol = seal_letter(carol.public(), b"hi").unwrap();
    assert_eq!(open_deposit(&carol, &to_carol), Err(SealError::Forged));
    // Two deposits of the same letter don't look alike.
    assert_ne!(
        deposit,
        seal_deposit(carol.public(), &slot, &letter).unwrap()
    );
}

#[test]
fn a_mailbox_key_survives_saving_and_is_never_printed() {
    let key = MailboxSecretKey::generate();
    let back = MailboxSecretKey::from_bytes(&key.to_bytes()).unwrap();
    assert_eq!(back.public(), key.public());
    let secret = format!("{:?}", key.to_bytes());
    assert!(!format!("{key:?}").contains(secret.trim_matches(['[', ']'])));
}
