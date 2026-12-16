//! Chats waiting to be made (ADR 0064). A group needs proof that every two
//! members met; for two members who aren't this phone, only their phones
//! hold it. When none of those phones answers (their apps are closed), the
//! chat is kept here and the driver asks again, also after a restart and in
//! the background catch-up, until one answers: then it is made, the same as
//! if it had been made at once. Nothing here leaves the phone.

use crate::node::{Node, NodeError};
use crate::persist::Changes;
use firl_protocol::records::GroupId;
use firl_types::PublicKey;
use serde::{Deserialize, Serialize};

/// Why a waiting chat can't be made after all.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WaitProblem {
    /// These two never met: one of their phones said so.
    NotMet(PublicKey, PublicKey),
    /// This member is no longer a contact.
    NotAContact(PublicKey),
}

/// A chat this phone's owner started that can't be made yet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitingChat {
    /// Its number, this phone only.
    pub n: u64,
    /// The name it was given (may be empty).
    pub name: String,
    /// Who should be in it, besides this phone.
    pub members: Vec<PublicKey>,
    /// When it was started (this phone's clock).
    pub since: u64,
    /// Set once it can't be made: it stays, so the owner sees why, until
    /// they remove it.
    pub problem: Option<WaitProblem>,
}

impl Node {
    /// Keeps a chat to make once a member's phone answers. Returns its number.
    pub fn wait_for_chat(
        &mut self,
        name: &str,
        members: &[PublicKey],
        now: u64,
    ) -> Result<u64, NodeError> {
        if members.iter().any(|m| !self.contacts.contains_key(m)) {
            return Err(NodeError::NotAContact);
        }
        let n = self.next_waiting_chat + 1;
        let w = WaitingChat {
            n,
            name: name.to_owned(),
            members: members.to_vec(),
            since: now,
            problem: None,
        };
        self.waiting_chats.insert(n, w);
        self.next_waiting_chat = n;
        let c = Changes {
            waiting_chats: [n].into(),
            next_waiting_chat: true,
            ..Changes::default()
        };
        if let Err(e) = self.commit(c) {
            self.waiting_chats.remove(&n);
            return Err(e);
        }
        Ok(n)
    }

    /// The chats waiting to be made, oldest first.
    pub fn waiting_chats(&self) -> impl Iterator<Item = &WaitingChat> {
        self.waiting_chats.values()
    }

    /// Waiting chat `n`, if it is still waiting (or failed).
    pub fn waiting_chat(&self, n: u64) -> Option<&WaitingChat> {
        self.waiting_chats.get(&n)
    }

    /// The group waiting chat `n` became, if it was made since this phone
    /// started (a screen showing it can move on to the chat).
    pub fn made_from_waiting(&self, n: u64) -> Option<GroupId> {
        self.made_chats.get(&n).copied()
    }

    /// The owner gives up on waiting chat `n`.
    pub fn cancel_waiting_chat(&mut self, n: u64) -> Result<(), NodeError> {
        let w = self
            .waiting_chats
            .remove(&n)
            .ok_or(NodeError::UnknownGroup)?;
        if let Err(e) = self.commit(Changes {
            waiting_chats: [n].into(),
            ..Changes::default()
        }) {
            self.waiting_chats.insert(n, w);
            return Err(e);
        }
        Ok(())
    }

    /// Waiting chat `n` was made as `group`.
    pub(crate) fn waiting_chat_made(&mut self, n: u64, group: GroupId) -> Result<(), NodeError> {
        self.made_chats.insert(n, group);
        self.cancel_waiting_chat(n)
    }

    /// Waiting chat `n` can't be made: kept with the reason.
    pub(crate) fn waiting_chat_failed(
        &mut self,
        n: u64,
        problem: WaitProblem,
    ) -> Result<(), NodeError> {
        let Some(w) = self.waiting_chats.get_mut(&n) else {
            return Ok(());
        };
        w.problem = Some(problem);
        self.commit(Changes {
            waiting_chats: [n].into(),
            ..Changes::default()
        })
    }
}
