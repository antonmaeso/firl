//! # firl-node
//!
//! One phone's firl core (fast track A.2, ADR 0033): its identity, contacts,
//! groups, encryption sessions and outbox, kept in a [`firl_ports::Store`],
//! driving `firl-rules` and `firl-engine`. Commands return the packets to
//! send; [`driver`] carries them over a [`firl_ports::Transport`].
//!
//! Durable by construction: every change is saved in one batch before
//! anything it produced leaves the phone (K25, K28, K32, K33).

#![deny(missing_docs)]

pub mod driver;
#[cfg(all(feature = "dev", feature = "host"))]
pub mod host;
mod identity;
#[cfg(feature = "dev")]
pub mod meet;
mod node;
mod persist;
pub mod replica;

pub use firl_protocol::records::GroupId;
pub use firl_types::PublicKey;
pub use identity::Identity;
pub use node::{ChatLine, Contact, Node, NodeError, Outgoing, SyncReport, SyncRun, ACK_DELAY_SECS};
pub use persist::LoadError;
/// The transport a host phone uses.
#[cfg(feature = "host")]
pub type IrohNetHandle = firl_net_iroh::IrohNet;
