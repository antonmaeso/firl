//! End to end: setup, enrolment of five friends one at a time, recovery with
//! the words and three friends, and the refusals (ADR 0069).

use firl_crypto::words::{
    canonical_words, open_secret, seal_secret, secret_key, slow_hash, WordsError,
};
use firl_crypto::words_protocol::{
    check_point, friend_answer, owner_blind, owner_finish_enrol, owner_unmask, rebuild_secret,
    recovery_public_key, SecretSet,
};
use firl_types::PublicKey;
use p256::{elliptic_curve::PrimeField, Scalar};

const K: usize = 3;
const N: u8 = 5;

fn bytes(seed: u8, n: usize) -> Vec<[u8; 32]> {
    (0..n)
        .map(|i| {
            let mut b = [seed.wrapping_add(i as u8); 32];
            b[0] = seed.wrapping_add(i as u8 ^ 0x5a);
            b[31] = i as u8 ^ seed;
            b
        })
        .collect()
}

fn words(list: &[&str]) -> Vec<u8> {
    let v: Vec<String> = list.iter().map(|s| s.to_string()).collect();
    canonical_words(&v).unwrap().to_vec()
}

/// What each friend keeps after enrolment: its index, its masked share, and the salt.
struct Friend {
    chip: Scalar,
    index: u8,
    masked: [u8; 32],
}

fn setup(
    secret_words: &[u8],
    salt: [u8; 16],
    seed: u8,
) -> (SecretSet, PublicKey, Vec<Friend>, Vec<u8>) {
    let set = SecretSet::from_random(&bytes(seed, K), K).unwrap();
    let r = recovery_public_key(&set.s);
    let mut friends = Vec::new();
    for i in 1..=N {
        let chip = Scalar::from_repr(p256::FieldBytes::from(
            bytes(seed.wrapping_add(100 + i), 1)[0],
        ))
        .unwrap();
        let (index, share) = set.share(i);
        // The owner blinds P, the friend's chip answers, the owner masks.
        let blinding =
            owner_blind(secret_words, &salt, &bytes(seed.wrapping_add(50 + i), 1)[0]).unwrap();
        let answer = friend_answer(&chip, &blinding.point).unwrap();
        let masked = owner_finish_enrol(secret_words, &blinding, &answer, index, &share).unwrap();
        friends.push(Friend {
            chip,
            index,
            masked,
        });
    }
    let sealed_bytes = set.encode().to_vec();
    (set, r, friends, sealed_bytes)
}

#[test]
fn three_friends_with_the_words_recover_the_secret() {
    let w = words(&["abandon", "ability", "able", "about", "above", "absent"]);
    let salt = [9u8; 16];
    let (set, r, friends, _) = setup(&w, salt, 1);
    // A new phone: the words, the salt (from a friend's copy), K answers.
    let mut shares = Vec::new();
    for f in friends.iter().take(K) {
        let blinding = owner_blind(&w, &salt, &bytes(200, 1)[0]).unwrap();
        let answer = friend_answer(&f.chip, &blinding.point).unwrap();
        let share = owner_unmask(&w, &blinding, &answer, f.index, &f.masked)
            .unwrap()
            .unwrap();
        shares.push((f.index, share));
    }
    let s = rebuild_secret(&shares, K, &r).expect("the right words rebuild the secret");
    assert_eq!(s, set.s);
}

#[test]
fn wrong_words_never_rebuild_the_secret() {
    let w = words(&["abandon", "ability", "able", "about", "above", "absent"]);
    let wrong = words(&["abandon", "ability", "able", "about", "above", "abstract"]);
    let salt = [9u8; 16];
    let (_, r, friends, _) = setup(&w, salt, 2);
    let mut shares = Vec::new();
    for f in &friends {
        let blinding = owner_blind(&wrong, &salt, &bytes(201, 1)[0]).unwrap();
        let answer = friend_answer(&f.chip, &blinding.point).unwrap();
        if let Ok(Some(share)) = owner_unmask(&wrong, &blinding, &answer, f.index, &f.masked) {
            shares.push((f.index, share));
        }
    }
    assert!(rebuild_secret(&shares, K, &r).is_none());
}

