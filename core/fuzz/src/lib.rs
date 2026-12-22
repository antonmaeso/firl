//! # firl-fuzz
//!
//! Fuzz targets for every decoder in the core (roadmap 1.11): everything
//! that turns bytes from another phone, a pasted or scanned code, or the
//! phone's own storage back into values.
//!
//! Each target in [`targets`] takes arbitrary bytes and must never panic,
//! hang or run out of memory. Where a decoder promises more, the target
//! checks that too: accepted bytes are canonical (re-encoding gives the
//! same bytes), and a decoded recovery secret gives back the same words.
//!
//! The binaries in `fuzz_targets/` wrap these functions for cargo-fuzz
//! (nightly); `tests/seeds.rs` runs them on stable over the seeds from
//! [`seeds`] and simple mutations of them. How to run them:
//! `docs/testing.md`, "Fuzzing".
//!
//! Stateful targets start from [`fixture::World`]: two phones that met,
//! share a group and have chatted and synced, saved to an in-memory store.
//! Each run reopens a copy, so runs don't affect each other.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod fixture;

/// The record-test helpers of `firl-rules` (keys, MetCerts, rotations), shared
/// so the group fuzz target builds the same records as the rule tests.
#[allow(missing_docs)]
#[path = "../../crates/firl-rules/tests/common/mod.rs"]
pub mod rules_common;
pub mod seeds;
pub mod snap;
pub mod targets;
