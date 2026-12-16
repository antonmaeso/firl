//! The `Directory` port: a public, company-free place where a phone can
//! leave a small value for people who know where to look (ADR 0047).
//!
//! Used for recovery discovery (roadmap 2.5): a recovered phone leaves its
//! "I moved" card in a slot derived from its recovery public key, which only
//! its contacts know. Values are opaque here: the caller seals and signs
//! what it publishes, and checks everything it finds, because **anyone who
//! can compute a slot can write to it**, and a slot may hold several values
//! at once (different writers, different ages).
//!
//! Adapters: [`MemoryDirectory`] (tests), `firl-net-iroh`'s Mainline DHT
//! directory (BitTorrent's distributed hash table: no company, no firl
//! server).

use crate::transport::BoxFuture;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// Where a value lives: 32 bytes the caller derives (never a raw key).
pub type Slot = [u8; 32];

/// The largest value a directory must hold (BEP 44 allows 1000 bytes,
/// with room for its own framing).
pub const MAX_DIRECTORY_VALUE: usize = 990;

/// Why a directory call failed. Either way: try again later.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DirectoryError {
    /// The directory couldn't be reached (offline, no peers, timed out).
    Unreachable(String),
    /// The value is larger than [`MAX_DIRECTORY_VALUE`]; nothing was sent.
    TooLarge,
}

impl std::fmt::Display for DirectoryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DirectoryError::Unreachable(e) => write!(f, "directory unreachable: {e}"),
            DirectoryError::TooLarge => f.write_str("value too large for the directory"),
        }
    }
}

impl std::error::Error for DirectoryError {}

/// A public directory of small values (ADR 0047).
///
/// Contract (checked by [`crate::directory_contract`] for each adapter):
/// - after `publish(slot, v)` succeeds, `lookup(slot)` returns `v` among
///   its values (until the adapter's expiry: callers republish);
/// - a newer `publish` to the same slot is found (an older one may be too);
/// - `lookup` of a slot nobody published to returns nothing;
/// - a value over [`MAX_DIRECTORY_VALUE`] is refused with
///   [`DirectoryError::TooLarge`];
/// - values come back byte for byte; nothing is checked or interpreted.
pub trait Directory: Send + Sync {
    /// Leaves `value` in `slot`.
    fn publish<'a>(
        &'a self,
        slot: Slot,
        value: Vec<u8>,
    ) -> BoxFuture<'a, Result<(), DirectoryError>>;

    /// Everything found in `slot`, in no particular order, unchecked.
    fn lookup<'a>(&'a self, slot: Slot) -> BoxFuture<'a, Result<Vec<Vec<u8>>, DirectoryError>>;
}

impl<D: Directory + ?Sized> Directory for Arc<D> {
    fn publish<'a>(
        &'a self,
        slot: Slot,
        value: Vec<u8>,
    ) -> BoxFuture<'a, Result<(), DirectoryError>> {
        (**self).publish(slot, value)
    }

    fn lookup<'a>(&'a self, slot: Slot) -> BoxFuture<'a, Result<Vec<Vec<u8>>, DirectoryError>> {
        (**self).lookup(slot)
    }
}

/// How many values [`MemoryDirectory`] keeps per slot (newest first).
const KEPT_PER_SLOT: usize = 4;

/// An in-memory directory shared by every clone (tests, simulations).
/// Keeps the last few values of each slot, newest first, like a DHT whose
/// nodes hold different versions.
#[derive(Clone, Default)]
pub struct MemoryDirectory {
    slots: Arc<Mutex<BTreeMap<Slot, Vec<Vec<u8>>>>>,
    offline: Arc<Mutex<bool>>,
}

impl MemoryDirectory {
    /// An empty directory.
    pub fn new() -> Self {
        Self::default()
    }

    /// Makes every call fail as unreachable (or work again).
    pub fn set_offline(&self, offline: bool) {
        *self.offline.lock().unwrap_or_else(|e| e.into_inner()) = offline;
    }

    /// Writes `value` into `slot` as anyone could (tests: forgeries).
    pub fn plant(&self, slot: Slot, value: Vec<u8>) {
        let mut slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        let kept = slots.entry(slot).or_default();
        kept.retain(|v| *v != value);
        kept.insert(0, value);
        kept.truncate(KEPT_PER_SLOT);
    }

    fn check(&self) -> Result<(), DirectoryError> {
        if *self.offline.lock().unwrap_or_else(|e| e.into_inner()) {
            Err(DirectoryError::Unreachable("offline".into()))
        } else {
            Ok(())
        }
    }
}

impl Directory for MemoryDirectory {
    fn publish<'a>(
        &'a self,
        slot: Slot,
        value: Vec<u8>,
    ) -> BoxFuture<'a, Result<(), DirectoryError>> {
        let result = self.check().and_then(|()| {
            if value.len() > MAX_DIRECTORY_VALUE {
                return Err(DirectoryError::TooLarge);
            }
            self.plant(slot, value);
            Ok(())
        });
        Box::pin(std::future::ready(result))
    }

    fn lookup<'a>(&'a self, slot: Slot) -> BoxFuture<'a, Result<Vec<Vec<u8>>, DirectoryError>> {
        let result = self.check().map(|()| {
            self.slots
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(&slot)
                .cloned()
                .unwrap_or_default()
        });
        Box::pin(std::future::ready(result))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block_on<F: std::future::Future>(f: F) -> F::Output {
        let mut f = std::pin::pin!(f);
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        loop {
            if let std::task::Poll::Ready(v) = f.as_mut().poll(&mut cx) {
                return v;
            }
        }
    }

    #[test]
    fn an_offline_directory_fails_and_keeps_nothing() {
        let d = MemoryDirectory::new();
        d.set_offline(true);
        assert!(matches!(
            block_on(d.publish([1; 32], vec![1])),
            Err(DirectoryError::Unreachable(_))
        ));
        d.set_offline(false);
        assert!(block_on(d.lookup([1; 32])).unwrap().is_empty());
        assert!(!DirectoryError::TooLarge.to_string().is_empty());
    }

    #[test]
    fn only_the_last_few_values_are_kept() {
        let d = MemoryDirectory::new();
        for i in 0..10u8 {
            d.plant([0; 32], vec![i]);
        }
        let got = block_on(d.lookup([0; 32])).unwrap();
        assert_eq!(got, vec![vec![9], vec![8], vec![7], vec![6]]);
    }
}
