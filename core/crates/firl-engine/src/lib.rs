//! # firl-engine
//!
//! The protocol engine: pure logic, no network, disk or clock (callers pass
//! the time and deliver the messages).
//!
//! - [`sessions`]: end-to-end encryption (roadmap 1.6, ADR 0004, ADR 0024).
//!   Olm pairwise sessions set up at meetings; one Megolm sending session per
//!   member per group, shared over Olm; rotation after 100 messages, 7 days,
//!   or any change in who should read.
//! - [`sync`]: catching up with other members (roadmap 1.8, ADR 0018):
//!   version vectors, a first-responder fetch planner and the member-only
//!   responder.
//!
//! The meeting handshake and recovery move here from `firl-prototype` in
//! later roadmap steps.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod sessions;
pub mod sync;
