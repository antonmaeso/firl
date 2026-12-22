//! Encryption sessions (roadmap 1.6, ADR 0004, ADR 0024).

use firl_engine::sessions::{
    OpenError, Received, SessionError, Sessions, ROTATE_AFTER_MESSAGES, ROTATE_AFTER_SECS,
};
use firl_protocol::records::{DeviceKeys, Direct, GroupId, RelayNote};
use firl_types::{PublicKey, Signature};
use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature as EcdsaSignature, SigningKey};
use std::collections::BTreeSet;
use std::convert::Infallible;

/// A test phone: identity key + encryption state.
struct Phone {
    sk: SigningKey,
    pk: PublicKey,
    s: Sessions,
}

impl Phone {
    fn new(seed: u8) -> Phone {
        let sk = SigningKey::from_slice(&[seed; 32]).unwrap();
        let pk = firl_crypto::parse_public_key(&sk.verifying_key().to_sec1_bytes()).unwrap();
        Phone {
            s: Sessions::new(pk),
            sk,
            pk,
        }
    }
    fn sign(&self, msg: &[u8]) -> Result<Signature, Infallible> {
        let sig: EcdsaSignature = self.sk.sign(msg);
        Ok(firl_crypto::signature_from_raw(&sig.to_bytes()).unwrap())
    }
    fn keys(&self) -> DeviceKeys {
        self.s.device_keys(10, |b| self.sign(b)).unwrap()
    }
}

const G: GroupId = GroupId([7; 32]);

/// `a` and `b` meet: swap keys, Hello there and back.
fn meet(a: &mut Phone, b: &mut Phone) {
    a.s.add_peer(b.keys()).unwrap();
    b.s.add_peer(a.keys()).unwrap();
    let hello = a.s.start(b.pk).unwrap();
    assert!(hello.prekey);
    let Received::Hello { reply: Some(reply) } = b.s.receive(&hello).unwrap() else {
        panic!("expected a reply")
    };
    assert_eq!(
        a.s.receive(&reply).unwrap(),
        Received::Hello { reply: None }
    );
}

fn deliver(shares: &[Direct], to: &mut [&mut Phone]) {
    for d in shares {
        for p in to.iter_mut() {
            if p.pk == d.to {
                assert_eq!(p.s.receive(d).unwrap(), Received::GroupKey { group: G });
            }
        }
    }
}

fn readers(ps: &[&Phone]) -> BTreeSet<PublicKey> {
    ps.iter().map(|p| p.pk).collect()
}

fn three() -> (Phone, Phone, Phone) {
    let (mut a, mut b, mut c) = (Phone::new(1), Phone::new(2), Phone::new(3));
    meet(&mut a, &mut b);
    meet(&mut a, &mut c);
    meet(&mut b, &mut c);
    (a, b, c)
}

#[test]
fn pairwise_sessions_start_and_confirm() {
    let (mut a, mut b) = (Phone::new(1), Phone::new(2));
    assert!(!a.s.has_session(b.pk));
    meet(&mut a, &mut b);
    assert!(a.s.has_session(b.pk) && b.s.has_session(a.pk));
}

#[test]
fn members_read_each_others_messages_and_their_own() {
    let (mut a, mut b, mut c) = three();
    let s = a.s.seal(G, &readers(&[&b, &c]), 100, b"pizza?");
    assert!(s.rotated && s.missing.is_empty());
    assert_eq!(s.shares.len(), 2);
    deliver(&s.shares, &mut [&mut b, &mut c]);
    let author = a.pk;
    for p in [&mut a, &mut b, &mut c] {
        assert_eq!(p.s.open(G, author, &s.sealed).unwrap(), b"pizza?");
    }
    // The same session goes on: no new keys needed.
    let s2 = a.s.seal(G, &readers(&[&b, &c]), 101, b"ordering now");
    assert!(!s2.rotated && s2.shares.is_empty());
    assert_eq!(b.s.open(G, a.pk, &s2.sealed).unwrap(), b"ordering now");
}

