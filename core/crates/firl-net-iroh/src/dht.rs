//! The `Directory` port over the **Mainline DHT** (BitTorrent's distributed
//! hash table; BEP 44 mutable items), ADR 0047.
//!
//! Millions of independent nodes, no company and no firl server: a value
//! lives on the ~20 nodes closest to its slot for a few hours, so the
//! publisher republishes (`firl-node`'s driver does, hourly).
//!
//! BEP 44 items are signed by an Ed25519 key, and readers name that key to
//! find them. The key's seed is the slot itself: the slot is already a
//! hash of a firl label and a public key, so whoever can compute the slot
//! (and only they) can find and write the item. Values are checked by the
//! caller, never trusted (see `firl_ports::Directory`).

use firl_ports::{BoxFuture, Directory, DirectoryError, Slot, MAX_DIRECTORY_VALUE};
use futures_lite::StreamExt;
use mainline::async_dht::AsyncDht;
use mainline::{Dht, MutableItem, SigningKey};
use std::net::Ipv4Addr;

/// BEP 44 salt: keeps firl's items apart from anything else signed with
/// the same key (there is none, but it costs nothing).
const SALT: &[u8] = b"firl/1";

/// A directory on the Mainline DHT.
#[derive(Clone, Debug)]
pub struct MainlineDirectory {
    dht: AsyncDht,
}

fn unreachable(e: impl std::fmt::Display) -> DirectoryError {
    DirectoryError::Unreachable(e.to_string())
}

impl MainlineDirectory {
    /// A client of the public DHT, joining through Mainline's usual
    /// bootstrap nodes (only used to find other nodes; any node will do).
    pub fn public() -> std::io::Result<Self> {
        Ok(MainlineDirectory {
            dht: Dht::client()?.as_async(),
        })
    }

    /// A client joining through `bootstrap` (`host:port` of any DHT
    /// nodes, e.g. one on the user's own relay machine) instead.
    pub fn with_bootstrap(bootstrap: &[String]) -> std::io::Result<Self> {
        let dht = Dht::builder().bootstrap(bootstrap).build()?;
        Ok(MainlineDirectory {
            dht: dht.as_async(),
        })
    }

    /// A client on this machine only, joining a local test network
    /// (`mainline::Testnet`). For tests.
    pub fn local(bootstrap: &[String]) -> std::io::Result<Self> {
        let dht = Dht::builder()
            .bootstrap(bootstrap)
            .bind_address(Ipv4Addr::LOCALHOST)
            .build()?;
        Ok(MainlineDirectory {
            dht: dht.as_async(),
        })
    }

    fn signer(slot: &Slot) -> SigningKey {
        SigningKey::from_bytes(slot)
    }
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

impl Directory for MainlineDirectory {
    fn publish<'a>(
        &'a self,
        slot: Slot,
        value: Vec<u8>,
    ) -> BoxFuture<'a, Result<(), DirectoryError>> {
        Box::pin(async move {
            if value.len() > MAX_DIRECTORY_VALUE {
                return Err(DirectoryError::TooLarge);
            }
            let signer = Self::signer(&slot);
            let key = signer.verifying_key().to_bytes();
            // Newer than what is there, so nodes take it (BEP 44).
            let recent = self.dht.get_mutable_most_recent(&key, Some(SALT)).await;
            let cas = recent.as_ref().map(MutableItem::seq);
            let seq = now_secs().max(cas.map_or(0, |s| s.saturating_add(1)));
            let item = MutableItem::new(signer, &value, seq, Some(SALT));
            self.dht
                .put_mutable(item, cas)
                .await
                .map(|_| ())
                .map_err(unreachable)
        })
    }

    fn lookup<'a>(&'a self, slot: Slot) -> BoxFuture<'a, Result<Vec<Vec<u8>>, DirectoryError>> {
        Box::pin(async move {
            let key = Self::signer(&slot).verifying_key().to_bytes();
            let mut items = self.dht.get_mutable(&key, Some(SALT), None);
            let mut found: Vec<Vec<u8>> = Vec::new();
            while let Some(item) = items.next().await {
                let v = item.value().to_vec();
                if !found.contains(&v) {
                    found.push(v);
                }
            }
            Ok(found)
        })
    }
}
