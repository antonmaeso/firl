//! Wake-up tokens (roadmap 2.4, ADR 0046).
//!
//! This phone keeps its own push address and the wake-up server's public
//! key, and seals the address afresh for each contact
//! ([`Node::wake_token_for`]). It keeps the sealed token each contact gave
//! ([`Node::accept_wake_token`]), which it can't read, and hands it to the
//! server when that contact can't be reached ([`crate::driver::Driver`]).
//!
//! Handing tokens over the network needs a new pairwise message kind in
//! `firl-protocol` (consensus-critical), which waits for approval (K100);
//! until then the app or a test passes them by hand.

use crate::node::{Node, NodeError};
use crate::persist::Changes;
use firl_types::PublicKey;
use firl_wake::{PushAddress, ServerPublicKey, TokenError};

impl Node {
    /// Sets where this phone is woken (its UnifiedPush endpoint or FCM
    /// token, from the app) and the wake-up server's key. Saved. Contacts
    /// need a new token from [`Node::wake_token_for`] afterwards.
    pub fn set_push(
        &mut self,
        address: PushAddress,
        server: ServerPublicKey,
    ) -> Result<(), NodeError> {
        address.check().map_err(|_| NodeError::BadToken)?;
        let old = self.push.replace((address, server));
        let c = Changes {
            push: true,
            ..Changes::default()
        };
        if let Err(e) = self.commit(c) {
            self.push = old;
            return Err(e);
        }
        Ok(())
    }

    /// Stops this phone being woken (the person turned it off, or the
    /// push service unregistered it). Tokens contacts hold stop working
    /// once the push service drops the address.
    pub fn clear_push(&mut self) -> Result<(), NodeError> {
        let old = self.push.take();
        let c = Changes {
            push: true,
            ..Changes::default()
        };
        if let Err(e) = self.commit(c) {
            self.push = old;
            return Err(e);
        }
        Ok(())
    }

    /// This phone's push address and the server's key, if set.
    pub fn push(&self) -> Option<&(PushAddress, ServerPublicKey)> {
        self.push.as_ref()
    }

    /// A freshly sealed token for `contact` to wake this phone with. Each
    /// call seals again, so no two contacts hold the same bytes.
    pub fn wake_token_for(&self, contact: PublicKey) -> Option<Vec<u8>> {
        if !self.contacts.contains_key(&contact) {
            return None;
        }
        let (address, server) = self.push.as_ref()?;
        firl_wake::seal(address, *server).ok()
    }

    /// Keeps the sealed token contact `from` gave to wake their phone.
    /// Only a contact's, only something shaped like a token; a newer one
    /// replaces the older. Saved.
    pub fn accept_wake_token(&mut self, from: PublicKey, token: Vec<u8>) -> Result<(), NodeError> {
        if !self.contacts.contains_key(&from) {
            return Err(NodeError::NotAContact);
        }
        firl_wake::check_shape(&token).map_err(|_: TokenError| NodeError::BadToken)?;
        let old = self.wake_tokens.insert(from, token);
        let mut c = Changes::default();
        c.wake_tokens.insert(from);
        if let Err(e) = self.commit(c) {
            match old {
                Some(t) => self.wake_tokens.insert(from, t),
                None => self.wake_tokens.remove(&from),
            };
            return Err(e);
        }
        Ok(())
    }

    /// The token to wake `contact` with, if they gave one.
    pub fn wake_token_of(&self, contact: PublicKey) -> Option<&[u8]> {
        self.wake_tokens.get(&contact).map(Vec::as_slice)
    }

    /// Drops `contact`'s token (the server said their address is gone).
    pub fn forget_wake_token(&mut self, contact: PublicKey) -> Result<(), NodeError> {
        if self.wake_tokens.remove(&contact).is_none() {
            return Ok(());
        }
        let mut c = Changes::default();
        c.wake_tokens.insert(contact);
        self.commit(c)
    }
}
