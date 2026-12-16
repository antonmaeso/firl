//! Three Amigos recovery (ADR 0063): friends chosen by the owner vouch, in
//! person, for the new phone of someone who lost theirs.
//!
//! This part: **choosing the friends**. The owner picks at least 3
//! contacts; the phone signs a new [`RecoveryCert`] naming them and
//! - posts it into every group it is active in
//!   (`KeyChange::RecoveryUpdate`): there it counts 48 hours later, unless
//!   this key cancels in between (protocol version 2, `firl-rules`);
//! - hands it to every contact (a `Proofs` packet; contacts not reached
//!   get it at the next catch-up). A contact that already had a cert for
//!   this phone counts the new one after the same 48 hours
//!   ([`Node::contact_recovery_at`]), so whoever holds an unlocked phone
//!   can't swap in their own friends at once.
//!
//! The words, if set up, stay valid: the new cert keeps the recovery key,
//! which needs the words to sign again (they are never kept).

use crate::node::{Node, NodeError, Outgoing};
use crate::persist::Changes;
use firl_crypto::recovery::RecoverySecret;
use firl_protocol::records::{
    min_recovery_friends, Body, KeyChange, RecoveryBody, RecoveryCert, SOCIAL_RECOVERY_DELAY_SECS,
};
use firl_protocol::ProtocolVersion;
use firl_types::PublicKey;

impl Node {
    /// The friends this phone's owner chose to vouch for them (empty if none).
    pub fn recovery_friends(&self) -> Vec<PublicKey> {
        self.my_recovery
            .as_ref()
            .map(|c| c.body.friends.clone())
            .unwrap_or_default()
    }

    /// The owner chooses `friends` (at least 3 contacts) to vouch for them
    /// if they lose this phone (ADR 0063). With words set up, `words` must
    /// be them, so the new cert keeps the recovery key. Returns the pokes
    /// for the groups it was posted into; [`Node::recovery_cert_owed`] lists
    /// the contacts still to be told.
    pub fn choose_recovery_friends(
        &mut self,
        friends: &[PublicKey],
        words: Option<&str>,
        now: u64,
    ) -> Result<Outgoing, NodeError> {
        let me = self.id();
        let mut chosen = friends.to_vec();
        chosen.sort();
        chosen.dedup();
        if chosen.len() < min_recovery_friends() {
            return Err(NodeError::Recovery("choose at least 3 friends"));
        }
        if chosen
            .iter()
            .any(|f| *f == me || !self.contacts.contains_key(f))
        {
            return Err(NodeError::Recovery("friends must be people you met"));
        }
        let old = self.my_recovery.clone();
        let secret = match (old.as_ref().and_then(|c| c.body.recovery), words) {
            (None, _) => None,
            (Some(_), None) => {
                return Err(NodeError::Recovery("type your words to keep them working"))
            }
            (Some(r), Some(w)) => {
                let s = RecoverySecret::from_words(w)
                    .map_err(|_| NodeError::Recovery("those aren't your words"))?;
                if s.public_key() != r {
                    return Err(NodeError::Recovery("those aren't your words"));
                }
                Some(s)
            }
        };
        // Newer than any cert this phone made before, even with a clock
        // that went back.
        let created_at = old.as_ref().map_or(now, |c| now.max(c.body.created_at + 1));
        let body = RecoveryBody {
            version: ProtocolVersion::CURRENT,
            key: me,
            recovery: secret.as_ref().map(RecoverySecret::public_key),
            friends: chosen,
            created_at,
        };
        let id = self.identity.clone();
        let cert = RecoveryCert::sign(
            body,
            |b| {
                id.sign(b)
                    .map_err(|_| NodeError::Recovery("the device key didn't sign"))
            },
            |b| {
                Ok(secret
                    .as_ref()
                    .expect("signed only with a recovery key")
                    .sign(b)
                    .expect("infallible"))
            },
        )?;
        self.my_recovery = Some(cert.clone());
        self.cert_owed = self.contacts.keys().copied().collect();
        self.commit(Changes {
            recovery: true,
            cert_owed: true,
            ..Changes::default()
        })?;
        let mut out = Outgoing::default();
        let groups: Vec<_> = self
            .groups
            .iter()
            .filter(|(_, g)| g.is_active(me))
            .map(|(id, _)| *id)
            .collect();
        for group in groups {
            let update = Body::KeyChange(KeyChange::RecoveryUpdate(cert.clone()));
            if self.post(group, update, now).is_ok() {
                out.pokes.extend(self.poke_all(group).pokes);
            }
        }
        Ok(out)
    }

    /// Contacts that haven't been handed this phone's latest recovery cert.
    pub fn recovery_cert_owed(&self) -> Vec<PublicKey> {
        self.cert_owed
            .iter()
            .copied()
            .filter(|k| self.contacts.contains_key(k))
            .collect()
    }

    /// `contact` has this phone's latest recovery cert.
    pub(crate) fn recovery_cert_given(&mut self, contact: PublicKey) {
        if self.cert_owed.remove(&contact) {
            let _ = self.commit(Changes {
                cert_owed: true,
                ..Changes::default()
            });
        }
    }

    /// Recovery certs a contact sent (with proofs, or after choosing
    /// friends). The first one counts at once; a newer one replaces it 48
    /// hours after it arrived (ADR 0063), so a thief holding the phone
    /// can't name their own friends at once.
    pub fn learn_recovery(&mut self, from: PublicKey, certs: &[RecoveryCert], now: u64) {
        if !self.contacts.contains_key(&from) {
            return;
        }
        let Some(cert) = certs
            .iter()
            .filter(|c| c.body.key == from && c.verify().is_ok())
            .max_by_key(|c| c.body.created_at)
        else {
            return;
        };
        self.settle_contact_recovery(from, now);
        let mut c = Changes::default();
        match self.contact_recovery.get(&from) {
            None => {
                self.contact_recovery.insert(from, cert.clone());
                c.contact_recovery.insert(from);
            }
            Some(known) => {
                let newest = self
                    .contact_recovery_next
                    .get(&from)
                    .map_or(known.body.created_at, |(n, _)| n.body.created_at);
                if cert.body.created_at <= newest {
                    return;
                }
                self.contact_recovery_next.insert(from, (cert.clone(), now));
                c.contact_recovery_next.insert(from);
            }
        }
        let _ = self.commit(c);
    }

    /// A newer cert whose 48 hours passed replaces the contact's cert.
    fn settle_contact_recovery(&mut self, id: PublicKey, now: u64) {
        let due = self
            .contact_recovery_next
            .get(&id)
            .is_some_and(|(_, seen)| now >= seen.saturating_add(SOCIAL_RECOVERY_DELAY_SECS));
        if due {
            if let Some((cert, _)) = self.contact_recovery_next.remove(&id) {
                self.contact_recovery.insert(id, cert);
                let mut c = Changes::default();
                c.contact_recovery.insert(id);
                c.contact_recovery_next.insert(id);
                let _ = self.commit(c);
            }
        }
    }

    /// The recovery cert of contact `id` that counts at `now`: a newer one
    /// they sent counts 48 hours after it arrived.
    pub fn contact_recovery_at(&self, id: PublicKey, now: u64) -> Option<&RecoveryCert> {
        match self.contact_recovery_next.get(&id) {
            Some((next, seen)) if now >= seen.saturating_add(SOCIAL_RECOVERY_DELAY_SECS) => {
                Some(next)
            }
            _ => self.contact_recovery.get(&id),
        }
    }
}
