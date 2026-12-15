//! # firl-rules
//!
//! Consensus-critical group rules. Every phone runs exactly this code, so
//! phones that hold the same messages agree on who is in a group, whatever
//! order the messages arrived in (ADR 0014, 0015, 0022).
//!
//! - [`Group`]: one phone's copy of a group: the signed log, causal
//!   delivery, the deterministic order and the replayed state.
//! - [`policy`]: the rule sets checked on every `Create` / `Add`
//!   ([`MeetPolicy`](policy::MeetPolicy): everyone has met everyone;
//!   [`GuardianPolicy`](policy::GuardianPolicy): supervised children only
//!   with approved people).
//! - Effects applied by the replay: leaving, majority-vote removal,
//!   "the unfriender leaves", "the child leaves when an approval is
//!   revoked", and "revocations win" over racing adds.
//!
//! Sans-IO: no clock, network, disk or randomness. Times come from records.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod group;
pub mod policy;
mod reject;

pub use group::{Clock, Group, Key, Outcome, Status, REPLAY_ROUNDS};
pub use reject::Reject;
