//! The recovery key: words, QR and key derivation (ADR 0023).

use firl_crypto::recovery::{RecoveryError, RecoverySecret};
use proptest::prelude::*;

/// Official BIP39 vectors (trezor/python-mnemonic, 256-bit entropy).
const VECTORS: [([u8; 32], &str); 3] = [
    (
        [0x00; 32],
        "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon art",
    ),
    (
        [0x7f; 32],
        "legal winner thank year wave sausage worth useful legal winner thank year wave sausage worth useful legal winner thank year wave sausage worth title",
    ),
    (
        [0xff; 32],
        "zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo vote",
    ),
];

#[test]
fn words_match_the_bip39_vectors() {
    for (entropy, words) in VECTORS {
        let s = RecoverySecret::from_entropy(entropy);
        assert_eq!(s.words().as_str(), words);
        let back = RecoverySecret::from_words(words).unwrap();
        assert_eq!(back.public_key(), s.public_key());
    }
}

#[test]
fn wordlist_is_the_official_bip39_english_list() {
    // SHA-256 of the official english.txt.
    use sha2::Digest;
    let list = include_str!("../src/bip39_english.txt");
    let digest = sha2::Sha256::digest(list.as_bytes());
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(
        hex,
        "2f5eed53a4727b4bf8880d8f3f199efc90e58503646d9ff8eff3a2ed3b24dbda"
    );
}

#[test]
fn derived_key_never_changes() {
    // Pinned: changing the derivation would strand everyone's printed words.
    let s = RecoverySecret::from_entropy([0x00; 32]);
    let hex: String = s
        .public_key()
        .0
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert_eq!(hex, PINNED_ZERO_KEY);
}

/// Computed independently (pure-Python BLAKE3 and P-256, not this code).
const PINNED_ZERO_KEY: &str = "0314b79859444136eee652bb1b0d681252c40dfc9373317a6445bf0da9edb79a9a";

#[test]
fn typos_and_wrong_counts_are_caught() {
    let words = VECTORS[1].1;
    assert_eq!(
        RecoverySecret::from_words("legal winner").unwrap_err(),
        RecoveryError::WordCount(2)
    );
    let typo = words.replacen("winner", "winnr", 1);
    assert_eq!(
        RecoverySecret::from_words(&typo).unwrap_err(),
        RecoveryError::UnknownWord(2)
    );
    // A real word in the wrong place breaks the checksum.
    let swapped = words.replacen("legal", "zoo", 1);
    assert_eq!(
        RecoverySecret::from_words(&swapped).unwrap_err(),
        RecoveryError::Checksum
    );
}

#[test]
fn words_ignore_case_and_spacing() {
    let messy = format!("  {}  ", VECTORS[1].1.to_uppercase().replace(' ', "   "));
    let s = RecoverySecret::from_words(&messy).unwrap();
    assert_eq!(s.words().as_str(), VECTORS[1].1);
}

#[test]
fn qr_round_trips_and_damage_is_caught() {
    let s = RecoverySecret::from_entropy([42; 32]);
    let qr = s.qr_payload();
    let back = RecoverySecret::from_qr_payload(&qr).unwrap();
    assert_eq!(back.public_key(), s.public_key());
    for i in 0..qr.len() {
        let mut bad = qr.to_vec();
        bad[i] ^= 1;
        assert_eq!(
            RecoverySecret::from_qr_payload(&bad).unwrap_err(),
            RecoveryError::BadQr,
            "flipped byte {i}"
        );
    }
    assert!(RecoverySecret::from_qr_payload(&qr[..42]).is_err());
}

#[test]
fn signatures_verify_under_the_recovery_public_key() {
    let s = RecoverySecret::from_entropy([7; 32]);
    let sig = s.sign(b"move me").unwrap();
    assert!(firl_crypto::is_valid(&s.public_key(), b"move me", &sig));
    assert!(!firl_crypto::is_valid(&s.public_key(), b"move them", &sig));
}

#[test]
fn debug_never_shows_the_secret() {
    let s = RecoverySecret::from_entropy([0x7f; 32]);
    let shown = format!("{s:?}");
    assert!(!shown.contains("legal"));
    assert!(!shown.contains("7f7f"));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn words_agree_with_the_bip39_crate(entropy in any::<[u8; 32]>()) {
        let ours = RecoverySecret::from_entropy(entropy);
        let theirs = bip39::Mnemonic::from_entropy(&entropy).unwrap().to_string();
        let words = ours.words();
        prop_assert_eq!(words.as_str(), theirs.as_str());
        let back = RecoverySecret::from_words(&theirs).unwrap();
        prop_assert_eq!(back.public_key(), ours.public_key());
    }
}
