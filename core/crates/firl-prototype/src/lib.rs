//! # firl core
//!
//! A chat where you can only talk to people you have met in person.
//!
//! - [`identity`]: each phone's key pair. Your public key is your identity.
//! - [`metcert`]: the in-person exchange (mutual QR scan + Bluetooth) that
//!   produces a [`MetCert`](metcert::MetCert) signed by both people.
//! - [`message`]: signed messages, numbered per author (1, 2, 3, ...).
//! - [`group`]: one phone's copy of a group chat. It enforces the rules:
//!   everyone in a group has met everyone else, signatures are valid, and
//!   removed members are cut off.
//! - [`guardian`]: parent/child supervision. A child's contacts only count
//!   once a parent approves them.
//! - [`sync`]: catching up after being offline using version vectors, asking
//!   whichever phone responds first (re-exported from `firl_engine::sync`).
//! - [`sim`]: a simulated set of phones for testing all of the above.
//! - [`runs`]: random runs from one seed, with faults, checked at the end.
//! - [`seed`]: seeded randomness, so a simulator run replays from one number.
//!
//! Networking (iroh / Bluetooth) and encryption are not in this crate yet: the
//! sync code is "sans-IO", so a real transport can drive it later.

pub mod group;
pub mod guardian;
pub mod identity;
pub mod message;
pub mod metcert;
pub mod persist;
pub mod runs;
pub mod seed;
pub mod sim;
pub use firl_engine::sync;

pub use group::{Reject, Replica};
pub use guardian::{Approval, GuardianCert};
pub use identity::{Identity, PublicId};
pub use message::{Body, Envelope, GroupId};
pub use metcert::{Exchange, ExchangeError, MetCert, QrPayload};
pub use sync::{Planner, Request, Response, VersionVector};
