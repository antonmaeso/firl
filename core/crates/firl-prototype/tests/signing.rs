//! The prototype signs through the `DeviceSigner` port with P-256 (roadmap 1.1).

use firl_ports::{SignError, SoftwareSigner};
use firl_protocol::records::Sealed;
use firl_prototype::identity::Identity;
use firl_prototype::message::Body;
use firl_prototype::metcert::ExchangeError;
use firl_prototype::sim::Sim;
use firl_prototype::Reject;
use std::sync::Arc;

/// Gives `name` a key whose "user authenticated" state the test controls.
fn lockable(sim: &mut Sim, name: &str) -> Arc<SoftwareSigner> {
    let signer = Arc::new(SoftwareSigner::generate());
    sim.set_identity(name, Identity::from_signer(signer.clone()));
    signer
}

/// P-256 group order n, big-endian.
const N: [u8; 32] = [
    0xff, 0xff, 0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
    0xbc, 0xe6, 0xfa, 0xad, 0xa7, 0x17, 0x9e, 0x84, 0xf3, 0xb9, 0xca, 0xc2, 0xfc, 0x63, 0x25, 0x51,
];

/// (r, n − s): the other ECDSA encoding of the same signature.
fn high_s_twin(sig: &firl_crypto::Signature) -> firl_crypto::Signature {
    let mut out = sig.0;
    let mut borrow = 0i16;
    for i in (0..32).rev() {
        let d = N[i] as i16 - sig.0[32 + i] as i16 - borrow;
        borrow = (d < 0) as i16;
        out[32 + i] = d.rem_euclid(256) as u8;
    }
    firl_crypto::Signature(out)
}

#[test]
fn identities_are_p256_keys() {
    let sim = Sim::new(&["Alice"]);
    let id = sim.id("Alice");
    assert_eq!(id.as_bytes().len(), 33);
    assert_eq!(firl_crypto::parse_public_key(id.as_bytes()), Ok(id));
}

#[test]
fn locked_key_sends_nothing() {
    let mut sim = Sim::new(&["Alice", "Bob"]);
    let alice = lockable(&mut sim, "Alice");
    sim.meet("Alice", "Bob");
    let g = sim.create_group("Alice", "Pizza", &["Bob"]).unwrap();

    alice.set_locked(true);
    let err = sim
        .compose(
            "Alice",
            g,
            Body::Chat(Sealed {
                session: [0; 32],
                ciphertext: "pizza?".as_bytes().to_vec(),
            }),
        )
        .unwrap_err();
    assert_eq!(err, Reject::SigningFailed(SignError::NeedsAuth));
    assert!(sim.texts("Alice", g).is_empty(), "nothing applied locally");

    alice.set_locked(false);
    sim.send("Alice", g, "pizza?");
    assert_eq!(sim.texts("Alice", g).len(), 1);
}

#[test]
fn locked_key_cannot_meet() {
    let mut sim = Sim::new(&["Alice", "Bob"]);
    let bob = lockable(&mut sim, "Bob");
    bob.set_locked(true);
    let err = sim.meet_with("Alice", "Bob", 3, -50).unwrap_err();
    assert_eq!(err, ExchangeError::SigningFailed(SignError::NeedsAuth));
    assert!(sim.phone("Alice").contacts.is_empty());
    assert!(sim.phone("Bob").contacts.is_empty());
}

#[test]
fn high_s_copy_of_a_real_message_is_rejected() {
    // Mallory relays Alice's message but swaps the signature for its high-S
    // twin. Plain ECDSA would accept it; firl only accepts the low-S form,
    // so each message has exactly one valid signature.
    let mut sim = Sim::new(&["Alice", "Bob"]);
    sim.meet("Alice", "Bob");
    let g = sim.create_group("Alice", "Pizza", &["Bob"]).unwrap();
    sim.send("Alice", g, "pizza?");
    let alice = sim.id("Alice");
    let replica = sim.phone("Alice").groups.get(&g).unwrap();
    let mut env = replica.range(alice, 2, 2).pop().unwrap();
    assert!(env.verify_sig());
    env.sig = high_s_twin(&env.sig);
    assert!(!env.verify_sig());

    let bob = sim.phone("Bob").groups.get_mut(&g).unwrap();
    assert_eq!(bob.insert(env), Err(Reject::BadSignature));
}
