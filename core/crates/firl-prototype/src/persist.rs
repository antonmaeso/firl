//! Saving a simulated phone to a [`Store`] and loading it back (roadmap 1.7):
//! the kill-and-restart scenario.
//!
//! What's saved: contacts, guardian links, approvals, recovery certs, held
//! revocations and key changes, this phone's own earlier key changes, encryption keys and sessions, and every
//! group message (stored or still waiting). Group state isn't saved: it is
//! rebuilt by replaying the messages (the rules are deterministic).
//!
//! What isn't: the identity key (it lives in the phone's secure hardware)
//! and the simulator's knobs (online, latency, …).
//!
//! Each save is one atomic batch that replaces the previous snapshot, so a
//! crash mid-save leaves the last complete one.

use crate::group::Replica;
use crate::sim::Phone;
use firl_engine::sessions::Sessions;
use firl_ports::{Batch, Store, StoreError};
use firl_protocol::records::{
    CarriedMove, DeviceKeys, Envelope, GroupId, GroupRevocation, KeyChange,
};
use firl_protocol::{decode_canonical, encode, from_frame, to_frame, Record};
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::collections::HashMap;

const TABLES: [&str; 11] = [
    "contacts",
    "guardians",
    "approvals",
    "contact_recovery",
    "own",
    "held",
    "moves",
    "own_moves",
    "device",
    "crypto",
    "messages",
];

/// Why a saved phone couldn't be loaded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadError {
    /// The store failed (e.g. wrong database key).
    Store(StoreError),
    /// Something saved doesn't decode (or belongs to another identity).
    Damaged(&'static str),
    /// Nothing saved yet.
    Empty,
}

impl From<StoreError> for LoadError {
    fn from(e: StoreError) -> Self {
        LoadError::Store(e)
    }
}

fn idx(i: usize) -> Vec<u8> {
    (i as u32).to_be_bytes().to_vec()
}

fn frames<R: Record>(b: Batch, table: &str, items: &[R]) -> Batch {
    items
        .iter()
        .enumerate()
        .fold(b, |b, (i, r)| b.put(table, idx(i), to_frame(r)))
}

fn values<S: Serialize>(b: Batch, table: &str, items: &[S]) -> Batch {
    items
        .iter()
        .enumerate()
        .fold(b, |b, (i, v)| b.put(table, idx(i), encode(v)))
}

/// The batch that replaces `phone`'s saved snapshot with its current state.
pub fn snapshot(phone: &Phone) -> Batch {
    let mut b = TABLES.iter().fold(Batch::new(), |b, t| b.clear(t));
    b = frames(b, "contacts", &phone.contacts);
    b = frames(b, "guardians", &phone.guardians);
    b = frames(b, "approvals", &phone.approvals);
    b = frames(b, "contact_recovery", &phone.contact_recovery);
    if let Some(c) = &phone.recovery_cert {
        b = b.put("own", *b"recovery_cert", to_frame(c));
    }
    b = values(b, "held", &phone.held);
    b = values(b, "moves", &phone.moves);
    b = values(b, "own_moves", &phone.own_moves);
    b = b.put("device", *b"keys", to_frame(&phone.device_keys));
    b = b.put("crypto", *b"sessions", phone.crypto.save(&phone.pickle_key));
    let mut groups: Vec<&GroupId> = phone.groups.keys().collect();
    groups.sort();
    for g in groups {
        for (i, env) in phone.groups[g].rules().envelopes().enumerate() {
            let mut key = g.0.to_vec();
            key.extend(idx(i));
            b = b.put("messages", key, to_frame(env));
        }
    }
    b
}

/// Saves `phone` into its store (if it has one).
pub fn save(phone: &mut Phone) -> Result<(), StoreError> {
    let batch = snapshot(phone);
    match phone.store.as_mut() {
        Some(store) => store.write(batch),
        None => Ok(()),
    }
}

fn read_frames<R: Record>(store: &dyn Store, table: &str) -> Result<Vec<R>, LoadError> {
    store
        .scan(table, b"")?
        .into_iter()
        .map(|(_, v)| from_frame(&v).map_err(|_| LoadError::Damaged("record")))
        .collect()
}

fn read_values<T: Serialize + DeserializeOwned>(
    store: &dyn Store,
    table: &str,
) -> Result<Vec<T>, LoadError> {
    store
        .scan(table, b"")?
        .into_iter()
        .map(|(_, v)| decode_canonical(&v).map_err(|_| LoadError::Damaged("value")))
        .collect()
}

/// Loads the saved state into `phone` (which keeps its identity, store,
/// pickle key and simulator knobs), replacing everything else.
pub fn load(phone: &mut Phone) -> Result<(), LoadError> {
    let store = phone.store.as_deref().ok_or(LoadError::Empty)?;
    let me = phone.identity.id();
    let device: DeviceKeys = store
        .get("device", b"keys")?
        .ok_or(LoadError::Empty)
        .and_then(|f| from_frame(&f).map_err(|_| LoadError::Damaged("device keys")))?;
    if device.key != me {
        return Err(LoadError::Damaged("another identity's data"));
    }
    let crypto_bytes = store
        .get("crypto", b"sessions")?
        .ok_or(LoadError::Damaged("no sessions"))?;
    let crypto = Sessions::restore(me, &crypto_bytes, &phone.pickle_key)
        .map_err(|_| LoadError::Damaged("sessions"))?;
    let recovery_cert = match store.get("own", b"recovery_cert")? {
        Some(f) => Some(from_frame(&f).map_err(|_| LoadError::Damaged("recovery cert"))?),
        None => None,
    };
    let mut groups: HashMap<GroupId, Replica> = HashMap::new();
    for (k, v) in store.scan("messages", b"")? {
        let g = GroupId(
            k.get(..32)
                .and_then(|s| s.try_into().ok())
                .ok_or(LoadError::Damaged("message key"))?,
        );
        let env: Envelope = from_frame(&v).map_err(|_| LoadError::Damaged("message"))?;
        // Every saved message was stored or waiting before; void ones are
        // stored too (their `Err` only reports the outcome).
        let _ = groups
            .entry(g)
            .or_insert_with(|| Replica::new(g))
            .insert(env);
    }
    phone.contacts = read_frames(store, "contacts")?;
    phone.guardians = read_frames(store, "guardians")?;
    phone.approvals = read_frames(store, "approvals")?;
    phone.contact_recovery = read_frames(store, "contact_recovery")?;
    phone.held = read_values::<GroupRevocation>(store, "held")?;
    phone.moves = read_values::<KeyChange>(store, "moves")?;
    phone.own_moves = read_values::<CarriedMove>(store, "own_moves")?;
    phone.recovery_cert = recovery_cert;
    phone.device_keys = device;
    phone.crypto = crypto;
    phone.groups = groups;
    Ok(())
}
