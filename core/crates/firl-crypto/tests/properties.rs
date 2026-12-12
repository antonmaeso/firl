//! Property tests: for random keys and messages, signatures in firl's canonical
//! form verify, and any change to the message, the signature or the key makes
//! verification fail. Also: the canonical form is unique (low S only).

use firl_crypto::{parse_public_key, signature_from_der, signature_from_raw, verify, Signature};
use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature as EcdsaSignature, SigningKey};
use proptest::prelude::*;

fn key_from(seed: [u8; 32]) -> Option<SigningKey> {
    SigningKey::from_slice(&seed).ok()
}

fn pubkey(sk: &SigningKey) -> firl_crypto::PublicKey {
    parse_public_key(&sk.verifying_key().to_sec1_bytes()).unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn canonical_signatures_verify(seed in any::<[u8; 32]>(), msg in proptest::collection::vec(any::<u8>(), 0..256)) {
        let Some(sk) = key_from(seed) else { return Ok(()) };
        let sig: EcdsaSignature = sk.sign(&msg);
        let canonical = signature_from_raw(&sig.to_bytes()).unwrap();
        prop_assert_eq!(verify(&pubkey(&sk), &msg, &canonical), Ok(()));
        // DER and raw inputs give the same canonical bytes.
        prop_assert_eq!(signature_from_der(sig.to_der().as_bytes()).unwrap(), canonical);
    }

    #[test]
    fn any_bit_flip_in_the_message_fails(seed in any::<[u8; 32]>(), msg in proptest::collection::vec(any::<u8>(), 1..128), bit in any::<usize>()) {
        let Some(sk) = key_from(seed) else { return Ok(()) };
        let sig = signature_from_raw(&EcdsaSignature::to_bytes(&sk.sign(&msg))).unwrap();
        let mut tampered = msg.clone();
        let i = bit % (msg.len() * 8);
        tampered[i / 8] ^= 1 << (i % 8);
        prop_assert!(verify(&pubkey(&sk), &tampered, &sig).is_err());
    }

    #[test]
    fn any_bit_flip_in_the_signature_fails(seed in any::<[u8; 32]>(), msg in proptest::collection::vec(any::<u8>(), 0..64), bit in 0usize..512) {
        let Some(sk) = key_from(seed) else { return Ok(()) };
        let sig = signature_from_raw(&EcdsaSignature::to_bytes(&sk.sign(&msg))).unwrap();
        let mut bytes = sig.0;
        bytes[bit / 8] ^= 1 << (bit % 8);
        prop_assert!(verify(&pubkey(&sk), &msg, &Signature(bytes)).is_err());
    }

    #[test]
    fn another_key_never_verifies(a in any::<[u8; 32]>(), b in any::<[u8; 32]>(), msg in proptest::collection::vec(any::<u8>(), 0..64)) {
        prop_assume!(a != b);
        let (Some(ska), Some(skb)) = (key_from(a), key_from(b)) else { return Ok(()) };
        let sig = signature_from_raw(&EcdsaSignature::to_bytes(&ska.sign(&msg))).unwrap();
        prop_assert!(verify(&pubkey(&skb), &msg, &sig).is_err());
    }

    #[test]
    fn the_high_s_twin_of_a_valid_signature_is_rejected(seed in any::<[u8; 32]>(), msg in proptest::collection::vec(any::<u8>(), 0..64)) {
        let Some(sk) = key_from(seed) else { return Ok(()) };
        let low = signature_from_raw(&EcdsaSignature::to_bytes(&sk.sign(&msg))).unwrap();
        // Build (r, n - s): mathematically valid ECDSA, but not canonical.
        let parsed = EcdsaSignature::from_slice(&low.0).unwrap();
        let high = EcdsaSignature::from_scalars(parsed.r().to_bytes(), (-*parsed.s()).to_bytes()).unwrap();
        prop_assert_eq!(
            verify(&pubkey(&sk), &msg, &Signature(high.to_bytes().into())),
            Err(firl_crypto::VerifyError::HighS)
        );
    }

    #[test]
    fn parse_public_key_is_idempotent(seed in any::<[u8; 32]>()) {
        let Some(sk) = key_from(seed) else { return Ok(()) };
        let k = pubkey(&sk);
        prop_assert_eq!(parse_public_key(k.as_bytes()).unwrap(), k);
    }

    #[test]
    fn random_bytes_never_panic(key in proptest::collection::vec(any::<u8>(), 0..70), sig in any::<[u8; 32]>(), msg in any::<Vec<u8>>()) {
        let _ = parse_public_key(&key);
        let _ = signature_from_der(&key);
        let _ = signature_from_raw(&key);
        let mut k = [0u8; 33];
        let n = key.len().min(33);
        k[..n].copy_from_slice(&key[..n]);
        let mut s = [0u8; 64];
        s[..32].copy_from_slice(&sig);
        s[32..].copy_from_slice(&sig);
        let _ = verify(&firl_crypto::PublicKey(k), &msg, &Signature(s));
    }
}
