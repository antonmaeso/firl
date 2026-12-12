//! The signed records (`docs/protocol/records.md`).
//!
//! Each record checks only **itself**: field shape, protocol version and
//! signatures. Whether it is allowed in context (is this person a member? is
//! this parent really the child's guardian?) is decided by the rules
//! (`firl-rules`; in the prototype for now).
//!
//! Records are built from a signing function (`FnOnce(&[u8]) ->
//! Result<Signature, E>`), so this crate never touches a private key: callers
//! pass their `DeviceSigner`.

mod guardian;
mod message;
mod metcert;

pub use guardian::{Approval, GuardianBody, GuardianCert};
pub use message::{Body, Envelope, GroupId};
pub use metcert::{CertBody, MetCert};
