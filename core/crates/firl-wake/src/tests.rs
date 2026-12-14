use super::*;

fn up() -> PushAddress {
    PushAddress::UnifiedPush("https://ntfy.example.org/upAbC123?up=1".into())
}

fn fcm() -> PushAddress {
    PushAddress::Fcm("dGVzdA:APA91bH-x_y".into())
}

#[test]
fn a_sealed_address_opens_with_the_servers_key() {
    let key = ServerSecretKey::generate();
    for a in [up(), fcm()] {
        let token = seal(&a, key.public()).unwrap();
        assert_eq!(token.len(), TOKEN_LEN);
        assert_eq!(open(&token, std::slice::from_ref(&key)).unwrap(), a);
    }
}

#[test]
fn every_token_has_the_same_size_and_each_seal_differs() {
    let key = ServerSecretKey::generate();
    let a = seal(&up(), key.public()).unwrap();
    let b = seal(&up(), key.public()).unwrap();
    let c = seal(&fcm(), key.public()).unwrap();
    assert_ne!(a, b, "a contact can't link two tokens of the same phone");
    assert_eq!(a.len(), c.len(), "the kind doesn't show in the size");
    let longest = PushAddress::Fcm("a".repeat(MAX_ADDRESS));
    assert_eq!(seal(&longest, key.public()).unwrap().len(), TOKEN_LEN);
}

#[test]
fn the_address_doesnt_show_in_the_token() {
    let key = ServerSecretKey::generate();
    let token = seal(&up(), key.public()).unwrap();
    let needle = b"ntfy.example.org";
    assert!(!token.windows(needle.len()).any(|w| w == needle));
}

#[test]
fn another_key_cant_open_it() {
    let key = ServerSecretKey::generate();
    let other = ServerSecretKey::generate();
    let token = seal(&up(), key.public()).unwrap();
    assert_eq!(open(&token, &[other]), Err(TokenError::UnknownKey));
}

#[test]
fn an_old_key_still_opens_while_it_is_kept() {
    let old = ServerSecretKey::generate();
    let new = ServerSecretKey::generate();
    let token = seal(&up(), old.public()).unwrap();
    assert_eq!(open(&token, &[new.clone(), old]).unwrap(), up());
    assert_eq!(open(&token, &[new]), Err(TokenError::UnknownKey));
}

#[test]
fn every_changed_byte_is_refused() {
    let key = ServerSecretKey::generate();
    let token = seal(&up(), key.public()).unwrap();
    for i in 0..token.len() {
        let mut bad = token.clone();
        bad[i] ^= 0x01;
        assert!(open(&bad, std::slice::from_ref(&key)).is_err(), "byte {i}");
    }
}

#[test]
fn garbled_and_cut_tokens_are_refused() {
    let key = ServerSecretKey::generate();
    let token = seal(&up(), key.public()).unwrap();
    let keys = [key.clone()];
    assert_eq!(open(&[], &keys), Err(TokenError::Malformed));
    assert_eq!(
        open(&token[..TOKEN_LEN - 1], &keys),
        Err(TokenError::Malformed)
    );
    let mut long = token.clone();
    long.push(0);
    assert_eq!(open(&long, &keys), Err(TokenError::Malformed));
    let mut garbage = vec![0x55u8; TOKEN_LEN];
    garbage[..3].copy_from_slice(&[b'F', b'W', VERSION]);
    garbage[3..7].copy_from_slice(&key.public().id());
    assert_eq!(open(&garbage, &keys), Err(TokenError::Forged));
}

#[test]
fn a_token_made_with_the_public_key_but_odd_contents_is_refused() {
    // Anyone can seal to the public key: the contents are checked too.
    let key = ServerSecretKey::generate();
    let pk = <Kem as hpke::Kem>::PublicKey::from_bytes(&key.public().to_bytes()).unwrap();
    let make = |plain: &[u8]| {
        let aad = header(key.public());
        let (enc, ct) = hpke::single_shot_seal::<ChaCha20Poly1305, HkdfSha256, Kem>(
            &OpModeS::Base,
            &pk,
            INFO,
            plain,
            &aad,
        )
        .unwrap();
        let mut t = aad.to_vec();
        t.extend_from_slice(&enc.to_bytes());
        t.extend_from_slice(&ct);
        t
    };
    let keys = [key.clone()];
    let mut plain = vec![0u8; PLAIN_LEN];
    plain[0] = KIND_FCM;
    plain[1..3].copy_from_slice(&3u16.to_be_bytes());
    plain[3..6].copy_from_slice(b"abc");
    assert_eq!(
        open(&make(&plain), &keys).unwrap(),
        PushAddress::Fcm("abc".into())
    );
    let mut junk = plain.clone();
    junk[PLAIN_LEN - 1] = 1;
    assert_eq!(
        open(&make(&junk), &keys),
        Err(TokenError::BadAddress),
        "padding"
    );
    let mut kind = plain.clone();
    kind[0] = 9;
    assert_eq!(
        open(&make(&kind), &keys),
        Err(TokenError::BadAddress),
        "kind"
    );
    let mut len = plain.clone();
    len[1..3].copy_from_slice(&u16::MAX.to_be_bytes());
    assert_eq!(
        open(&make(&len), &keys),
        Err(TokenError::BadAddress),
        "length"
    );
    let mut url = plain.clone();
    url[0] = KIND_UNIFIED_PUSH;
    assert_eq!(
        open(&make(&url), &keys),
        Err(TokenError::BadAddress),
        "not a URL"
    );
    assert_eq!(
        open(&make(&plain[..100]), &keys),
        Err(TokenError::Malformed),
        "short"
    );
}

#[test]
fn bad_addresses_are_not_sealed() {
    let key = ServerSecretKey::generate().public();
    for a in [
        PushAddress::UnifiedPush(String::new()),
        PushAddress::UnifiedPush("ftp://x".into()),
        PushAddress::UnifiedPush("https://a b".into()),
        PushAddress::UnifiedPush(format!("https://{}", "a".repeat(MAX_ADDRESS))),
        PushAddress::Fcm("a/b".into()),
        PushAddress::Fcm("a\nb".into()),
    ] {
        assert_eq!(seal(&a, key), Err(TokenError::BadAddress), "{:?}", a.text());
    }
}

#[test]
fn keys_round_trip_as_hex_and_never_print() {
    let key = ServerSecretKey::generate();
    let again = ServerSecretKey::from_hex(&format!("{}\n", key.to_hex())).unwrap();
    assert_eq!(again.public(), key.public());
    assert_eq!(
        ServerPublicKey::from_hex(&key.public().to_hex()).unwrap(),
        key.public()
    );
    assert!(!format!("{key:?}").contains(&key.to_hex()));
    assert!(ServerSecretKey::from_hex("zz").is_err());
    assert!(ServerPublicKey::from_hex(&"g".repeat(64)).is_err());
    let shown = format!("{:?} {:?}", up(), fcm());
    assert!(!shown.contains("ntfy") && !shown.contains("APA91"));
}

#[test]
fn shape_check_needs_no_key() {
    let key = ServerSecretKey::generate();
    let token = seal(&fcm(), key.public()).unwrap();
    assert_eq!(check_shape(&token), Ok(()));
    let mut v2 = token.clone();
    v2[2] = 2;
    assert_eq!(check_shape(&v2), Err(TokenError::Malformed));
    assert_eq!(check_shape(b"hello"), Err(TokenError::Malformed));
}