#[test]
fn a_removed_member_cant_read_new_messages() {
    let (mut a, mut b, mut c) = three();
    let first = a.s.seal(G, &readers(&[&b, &c]), 100, b"before");
    deliver(&first.shares, &mut [&mut b, &mut c]);
    assert!(c.s.open(G, a.pk, &first.sealed).is_ok());
    // Carol is removed: Alice's next message starts a session Carol never gets.
    let after = a.s.seal(G, &readers(&[&b]), 101, b"after");
    assert!(after.rotated);
    assert!(after.shares.iter().all(|d| d.to != c.pk));
    deliver(&after.shares, &mut [&mut b]);
    assert_eq!(b.s.open(G, a.pk, &after.sealed).unwrap(), b"after");
    assert_eq!(c.s.open(G, a.pk, &after.sealed), Err(OpenError::NoKey));
}

#[test]
fn a_newcomer_cant_read_what_was_sent_before_they_joined() {
    let (mut a, mut b, mut c) = three();
    let before = a.s.seal(G, &readers(&[&b]), 100, b"secret plans");
    deliver(&before.shares, &mut [&mut b]);
    let after = a.s.seal(G, &readers(&[&b, &c]), 101, b"welcome Carol");
    assert!(after.rotated);
    deliver(&after.shares, &mut [&mut b, &mut c]);
    assert_eq!(c.s.open(G, a.pk, &after.sealed).unwrap(), b"welcome Carol");
    assert_eq!(c.s.open(G, a.pk, &before.sealed), Err(OpenError::NoKey));
}

#[test]
fn sessions_rotate_after_100_messages_or_7_days() {
    let (mut a, b, _) = three();
    let r = readers(&[&b]);
    assert!(a.s.seal(G, &r, 0, b"1").rotated);
    for i in 2..=ROTATE_AFTER_MESSAGES {
        assert!(!a.s.seal(G, &r, 0, b"x").rotated, "message {i}");
    }
    assert!(a.s.seal(G, &r, 0, b"101st").rotated);
    // Time: just before 7 days, the same session; at 7 days, a new one.
    assert!(!a.s.seal(G, &r, ROTATE_AFTER_SECS - 1, b"x").rotated);
    assert!(a.s.seal(G, &r, ROTATE_AFTER_SECS, b"x").rotated);
}

#[test]
fn a_session_key_only_opens_its_own_authors_messages() {
    let (mut a, mut b, mut c) = three();
    let s = a.s.seal(G, &readers(&[&b, &c]), 100, b"from Alice");
    deliver(&s.shares, &mut [&mut b, &mut c]);
    // Carol claims Alice's ciphertext as her own message: Bob has no key
    // for a session of Carol's with that id.
    assert_eq!(b.s.open(G, c.pk, &s.sealed), Err(OpenError::NoKey));
    // The key is bound to its group too.
    assert_eq!(
        b.s.open(GroupId([8; 32]), a.pk, &s.sealed),
        Err(OpenError::NoKey)
    );
}

#[test]
fn damaged_ciphertext_doesnt_open() {
    let (mut a, mut b, _) = three();
    let mut s = a.s.seal(G, &readers(&[&b]), 100, b"hello");
    deliver(&s.shares, &mut [&mut b]);
    let n = s.sealed.ciphertext.len();
    s.sealed.ciphertext[n / 2] ^= 1;
    assert_eq!(b.s.open(G, a.pk, &s.sealed), Err(OpenError::Undecryptable));
}

#[test]
fn passing_phones_see_no_content_or_keys() {
    let (mut a, b, _) = three();
    let text = b"the meeting point is the old oak";
    let s = a.s.seal(G, &readers(&[&b]), 100, text);
    let contains = |hay: &[u8], needle: &[u8]| hay.windows(needle.len()).any(|w| w == needle);
    assert!(!contains(&s.sealed.ciphertext, b"meeting point"));
    // Someone without the key gets nothing out of it.
    let mut eve = Phone::new(9);
    assert_eq!(eve.s.open(G, a.pk, &s.sealed), Err(OpenError::NoKey));
    // Nor out of the key share addressed to Bob.
    let share = &s.shares[0];
    eve.s.add_peer(a.keys()).unwrap();
    assert_eq!(eve.s.receive(share), Err(SessionError::NotForMe));
    let mut readdressed = share.clone();
    readdressed.to = eve.pk;
    assert!(eve.s.receive(&readdressed).is_err());
}

#[test]
fn forged_device_keys_are_refused() {
    let (mut a, eve) = (Phone::new(1), Phone::new(9));
    let mut forged = eve.keys();
    forged.key = Phone::new(2).pk; // Eve's keys under Bob's identity
    assert_eq!(a.s.add_peer(forged), Err(SessionError::BadDeviceKeys));
    assert_eq!(a.s.start(eve.pk), Err(SessionError::UnknownPeer));
}

