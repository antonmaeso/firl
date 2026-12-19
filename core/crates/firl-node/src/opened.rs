//! Chat texts already decrypted, kept in memory so a chat isn't decrypted
//! again whenever something in it changes (K39). Never saved: a restarted
//! phone decrypts each message once more, the first time it is shown.

use firl_engine::sessions::Sessions;
use firl_protocol::records::{GroupId, Sealed};
use firl_types::PublicKey;
use std::collections::BTreeMap;
use std::hash::{BuildHasher, RandomState};

/// Decrypted chat texts by group, author and number.
#[derive(Default)]
pub(crate) struct Opened {
    /// The text, and a hash of the sealed message it came from: a text is
    /// used only for the same ciphertext.
    texts: BTreeMap<(GroupId, PublicKey, u64), (u64, String)>,
    /// Random per phone and per start, so nobody can make up a ciphertext
    /// with the same hash.
    hasher: RandomState,
}

impl Opened {
    /// The text of `author`'s message `seq` in `group`, decrypting it the
    /// first time; `None` while this phone has no key for it (not kept,
    /// so it's tried again once a key arrives).
    pub(crate) fn open(
        &mut self,
        crypto: &mut Sessions,
        group: GroupId,
        author: PublicKey,
        seq: u64,
        sealed: &Sealed,
    ) -> Option<String> {
        let hash = self
            .hasher
            .hash_one((sealed.session, sealed.ciphertext.as_slice()));
        let key = (group, author, seq);
        if let Some((h, text)) = self.texts.get(&key) {
            if *h == hash {
                return Some(text.clone());
            }
        }
        let bytes = crypto.open(group, author, sealed).ok()?;
        let text = String::from_utf8_lossy(&bytes).into_owned();
        self.texts.insert(key, (hash, text.clone()));
        Some(text)
    }

    /// Can `author`'s message `seq` be read? Decrypts it the first time.
    pub(crate) fn readable(
        &mut self,
        crypto: &mut Sessions,
        group: GroupId,
        author: PublicKey,
        seq: u64,
        sealed: &Sealed,
    ) -> bool {
        self.open(crypto, group, author, seq, sealed).is_some()
    }

    /// How many texts are kept (for tests).
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.texts.len()
    }
}
