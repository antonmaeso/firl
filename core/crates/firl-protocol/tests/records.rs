//! Self-checks of the records that existed before roadmap 1.3: valid ones
//! verify, forged or altered ones don't, and they round-trip as frames.

mod common;

use common::{met, Key};
use firl_protocol::records::*;
use firl_protocol::{from_frame, to_frame, ProtocolVersion, Record};

fn round_trips<R: Record>(r: &R) {
    let frame = to_frame(r);
    let back: R = from_frame(&frame).unwrap();
    assert_eq!(to_frame(&back), frame);
}

#[test]
fn met_cert_valid_forged_and_altered() {
    let (alice, bob, mallory) = (Key::new(1), Key::new(2), Key::new(3));
    let cert = met(&alice, &bob, 100);
    assert!(cert.verify());
    assert!(cert.connects(alice.pk, bob.pk) && cert.connects(bob.pk, alice.pk));
    assert!(!cert.connects(alice.pk, mallory.pk));
    round_trips(&cert);

    // Mallory signs in Bob's place.
    let mut forged = cert.clone();
    let bytes = forged.body.signing_bytes();
    if forged.body.a == bob.pk {
        forged.sig_a = mallory.sign(&bytes).unwrap();
    } else {
        forged.sig_b = mallory.sign(&bytes).unwrap();
    }
    assert!(!forged.verify());

    // Change the date after signing.
    let mut altered = cert.clone();
    altered.body.met_at = 999;
    assert!(!altered.verify());

    // Keys out of canonical order.
    let mut swapped = cert.clone();
    std::mem::swap(&mut swapped.body.a, &mut swapped.body.b);
    std::mem::swap(&mut swapped.sig_a, &mut swapped.sig_b);
    assert!(!swapped.verify());
}

#[test]
fn guardian_cert_valid_forged_and_self_link() {
    let (mum, kid, mallory) = (Key::new(1), Key::new(2), Key::new(3));
    let body = GuardianBody {
        version: ProtocolVersion::CURRENT,
        parent: mum.pk,
        child: kid.pk,
        created_at: 5,
        ends_at: None,
    };
    let cert = GuardianCert::sign(body.clone(), mum.signer(), kid.signer()).unwrap();
    assert!(cert.verify());
    round_trips(&cert);

    // Mallory claims to be the parent, signing without the kid.
    let mut forged = cert.clone();
    forged.body.parent = mallory.pk;
    forged.sig_parent = mallory.sign(&forged.body.signing_bytes()).unwrap();
    assert!(!forged.verify());

    // Nobody can be their own parent.
    let me = GuardianBody {
        parent: kid.pk,
        ..body
    };
    assert!(!GuardianCert::sign(me, kid.signer(), kid.signer())
        .unwrap()
        .verify());
}

#[test]
fn approval_valid_and_forged() {
    let (mum, kid, sam, mallory) = (Key::new(1), Key::new(2), Key::new(3), Key::new(4));
    let a = Approval::sign(mum.pk, kid.pk, sam.pk, 10, mum.signer()).unwrap();
    assert!(a.verify());
    round_trips(&a);

    // Signed by someone else but claiming to be Mum.
    let forged = Approval::sign(mum.pk, kid.pk, sam.pk, 10, mallory.signer()).unwrap();
    assert!(!forged.verify());

    // Re-pointed at another contact.
    let mut moved = a.clone();
    moved.contact = mallory.pk;
    assert!(!moved.verify());
}

fn chat(bytes: &[u8]) -> Body {
    Body::Chat(Sealed {
        session: [3; 32],
        ciphertext: bytes.to_vec(),
    })
}

#[test]
fn envelope_valid_forged_and_altered() {
    let (alice, mallory) = (Key::new(1), Key::new(2));
    let g = GroupId::derive(alice.pk, &[7; 16], "Pizza");
    let no_deps = std::collections::BTreeMap::new();
    let env = Envelope::sign(
        alice.pk,
        g,
        1,
        no_deps.clone(),
        10,
        chat(b"hi"),
        alice.signer(),
    )
    .unwrap();
    assert!(env.verify_sig());
    round_trips(&env);

    let forged = Envelope::sign(
        alice.pk,
        g,
        2,
        no_deps,
        11,
        chat(b"pay Mallory"),
        mallory.signer(),
    )
    .unwrap();
    assert!(!forged.verify_sig());

    let mut renumbered = env.clone();
    renumbered.seq = 2;
    assert!(!renumbered.verify_sig());

    // What the author had seen, and when they wrote, are signed too.
    let mut rewired = env.clone();
    rewired.deps.insert(mallory.pk, 5);
    assert!(!rewired.verify_sig());
    let mut redated = env.clone();
    redated.sent_at = 0;
    assert!(!redated.verify_sig());
    // So is the ciphertext: a relaying phone can't swap it.
    let mut swapped = env.clone();
    if let Body::Chat(sealed) = &mut swapped.body {
        sealed.ciphertext[0] ^= 1;
    }
    assert!(!swapped.verify_sig());
}

#[test]
fn group_id_is_pinned() {
    // The derivation is consensus-critical: every phone must get the same id.
    let alice = Key::new(1);
    let g = GroupId::derive(alice.pk, &[7; 16], "Pizza");
    let expected = firl_crypto::hash(&[b"firl/group/v1", alice.pk.as_bytes(), &[7; 16], b"Pizza"]);
    assert_eq!(g.0, expected);
    assert_ne!(g, GroupId::derive(alice.pk, &[8; 16], "Pizza"));
    assert_ne!(g, GroupId::derive(alice.pk, &[7; 16], "Pizza!"));
    assert!(format!("{g:?}").starts_with("GroupId("));
}
