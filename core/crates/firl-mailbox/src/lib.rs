//! # firl-mailbox
//!
//! Friend mailboxes (ADR 0043, section 8): how mail is sealed (`seal.rs`),
//! and what a holder keeps. A friend who agreed to hold mail keeps sealed
//! messages for someone else until that person picks them up, within size
//! limits the holder sets in Settings.
//!
//! What a holder keeps is opaque: a blob padded to one of
//! [`PADDING_BUCKETS`] and sealed by the sender to the receiver's mailbox key.
//! The holder can't read it, and can't tell a message from an ack or a key
//! share, so the only things this crate looks at are the slot (whose mail it
//! is), the sender's identity as the holder sees it, the padded size, and the
//! time.
//!
//! Rules enforced here:
//! - only padded sizes are accepted, and only up to the largest blob set in
//!   Settings (16 KiB by default; photos and files are never held);
//! - a slot may use at most its share of the total, a sender at most half of
//!   that share;
//! - when full, new mail is refused and old mail is never dropped, so a
//!   receipt given for mail stays true;
//! - mail is kept [`EXPIRY_SECS`] (14 days), then deleted;
//! - mail is deleted only when the receiver acknowledges it.
//!
//! Sans-IO: the caller passes the time in, and nothing is written to disk.
//! The phone keeps the entries in its encrypted database (a later change).
//! Not consensus-critical: nothing in a group depends on it.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod seal;

pub use seal::{
    max_letter_in, open_deposit, open_letter, seal_deposit, seal_letter, MailboxPublicKey,
    MailboxSecretKey, SealError, MAX_DEPOSIT, MAX_LETTER, SLOT_LEN,
};

use std::collections::BTreeMap;

/// Sizes a sealed blob may have. Senders pad to one of these (ADR 0043 §8).
pub const PADDING_BUCKETS: [usize; 4] = [1 << 10, 4 << 10, 16 << 10, 64 << 10];

/// The largest blob a holder keeps by default: 16 KiB, enough for a 150-word
/// text with its seal. Settings may lower it or raise it to another of the
/// text sizes in [`HELD_BUCKETS`].
pub const DEFAULT_MAX_BLOB: usize = 16 << 10;

/// The sizes a holder may be set to keep: text sizes only, never the 64 KiB
/// bucket that photos and files would need.
pub const HELD_BUCKETS: [usize; 3] = [1 << 10, 4 << 10, 16 << 10];

/// What a holder's receipt signs: this label, the time the mail is held
/// until (big-endian seconds), then the blob exactly as it was sent. The
/// sender checks it against the holder's key (ADR 0043 §8).
pub const RECEIPT_LABEL: &[u8] = b"firl/mailbox-receipt/1";

/// The bytes a holder signs for a blob it keeps until `held_until`.
pub fn receipt_message(sealed: &[u8], held_until: u64) -> Vec<u8> {
    let mut m = Vec::with_capacity(RECEIPT_LABEL.len() + 8 + sealed.len());
    m.extend_from_slice(RECEIPT_LABEL);
    m.extend_from_slice(&held_until.to_be_bytes());
    m.extend_from_slice(sealed);
    m
}

/// How long a holder keeps mail: 14 days.
pub const EXPIRY_SECS: u64 = 14 * 24 * 60 * 60;

/// Smallest total the user can set in Settings: 1 MiB.
pub const MIN_TOTAL_BYTES: u64 = 1 << 20;
/// Largest total the user can set in Settings: 50 MiB.
pub const MAX_TOTAL_BYTES: u64 = 50 << 20;
/// Default total: 5 MiB.
pub const DEFAULT_TOTAL_BYTES: u64 = 5 << 20;
/// Default share for one friend: 1 MiB.
pub const DEFAULT_PER_FRIEND_BYTES: u64 = 1 << 20;

/// The smallest padding bucket that holds `len` bytes, if any bucket does.
pub fn padded_size(len: usize) -> Option<usize> {
    PADDING_BUCKETS
        .iter()
        .copied()
        .find(|bucket| *bucket >= len)
}

/// How much a holder keeps, as set in Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    total_bytes: u64,
    per_friend_bytes: u64,
    max_blob: usize,
}

/// Why a set of limits was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LimitError {
    /// The total is outside 1 to 50 MiB.
    TotalOutOfRange,
    /// A friend's share is zero or more than the total.
    PerFriendOutOfRange,
    /// The largest blob isn't one of [`HELD_BUCKETS`].
    MaxBlobNotAHeldSize,
}

impl Limits {
    /// Checks and builds a set of limits.
    pub fn new(total_bytes: u64, per_friend_bytes: u64) -> Result<Self, LimitError> {
        if !(MIN_TOTAL_BYTES..=MAX_TOTAL_BYTES).contains(&total_bytes) {
            return Err(LimitError::TotalOutOfRange);
        }
        if per_friend_bytes == 0 || per_friend_bytes > total_bytes {
            return Err(LimitError::PerFriendOutOfRange);
        }
        Ok(Self {
            total_bytes,
            per_friend_bytes,
            max_blob: DEFAULT_MAX_BLOB,
        })
    }

