//! The sync planner and responder (ADR 0018, roadmap 1.8).

use firl_engine::sync::{respond, Fetch, Planner, Request, Response, VersionVector};
use firl_protocol::records::{Body, Envelope, GroupId};
use firl_rules::Group;
use firl_types::{PublicKey, Signature};
use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature as EcdsaSignature, SigningKey};
use std::convert::Infallible;

fn key(seed: u8) -> (SigningKey, PublicKey) {
    let sk = SigningKey::from_slice(&[seed; 32]).unwrap();
    let pk = firl_crypto::parse_public_key(&sk.verifying_key().to_sec1_bytes()).unwrap();
    (sk, pk)
}

fn sign(sk: &SigningKey, msg: &[u8]) -> Result<Signature, Infallible> {
    let sig: EcdsaSignature = sk.sign(msg);
    Ok(firl_crypto::signature_from_raw(&sig.to_bytes()).unwrap())
}

fn vv(pairs: &[(PublicKey, u64)]) -> VersionVector {
    VersionVector(pairs.iter().copied().collect())
}

fn fetch(peer: PublicKey, author: PublicKey, from: u64, to: u64) -> Fetch {
    Fetch {
        peer,
        author,
        from,
        to,
    }
}

#[test]
fn the_first_responder_is_asked_for_what_it_has() {
    let ((_, a), (_, b), (_, fast), (_, slow)) = (key(1), key(2), key(3), key(4));
    let mut p = Planner::new(vv(&[(a, 2)]));
    let mut first = p.on_summary(fast, vv(&[(a, 5), (b, 1)]));
    first.sort_by_key(|f| (f.author != a, f.from));
    assert_eq!(first, vec![fetch(fast, a, 3, 5), fetch(fast, b, 1, 1)]);
    // The slower phone has the same plus one more: only the extra is asked.
    let second = p.on_summary(slow, vv(&[(a, 6), (b, 1)]));
    assert_eq!(second, vec![fetch(slow, a, 6, 6)]);
    assert_eq!(p.outstanding(), 5);
    for s in 3..=6 {
        p.on_received(a, s);
    }
    p.on_received(b, 1);
    assert_eq!(p.outstanding(), 0);
}

#[test]
fn a_dropped_peers_part_goes_to_the_next_responder() {
    let ((_, a), (_, fast), (_, slow)) = (key(1), key(3), key(4));
    let mut p = Planner::new(VersionVector::default());
    p.on_summary(fast, vv(&[(a, 4)]));
    p.on_summary(slow, vv(&[(a, 3)]));
    p.on_received(a, 1);
    // `fast` walks away: 2 and 3 move to `slow`; nobody else has 4.
    let moved = p.on_peer_failed(fast);
    assert_eq!(moved, vec![fetch(slow, a, 2, 3)]);
    assert_eq!(p.outstanding(), 2);
    // A failed peer's later summary asks it for nothing.
    assert!(p.on_summary(fast, vv(&[(a, 9)])).is_empty());
}

#[test]
fn only_members_are_answered() {
    let ((sk, founder), (_, stranger)) = (key(1), key(2));
    let salt = [9; 16];
    let group = GroupId::derive(founder, &salt, "g");
    let create = Envelope::sign(
        founder,
        group,
        1,
        Default::default(),
        100,
        Body::Create {
            name: "g".into(),
            salt,
            members: vec![founder],
            certs: vec![],
            guardians: vec![],
            approvals: vec![],
            recovery: vec![],
        },
        |b| sign(&sk, b),
    )
    .unwrap();
    let mut g = Group::new(group);
    g.insert(create).unwrap();

    assert!(matches!(
        respond(&g, stranger, &Request::Summary),
        Response::Denied
    ));
    let fetch_all = Request::Fetch {
        author: founder,
        from: 1,
        to: 1,
    };
    assert!(matches!(
        respond(&g, stranger, &fetch_all),
        Response::Denied
    ));
    let Response::Summary(s) = respond(&g, founder, &Request::Summary) else {
        panic!("a member gets a summary")
    };
    assert_eq!(s, vv(&[(founder, 1)]));
    let Response::Messages(m) = respond(&g, founder, &fetch_all) else {
        panic!("a member gets messages")
    };
    assert_eq!(m.len(), 1);
}
