//! # firl-ports
//!
//! The interfaces ("ports") the firl core uses to reach anything outside it,
//! plus test/dev adapters. See `docs/architecture/ports.md`.
//!
//! Implemented so far:
//! - [`DeviceSigner`]: sign with the phone's hardware identity key (P-256).
//!   Adapters: Android Keystore (Kotlin, Phase 3), Secure Enclave (Swift,
//!   Phase 9), and [`SoftwareSigner`] (feature `dev` only: tests, emulators).
//!
//! - [`Store`]: persistent key-value tables with atomic batches (roadmap
//!   1.7). Adapters: [`MemoryStore`] and `firl-store-sqlcipher`.
//!
//! - [`Transport`] / [`Inbound`]: exchanging frames with other phones
//!   (ADR 0033). Adapters: `firl-net-iroh`; an in-memory one in tests.
//!
//! - [`BytePipe`] / [`PipeDialer`]: a Bluetooth-like byte pipe with a small
//!   MTU, and [`PipeTransport`] / [`serve_pipe`], the same exchanges framed
//!   over it (roadmap 2.2, ADR 0044). Adapters: [`MemoryPipe`] and
//!   [`MemoryPipeNet`] for tests; Bluetooth on the phones later.
//!
//! - [`WakeSender`]: asking the wake-up server to wake a contact with the
//!   sealed token they gave (roadmap 2.4, ADR 0046). Adapters:
//!   [`MemoryWakeSender`] for tests; an HTTP client on phones later.
//! - [`Directory`]: a public, company-free directory of small values, for
//!   finding a contact's recovered phone (roadmap 2.5, ADR 0047). Adapters:
//!   [`MemoryDirectory`] for tests; the Mainline DHT in `firl-net-iroh`.
//!
//! `Clock` and `Rng` arrive with the Phase 1–2 tasks that need them.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub use firl_types::{PublicKey, Signature};

mod directory;
mod pipe;
mod store;
mod transport;
mod wake;
pub use directory::{Directory, DirectoryError, MemoryDirectory, Slot, MAX_DIRECTORY_VALUE};
pub use pipe::{
    exchange, memory_pipe, serve_pipe, BytePipe, FrameError, MemoryDialer, MemoryPipe,
    MemoryPipeNet, PipeDialer, PipeError, PipeTransport, Served, PIPE_PREAMBLE,
};
pub use store::{Batch, Entries, MemoryStore, Op, Store, StoreError};
pub use transport::{Address, BoxFuture, Inbound, Transport, TransportError, MAX_FRAME};
pub use wake::{MemoryWakeSender, WakeError, WakeSender};
/// Contract tests every `Directory` adapter runs.
#[cfg(feature = "contract")]
pub mod directory_contract;
/// Contract tests every `BytePipe` adapter runs.
#[cfg(feature = "contract")]
pub mod pipe_contract;
/// Contract tests every `Store` adapter runs.
#[cfg(feature = "contract")]
pub mod store_contract;

#[cfg(feature = "dev")]
mod software_signer;
#[cfg(feature = "dev")]
pub use software_signer::SoftwareSigner;

/// The phone's identity key. The private key lives in secure hardware
/// (StrongBox / TEE / Secure Enclave) and never leaves it; the core only asks
/// for signatures.
///
/// Contract (checked by `tests/device_signer_contract.rs` for each adapter):
/// - [`sign`](DeviceSigner::sign) returns an ECDSA P-256 signature over
///   SHA-256 of `msg`, as raw `r ‖ s` with **low S** (ADR 0019), that
///   verifies against [`public_key`](DeviceSigner::public_key) with
///   `firl_crypto::verify`. Adapters whose hardware returns DER or high-S
///   signatures convert them with `firl_crypto::signature_from_der` /
///   `signature_from_raw` (in Kotlin/Swift: before handing them to Rust, or
///   by passing DER through the FFI for Rust to convert).
/// - `public_key` is the SEC1 compressed key and never changes for the
///   lifetime of the signer.
/// - If the user must authenticate first (biometric reuse window expired),
///   `sign` returns [`SignError::NeedsAuth`] instead of blocking forever.
pub trait DeviceSigner: Send + Sync {
    /// This device's identity public key.
    fn public_key(&self) -> PublicKey;

    /// Signs `msg`. May show a biometric prompt on a real phone.
    fn sign(&self, msg: &[u8]) -> Result<Signature, SignError>;
}

/// Why the device couldn't sign. None of these mean "the key is
/// compromised"; the core reports them to the app, which can ask the user to
/// try again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignError {
    /// The user needs to authenticate (fingerprint / face / PIN) first.
    NeedsAuth,
    /// The user dismissed the authentication prompt.
    Cancelled,
    /// The hardware key no longer works, e.g. new biometrics were enrolled
    /// (PLAN.md 3.2). The identity must be recovered (ADR 0008).
    KeyInvalidated,
    /// The keystore failed for another reason (busy, hardware error).
    Unavailable,
}

impl std::fmt::Display for SignError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            SignError::NeedsAuth => "user authentication needed",
            SignError::Cancelled => "user cancelled",
            SignError::KeyInvalidated => "identity key invalidated",
            SignError::Unavailable => "keystore unavailable",
        })
    }
}

impl std::error::Error for SignError {}

#[cfg(test)]
mod tests {
    use super::SignError;

    #[test]
    fn errors_display() {
        for e in [
            SignError::NeedsAuth,
            SignError::Cancelled,
            SignError::KeyInvalidated,
            SignError::Unavailable,
        ] {
            assert!(!e.to_string().is_empty());
        }
    }
}