    /// The same limits with another largest blob, one of [`HELD_BUCKETS`].
    pub fn with_max_blob(self, max_blob: usize) -> Result<Self, LimitError> {
        if !HELD_BUCKETS.contains(&max_blob) {
            return Err(LimitError::MaxBlobNotAHeldSize);
        }
        Ok(Self { max_blob, ..self })
    }

    /// The largest blob kept, in bytes.
    pub fn max_blob(&self) -> usize {
        self.max_blob
    }

    /// Total bytes kept across all friends.
    pub fn total_bytes(&self) -> u64 {
        self.total_bytes
    }

    /// Bytes kept for one friend.
    pub fn per_friend_bytes(&self) -> u64 {
        self.per_friend_bytes
    }
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            total_bytes: DEFAULT_TOTAL_BYTES,
            per_friend_bytes: DEFAULT_PER_FRIEND_BYTES,
            max_blob: DEFAULT_MAX_BLOB,
        }
    }
}

/// Why a deposit was refused. The sender tries the next holder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The blob isn't exactly one of the padding sizes.
    NotPadded,
    /// The blob is bigger than the largest size Settings allows.
    TooLarge,
    /// The holder's total is used up.
    TotalFull,
    /// This friend's share is used up.
    FriendFull,
    /// This sender's half of the friend's share is used up.
    SenderFull,
}

/// What the holder gives back for a deposit it kept. The app signs it over
/// the hash of the blob (ADR 0043 §8); signing is not part of this crate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Receipt {
    /// Identifies the kept blob to the holder, for [`Holder::ack`].
    pub deposit_id: u64,
    /// The time the holder will delete the blob if nobody picks it up.
    pub held_until: u64,
}

/// One blob as it is kept, for saving the holder and restoring it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stored<Slot, Sender> {
    /// The holder's id for the blob.
    pub id: u64,
    /// Whose mail it is.
    pub slot: Slot,
    /// The sender as the holder saw them.
    pub sender: Sender,
    /// When it was kept (seconds).
    pub deposited_at: u64,
    /// The padded, sealed blob.
    pub sealed: Vec<u8>,
}

#[derive(Debug, Clone)]
struct Held<Slot, Sender> {
    slot: Slot,
    sender: Sender,
    deposited_at: u64,
    sealed: Vec<u8>,
}

/// The mail one holder keeps, for any number of friends.
///
/// `Slot` names whose mail it is (the receiver's friend slot), `Sender` the
/// sender as the holder sees them (the sender, or the go-between who passed
/// it on).
#[derive(Debug, Clone)]
pub struct Holder<Slot, Sender> {
    limits: Limits,
    next_id: u64,
    entries: BTreeMap<u64, Held<Slot, Sender>>,
    total_used: u64,
    slot_used: BTreeMap<Slot, u64>,
    sender_used: BTreeMap<(Slot, Sender), u64>,
}