#[test]
fn one_dishonest_friend_is_skipped_when_enough_others_answer() {
    let w = words(&["abandon", "ability", "able", "about", "above", "absent"]);
    let salt = [4u8; 16];
    let (set, r, friends, _) = setup(&w, salt, 3);
    let mut shares = Vec::new();
    for (n, f) in friends.iter().enumerate() {
        let blinding = owner_blind(&w, &salt, &bytes(202, 1)[0]).unwrap();
        let answer = friend_answer(&f.chip, &blinding.point).unwrap();
        // Friend 1 sends a wrong stored share.
        let masked = if n == 0 { [0x77u8; 32] } else { f.masked };
        if let Ok(Some(share)) = owner_unmask(&w, &blinding, &answer, f.index, &masked) {
            shares.push((f.index, share));
        }
    }
    // Four honest-or-not shares: the search over sets of three finds the right one.
    assert_eq!(rebuild_secret(&shares, K, &r), Some(set.s));
}

#[test]
fn a_point_that_is_not_on_the_curve_is_refused_before_the_chip() {
    // Only standard SEC1 forms: a hybrid prefix or a wrong length is refused.
    assert_eq!(check_point(&[0x05; 33]), Err(WordsError::BadPoint));
    assert_eq!(check_point(&[0x02; 10]), Err(WordsError::BadPoint));
    // An x with no square root gives no point: refused.
    let off = (0u8..=255)
        .map(|i| {
            let mut p = [0x02u8; 33];
            p[1..].fill(i);
            p
        })
        .find(|p| check_point(p) == Err(WordsError::BadPoint))
        .expect("about half of x-coordinates are off the curve");
    assert_eq!(friend_answer(&Scalar::ONE, &off), Err(WordsError::BadPoint));
    // A valid point passes and comes back compressed.
    let g = recovery_public_key(&Scalar::ONE);
    assert_eq!(check_point(g.0.as_slice()).unwrap(), g.0);
}

#[test]
fn the_secret_sealed_at_rest_opens_only_with_the_chip_key() {
    let w = words(&["abandon", "ability", "able", "about", "above", "absent"]);
    let salt = [6u8; 16];
    let (set, _, _, plain) = setup(&w, salt, 4);
    // The chip's HMAC output over the slow hash (here a stand-in value).
    let slow = slow_hash(&w, &salt).unwrap();
    let key = secret_key(&slow);
    let sealed = seal_secret(&key, &[1u8; 12], &plain).unwrap();
    let back = open_secret(&key, &sealed).unwrap();
    let parsed = SecretSet::decode(&back, K).unwrap();
    assert_eq!(parsed.s, set.s);
    // A guess at the words gives a different key, so the secret doesn't open.
    let guess = words(&["abandon", "ability", "able", "about", "above", "abstract"]);
    let other = slow_hash(&guess, &salt).unwrap();
    assert!(open_secret(&secret_key(&other), &sealed).is_none());
}

#[test]
fn a_friend_cannot_check_a_guess_alone() {
    // One friend's stored share and its own chip: for two guesses, the
    // unmasked shares differ, and neither is checked against R without the
    // others. With R alone, a single share matches nothing.
    let w = words(&["abandon", "ability", "able", "about", "above", "absent"]);
    let salt = [8u8; 16];
    let (_, r, friends, _) = setup(&w, salt, 5);
    let f = &friends[0];
    for guess in [
        w.clone(),
        words(&["abandon", "ability", "able", "about", "above", "abstract"]),
    ] {
        let blinding = owner_blind(&guess, &salt, &bytes(203, 1)[0]).unwrap();
        let answer = friend_answer(&f.chip, &blinding.point).unwrap();
        let share = owner_unmask(&guess, &blinding, &answer, f.index, &f.masked).unwrap();
        if let Some(s) = share {
            // A single share is not the secret.
            assert!(recovery_public_key(&s) != r);
        }
    }
}

/// One friend holds the whole secret, in dev builds only (ADR 0069).
#[cfg(feature = "dev")]
#[test]
fn a_threshold_of_one_is_made_in_dev_builds() {
    let set = SecretSet::from_random(&bytes(9, 1), 1).expect("dev makes K = 1");
    let (index, share) = set.share(1);
    assert_eq!(index, 1);
    assert_eq!(share, set.s, "the share is the secret");
}

/// Release builds refuse a threshold below two (ADR 0069).
#[cfg(not(feature = "dev"))]
#[test]
fn a_threshold_of_one_is_refused_in_release_builds() {
    assert!(SecretSet::from_random(&bytes(9, 1), 1).is_none());
}
