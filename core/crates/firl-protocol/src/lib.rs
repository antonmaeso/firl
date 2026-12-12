//! # firl-protocol
//!
//! Consensus-critical wire format (ADR 0020). Every phone must encode,
//! decode and sign records byte for byte the same way.
//!
//! - [`ProtocolVersion`]: the version every record carries. A build reads its
//!   own version and the previous one ([`ProtocolVersion::OLDEST_SUPPORTED`]).
//! - [`to_frame`] / [`from_frame`]: `version ‖ kind ‖ record`, decoded
//!   strictly (canonical bytes only), version checked before anything else.
//! - [`signing_bytes`]: what a signature covers: domain label, version,
//!   fields.
//! - [`encode`] / [`decode_canonical`]: the same encoding for values that
//!   aren't framed records (e.g. QR payloads).
//!
//! The record types themselves still live in `firl-prototype`; they move
//! here with roadmap task 1.3.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod version;
mod wire;

pub use version::{ProtocolVersion, VersionError};
pub use wire::{
    decode_canonical, encode, from_frame, read_header, signing_bytes, to_frame, Domain, FrameError,
    Header, Record, RecordKind,
};