#[test]
fn a_hello_from_keys_other_than_the_senders_is_refused() {
    let (mut a, mut b, mut eve) = (Phone::new(1), Phone::new(2), Phone::new(9));
    b.s.add_peer(a.keys()).unwrap();
    // Eve starts a session with Bob from her own Olm keys, claiming to be Alice.
    eve.s.add_peer(b.keys()).unwrap();
    let mut hello = eve.s.start(b.pk).unwrap();
    hello.from = a.pk;
    assert_eq!(b.s.receive(&hello), Err(SessionError::WrongSender));
    assert!(!b.s.has_session(a.pk));
    let _ = &mut a;
}

#[test]
fn a_replayed_hello_doesnt_break_the_session() {
    let (mut a, mut b) = (Phone::new(1), Phone::new(2));
    a.s.add_peer(b.keys()).unwrap();
    b.s.add_peer(a.keys()).unwrap();
    let hello = a.s.start(b.pk).unwrap();
    let Received::Hello { reply: Some(reply) } = b.s.receive(&hello).unwrap() else {
        panic!()
    };
    a.s.receive(&reply).unwrap();
    assert!(b.s.receive(&hello).is_err(), "replay refused");
    // The session still works both ways.
    let s = a.s.seal(G, &readers(&[&b]), 1, b"still fine");
    deliver(&s.shares, &mut [&mut b]);
    assert_eq!(b.s.open(G, a.pk, &s.sealed).unwrap(), b"still fine");
}

#[test]
fn readers_without_a_session_are_reported_missing() {
    let (mut a, b) = (Phone::new(1), Phone::new(2));
    let s = a.s.seal(G, &readers(&[&b]), 1, b"hi");
    assert_eq!(s.missing, vec![b.pk]);
    assert!(s.shares.is_empty());
}

#[test]
fn a_reader_gets_the_key_once_a_session_appears() {
    // K22: b had no pairwise session when a's session started.
    let (mut a, mut b) = (Phone::new(1), Phone::new(2));
    let before = a.s.seal(G, &readers(&[&b]), 1, b"before");
    assert_eq!(before.missing, vec![b.pk]);
    assert!(a.s.reshare(b.pk).is_empty(), "still no session");
    meet(&mut a, &mut b);
    let shares = a.s.reshare(b.pk);
    assert_eq!(shares.len(), 1);
    deliver(&shares, &mut [&mut b]);
    assert!(a.s.reshare(b.pk).is_empty(), "shared once");
    // The same session goes on (no rotation), and b reads from here on;
    // what was sent before the key arrived stays locked.
    let after = a.s.seal(G, &readers(&[&b]), 2, b"after");
    assert!(!after.rotated && after.shares.is_empty());
    assert_eq!(b.s.open(G, a.pk, &after.sealed).unwrap(), b"after");
    assert!(b.s.open(G, a.pk, &before.sealed).is_err());
}

#[test]
fn the_other_side_of_a_new_session_reshares_too() {
    // b's session started while b had no session with a; a sets one up.
    let (mut a, mut b) = (Phone::new(1), Phone::new(2));
    b.s.seal(G, &readers(&[&a]), 1, b"hi");
    meet(&mut a, &mut b); // a's Hello reaches b: b now has a session
    let shares = b.s.reshare(a.pk);
    deliver(&shares, &mut [&mut a]);
    let s = b.s.seal(G, &readers(&[&a]), 2, b"now you can read");
    assert_eq!(a.s.open(G, b.pk, &s.sealed).unwrap(), b"now you can read");
}

#[test]
fn nobody_gets_a_key_reshared_after_leaving_the_readers() {
    let (mut a, b, mut c) = (Phone::new(1), Phone::new(2), Phone::new(3));
    meet(&mut a, &mut c);
    a.s.seal(G, &readers(&[&b, &c]), 1, b"hi");
    // b is removed before a session with b appears: a new session starts.
    a.s.seal(G, &readers(&[&c]), 2, b"without b");
    let mut b = b;
    meet(&mut a, &mut b);
    assert!(a.s.reshare(b.pk).is_empty());
}

