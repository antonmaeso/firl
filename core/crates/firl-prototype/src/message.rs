//! Messages. The types live in `firl-protocol` (`records`); this module
//! re-exports them. Sign one with [`Identity::envelope`](crate::Identity::envelope).

pub use firl_protocol::records::{Body, Envelope, GroupId};
