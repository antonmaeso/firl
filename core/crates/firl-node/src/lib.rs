//! # firl-node
//!
//! One phone's firl core (fast track A.2, ADR 0033): its identity, contacts,
//! groups, encryption sessions, outbox and unsent messages, kept in a [`firl_ports::Store`],
//! driving `firl-rules` and `firl-engine`. Commands return the packets to
//! send; [`driver`] carries them over a [`firl_ports::Transport`].
//!
//! Durable by construction: every change is saved in one batch before
//! anything it produced leaves the phone (K25, K28, K32, K33).

#![deny(missing_docs)]

// ADR 0034: hour-long meeting codes must never reach a release build.
#[cfg(all(feature = "test-codes", not(debug_assertions)))]
compile_error!(
    "`test-codes` is for testing only and can't be in a release build; \
     use `--profile testing` instead of `--release`"
);

mod amigos;
mod delivery;
pub mod directory;
pub mod driver;
#[cfg(feature = "host")]
pub mod host;
mod identity;
pub mod mail_log;
pub mod mailbox;
#[cfg(feature = "dev")]
pub mod meet;
pub mod meeting;
mod names;
mod node;
pub mod notes;
mod opened;
pub mod own_move;
mod persist;
mod recovery;
mod relay;
pub mod replica;
mod unfriend;
mod unread;
mod unsent;
pub mod vouch;
pub mod waiting_chat;
mod wake;
pub mod watch;
pub mod words;

pub use directory::MOVED_CARD_SECS;
/// The relay dev builds use unless told otherwise (ADR 0040).
#[cfg(all(feature = "dev", feature = "host"))]
pub use firl_net_iroh::public_test_relay;
/// Dev builds only (ADR 0066): how many friends must vouch for a new phone.
#[cfg(feature = "dev")]
pub use firl_protocol::records::dev_vouches;
pub use firl_protocol::records::GroupId;
pub use firl_rules::Reject;
pub use firl_types::PublicKey;
pub use firl_wake::{PushAddress, ServerPublicKey};
pub use identity::Identity;
pub use names::MAX_NAME_CHARS;
pub use node::WordsWait;
pub use node::{
    Asked, ChatLine, Contact, Node, NodeError, Outgoing, SyncReport, SyncRun, ACK_DELAY_SECS,
    MAX_MESSAGE_CHARS, MAX_MESSAGE_WORDS,
};
pub use persist::LoadError;
pub use recovery::{check_recovery_words, WordsCheck};
pub use relay::Helper;
pub use unread::Summary;
pub use unsent::Unsent;
pub use vouch::LostKey;
/// The transport a host phone uses.
#[cfg(feature = "host")]
pub type IrohNetHandle = firl_net_iroh::IrohNet;