#[test]
fn the_sender_never_shares_with_itself() {
    let (mut a, b, _) = three();
    let mut r = readers(&[&b]);
    r.insert(a.pk);
    let s = a.s.seal(G, &r, 1, b"hi");
    assert!(s.shares.iter().all(|d| d.to != a.pk));
    assert!(s.missing.is_empty());
}

// ── Saving and restoring (roadmap 1.7) ──

const PICKLE_KEY: [u8; 32] = [0x5a; 32];

/// `p`'s sessions after a save and a restore, as after a restart.
fn restart(p: &mut Phone) {
    let bytes = p.s.save(&PICKLE_KEY);
    p.s = Sessions::restore(p.pk, &bytes, &PICKLE_KEY).unwrap();
}

#[test]
fn sessions_carry_on_after_a_restart() {
    let (mut a, mut b, mut c) = three();
    let first = a.s.seal(G, &readers(&[&b, &c]), 100, b"before");
    deliver(&first.shares, &mut [&mut b, &mut c]);
    for p in [&mut a, &mut b, &mut c] {
        restart(p);
    }
    // Old messages still open; the sending session goes on (no rotation).
    assert_eq!(b.s.open(G, a.pk, &first.sealed).unwrap(), b"before");
    let next = a.s.seal(G, &readers(&[&b, &c]), 101, b"after");
    assert!(!next.rotated);
    assert_eq!(c.s.open(G, a.pk, &next.sealed).unwrap(), b"after");
    // Pairwise sessions survive too: a new group key still gets through.
    let other = b.s.seal(G, &readers(&[&a]), 102, b"from Bob");
    deliver(&other.shares, &mut [&mut a]);
    assert_eq!(a.s.open(G, b.pk, &other.sealed).unwrap(), b"from Bob");
    // And the rotation counters: still a new session when readers change.
    assert!(a.s.seal(G, &readers(&[&b]), 103, b"x").rotated);
}

#[test]
fn saved_sessions_reveal_no_keys_or_content() {
    let (mut a, mut b, _) = three();
    let text = b"the meeting point is the old oak";
    let s = a.s.seal(G, &readers(&[&b]), 1, text);
    deliver(&s.shares, &mut [&mut b]);
    let saved = b.s.save(&PICKLE_KEY);
    let contains = |needle: &[u8]| saved.windows(needle.len()).any(|w| w == needle);
    assert!(!contains(&PICKLE_KEY));
    assert!(!contains(b"meeting point"));
    // The secret state is encrypted under the pickle key: another key gives
    // other bytes, and only the right key restores it.
    let mut other = PICKLE_KEY;
    other[0] ^= 1;
    assert_ne!(b.s.save(&other), saved);
    let mut restored = Sessions::restore(b.pk, &saved, &PICKLE_KEY).unwrap();
    assert_eq!(restored.open(G, a.pk, &s.sealed).unwrap(), text);
}

#[test]
fn restoring_with_the_wrong_key_or_identity_fails() {
    let (a, _, _) = three();
    let saved = a.s.save(&PICKLE_KEY);
    let mut wrong = PICKLE_KEY;
    wrong[0] ^= 1;
    assert!(Sessions::restore(a.pk, &saved, &wrong).is_err());
    assert!(Sessions::restore(Phone::new(2).pk, &saved, &PICKLE_KEY).is_err());
    let cut = &saved[..saved.len() - 1];
    assert!(Sessions::restore(a.pk, cut, &PICKLE_KEY).is_err());
}

#[test]
fn a_key_still_owed_survives_a_restart() {
    let (mut a, mut b) = (Phone::new(1), Phone::new(2));
    a.s.seal(G, &readers(&[&b]), 1, b"hi");
    restart(&mut a);
    meet(&mut a, &mut b);
    let shares = a.s.reshare(b.pk);
    assert_eq!(shares.len(), 1, "K22 share still owed after the restart");
    deliver(&shares, &mut [&mut b]);
}

#[test]
fn a_relay_note_reaches_only_the_peer_it_is_for() {
    let (mut a, mut b, mut c) = three();
    let d = a.s.seal_relay(b.pk, RelayNote::Ask).unwrap();
    assert!(matches!(c.s.receive(&d), Err(SessionError::NotForMe)));
    let Ok(Received::Relay(note)) = b.s.receive(&d) else {
        panic!("a relay note should arrive as one");
    };
    assert_eq!(note, RelayNote::Ask);
    assert!(b.s.receive(&d).is_err(), "a replay is refused");
}
