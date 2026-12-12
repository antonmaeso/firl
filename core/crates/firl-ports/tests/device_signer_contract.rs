//! Contract tests for the `DeviceSigner` port (docs/architecture/ports.md).
//! Every Rust adapter runs `check_contract`. The Kotlin and Swift adapters get
//! the same checks through the FFI in Phase 3 / Phase 9.

use firl_crypto::{verify, VerifyError};
use firl_ports::{DeviceSigner, SignError, SoftwareSigner};

/// The checks every adapter must pass. `lock` puts the signer into the
/// "authentication needed" state (`true`) and back (`false`).
fn check_contract(signer: &dyn DeviceSigner, lock: &dyn Fn(bool)) {
    let pk = signer.public_key();

    // Signatures verify under the canonical firl rules (low S, SHA-256).
    for msg in [&b""[..], b"firl/metcert/v1 hello", &[0u8; 4096]] {
        let sig = signer.sign(msg).expect("unlocked signer signs");
        assert_eq!(verify(&pk, msg, &sig), Ok(()));
    }

    // A signature is bound to its message.
    let sig = signer.sign(b"approve Sam").unwrap();
    assert_eq!(
        verify(&pk, b"approve Eve", &sig),
        Err(VerifyError::BadSignature)
    );

    // The public key is compressed SEC1 and stable.
    assert!(matches!(pk.as_bytes()[0], 2 | 3));
    assert_eq!(firl_crypto::parse_public_key(pk.as_bytes()), Ok(pk));
    assert_eq!(signer.public_key(), pk);

    // Locked: NeedsAuth, no signature. Unlocked again: works.
    lock(true);
    assert_eq!(signer.sign(b"x"), Err(SignError::NeedsAuth));
    lock(false);
    assert!(signer.sign(b"x").is_ok());
}

#[test]
fn software_signer_meets_the_contract() {
    let s = SoftwareSigner::generate();
    check_contract(&s, &|l| s.set_locked(l));
}

#[test]
fn software_signer_from_secret_meets_the_contract() {
    let s = SoftwareSigner::from_secret(&[42; 32]).unwrap();
    check_contract(&s, &|l| s.set_locked(l));
}

#[test]
fn one_signers_signature_fails_under_another_key() {
    let alice = SoftwareSigner::generate();
    let mallory = SoftwareSigner::generate();
    let forged = mallory.sign(b"I am Alice").unwrap();
    assert!(verify(&alice.public_key(), b"I am Alice", &forged).is_err());
}

#[test]
fn signer_works_behind_a_shared_pointer() {
    // The core holds the app's signer as `Arc<dyn DeviceSigner>`.
    let s: std::sync::Arc<dyn DeviceSigner> = std::sync::Arc::new(SoftwareSigner::generate());
    let t = std::thread::spawn({
        let s = s.clone();
        move || s.sign(b"from another thread").unwrap()
    });
    let sig = t.join().unwrap();
    assert_eq!(
        verify(&s.public_key(), b"from another thread", &sig),
        Ok(())
    );
}