impl<Slot, Sender> Holder<Slot, Sender>
where
    Slot: Ord + Clone,
    Sender: Ord + Clone,
{
    /// An empty holder with the given limits.
    pub fn new(limits: Limits) -> Self {
        Self {
            limits,
            next_id: 0,
            entries: BTreeMap::new(),
            total_used: 0,
            slot_used: BTreeMap::new(),
            sender_used: BTreeMap::new(),
        }
    }

    /// The limits now in force. Lowering them doesn't drop mail already kept;
    /// it only refuses new mail until the holder is under the new limits.
    pub fn limits(&self) -> Limits {
        self.limits
    }

    /// Replaces the limits (from Settings).
    pub fn set_limits(&mut self, limits: Limits) {
        self.limits = limits;
    }

    /// Bytes kept in total.
    pub fn total_used(&self) -> u64 {
        self.total_used
    }

    /// Bytes kept for one friend.
    pub fn slot_used(&self, slot: &Slot) -> u64 {
        self.slot_used.get(slot).copied().unwrap_or(0)
    }

    /// Number of blobs kept, across all friends.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// True when nothing is kept.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Keeps a sealed blob for `slot`, if it fits. Expired mail is deleted
    /// first, so the time passed in decides what is still held.
    pub fn deposit(
        &mut self,
        now: u64,
        slot: Slot,
        sender: Sender,
        sealed: Vec<u8>,
    ) -> Result<Receipt, Refusal> {
        self.expire(now);
        let size = sealed.len();
        if !PADDING_BUCKETS.contains(&size) {
            return Err(Refusal::NotPadded);
        }
        if size > self.limits.max_blob {
            return Err(Refusal::TooLarge);
        }
        let size = size as u64;
        if self.total_used + size > self.limits.total_bytes {
            return Err(Refusal::TotalFull);
        }
        if self.slot_used(&slot) + size > self.limits.per_friend_bytes {
            return Err(Refusal::FriendFull);
        }
        // The same blob left again (a retry): kept once, with its first receipt.
        if let Some((id, held)) = self
            .entries
            .iter()
            .find(|(_, held)| held.slot == slot && held.sealed == sealed)
        {
            return Ok(Receipt {
                deposit_id: *id,
                held_until: held.deposited_at + EXPIRY_SECS,
            });
        }
        let sender_key = (slot.clone(), sender.clone());
        let sender_now = self.sender_used.get(&sender_key).copied().unwrap_or(0);
        if sender_now + size > self.limits.per_friend_bytes / 2 {
            return Err(Refusal::SenderFull);
        }

        let id = self.next_id;
        self.next_id += 1;
        self.total_used += size;
        *self.slot_used.entry(slot.clone()).or_insert(0) += size;
        *self.sender_used.entry(sender_key).or_insert(0) += size;
        self.entries.insert(
            id,
            Held {
                slot,
                sender,
                deposited_at: now,
                sealed,
            },
        );
        Ok(Receipt {
            deposit_id: id,
            held_until: now + EXPIRY_SECS,
        })
    }

    /// The blobs kept for `slot`, oldest first, with their ids. Nothing is
    /// deleted: the receiver acknowledges them with [`Holder::ack`].
    pub fn fetch(&mut self, now: u64, slot: &Slot) -> Vec<(u64, Vec<u8>)> {
        self.expire(now);
        self.entries
            .iter()
            .filter(|(_, held)| &held.slot == slot)
            .map(|(id, held)| (*id, held.sealed.clone()))
            .collect()
    }

    /// Deletes the blobs the receiver has taken for `slot`. Ids that aren't
    /// kept for that slot are ignored. Returns how many were deleted.
    pub fn ack(&mut self, slot: &Slot, ids: &[u64]) -> usize {
        let mut removed = 0;
        for id in ids {
            let is_slot = self.entries.get(id).is_some_and(|held| &held.slot == slot);
            if is_slot {
                self.remove(*id);
                removed += 1;
            }
        }
        removed
    }

    /// Every blob kept, oldest first, for saving.
    pub fn stored(&self) -> Vec<Stored<Slot, Sender>> {
        self.entries
            .iter()
            .map(|(id, held)| Stored {
                id: *id,
                slot: held.slot.clone(),
                sender: held.sender.clone(),
                deposited_at: held.deposited_at,
                sealed: held.sealed.clone(),
            })
            .collect()
    }

    /// A holder with the blobs saved earlier. Ids continue after the
    /// largest one, so an id is never handed out twice.
    pub fn restore(limits: Limits, stored: Vec<Stored<Slot, Sender>>) -> Self {
        let mut h = Holder::new(limits);
        for item in stored {
            let size = item.sealed.len() as u64;
            h.next_id = h.next_id.max(item.id + 1);
            h.total_used += size;
            *h.slot_used.entry(item.slot.clone()).or_insert(0) += size;
            *h.sender_used
                .entry((item.slot.clone(), item.sender.clone()))
                .or_insert(0) += size;
            h.entries.insert(
                item.id,
                Held {
                    slot: item.slot,
                    sender: item.sender,
                    deposited_at: item.deposited_at,
                    sealed: item.sealed,
                },
            );
        }
        h
    }

    /// Deletes every blob kept for `slot`, for when it stops being a friend.
    /// Returns how many were deleted.
    pub fn drop_slot(&mut self, slot: &Slot) -> usize {
        let ids: Vec<u64> = self
            .entries
            .iter()
            .filter(|(_, held)| &held.slot == slot)
            .map(|(id, _)| *id)
            .collect();
        for id in &ids {
            self.remove(*id);
        }
        ids.len()
    }

    /// Deletes every blob whose time is up.
    pub fn expire(&mut self, now: u64) -> usize {
        let expired: Vec<u64> = self
            .entries
            .iter()
            .filter(|(_, held)| now >= held.deposited_at + EXPIRY_SECS)
            .map(|(id, _)| *id)
            .collect();
        for id in &expired {
            self.remove(*id);
        }
        expired.len()
    }

    fn remove(&mut self, id: u64) {
        let Some(held) = self.entries.remove(&id) else {
            return;
        };
        let size = held.sealed.len() as u64;
        self.total_used -= size;
        if let Some(used) = self.slot_used.get_mut(&held.slot) {
            *used -= size;
            if *used == 0 {
                self.slot_used.remove(&held.slot);
            }
        }
        let sender_key = (held.slot, held.sender);
        if let Some(used) = self.sender_used.get_mut(&sender_key) {
            *used -= size;
            if *used == 0 {
                self.sender_used.remove(&sender_key);
            }
        }
    }
}

#[cfg(test)]
mod tests;
