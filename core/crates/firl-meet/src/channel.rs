//! The encrypted channel left after the handshake, for confirming.

use crate::wire::Msg;
use crate::MeetError;
use firl_protocol::records::Direct;
use firl_protocol::{decode_canonical, encode};
use firl_types::Signature;
use serde::{Deserialize, Serialize};
use snow::StatelessTransportState;
use std::collections::BTreeSet;

/// Most messages one side reads on a channel: a meeting needs a handful.
const MAX_MESSAGES: usize = 64;

/// What travels on the channel once both screens show the emoji.
#[derive(Clone, Serialize, Deserialize)]
pub enum Inner {
    /// The sender's owner confirmed: its signature over the MetCert body,
    /// and the first Olm message (the Hello) if it starts the session.
    Confirm {
        /// The sender's MetCert signature.
        sig: Signature,
        /// The pairwise session's first message, if any.
        olm: Option<Direct>,
    },
    /// Noted; this phone's owner hasn't confirmed yet.
    Waiting,
    /// The sender's owner said "not them", or gave up.
    Cancel,
    /// Noted.
    Ack,
    /// A words-and-friends recovery step (ADR 0069), added after both have
    /// confirmed: the encoded request, or its answer. Opaque here; the node
    /// decodes it. Only sent by a meeting that is in recovery.
    Words(Vec<u8>),
}

impl std::fmt::Debug for Inner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Inner::Confirm { .. } => "Confirm(..)",
            Inner::Waiting => "Waiting",
            Inner::Cancel => "Cancel",
            Inner::Ack => "Ack",
            Inner::Words(_) => "Words(..)",
        })
    }
}

/// Noise transport keys, with explicit nonces: requests and answers go
/// both ways and may cross, so neither side relies on order.
pub struct Channel {
    keys: StatelessTransportState,
    session: [u8; 32],
    next: u64,
    seen: BTreeSet<u64>,
}

impl std::fmt::Debug for Channel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Channel(..)")
    }
}

impl Channel {
    pub(crate) fn new(keys: StatelessTransportState, session: [u8; 32]) -> Channel {
        Channel {
            keys,
            session,
            next: 0,
            seen: BTreeSet::new(),
        }
    }

    /// Encrypts `inner` for the other phone.
    pub fn seal(&mut self, inner: &Inner) -> Msg {
        let plain = encode(inner);
        let nonce = self.next;
        self.next += 1;
        let mut buf = vec![0u8; plain.len() + 16];
        let n = self
            .keys
            .write_message(nonce, &plain, &mut buf)
            .expect("the buffer fits");
        buf.truncate(n);
        Msg::Sealed {
            session: self.session,
            nonce,
            bytes: buf,
        }
    }

    /// Decrypts a message from the other phone. Each nonce is read once.
    pub fn open(&mut self, msg: &Msg) -> Result<Inner, MeetError> {
        let Msg::Sealed {
            session,
            nonce,
            bytes,
        } = msg
        else {
            return Err(MeetError::OutOfTurn);
        };
        if *session != self.session || self.seen.contains(nonce) || self.seen.len() >= MAX_MESSAGES
        {
            return Err(MeetError::NotThisMeeting);
        }
        let mut buf = vec![0u8; bytes.len()];
        let n = self
            .keys
            .read_message(*nonce, bytes, &mut buf)
            .map_err(|_| MeetError::Broken)?;
        self.seen.insert(*nonce);
        decode_canonical(&buf[..n]).map_err(|_| MeetError::Malformed)
    }
}
