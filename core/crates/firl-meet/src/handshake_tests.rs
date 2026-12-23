//! Handshake tests: the happy path and every attack ADR 0045 names.

use super::*;
use crate::card::{Profile, MAX_PHOTO, MAX_PROFILE_NAME};
use crate::channel::Inner;
use crate::touch::role;
use crate::{Role, TOUCH_LIFETIME_SECS};
use firl_ports::{DeviceSigner, SoftwareSigner};
use firl_protocol::records::{DeviceKeys, EndpointCert, MetCert};

const NOW: u64 = 1_000_000;

struct Phone {
    signer: SoftwareSigner,
    endpoint: [u8; 32],
    card: Card,
}

fn phone(n: u8) -> Phone {
    let signer = SoftwareSigner::from_secret(&[n; 32]).expect("valid secret");
    let key = signer.public_key();
    let endpoint = [n; 32];
    let cert = EndpointCert::sign(key, endpoint, None, NOW - 10, |b| signer.sign(b)).unwrap();
    let device_keys =
        DeviceKeys::sign(key, [n; 32], [n + 1; 32], NOW - 10, |b| signer.sign(b)).unwrap();
    Phone {
        card: Card {
            cert,
            device_keys,
            attestation: Vec::new(),
            profile: Profile {
                name: format!("Phone {n}"),
                photo: jpeg(100 + n as usize),
            },
        },
        signer,
        endpoint,
    }
}

/// A JPEG-shaped photo of `len` bytes.
fn jpeg(len: usize) -> Vec<u8> {
    let mut photo = vec![0x55; len];
    photo[..3].copy_from_slice(&[0xFF, 0xD8, 0xFF]);
    photo[len - 2..].copy_from_slice(&[0xFF, 0xD9]);
    photo
}

fn offer(p: &Phone, seed: u8, now: u64) -> Offer {
    let mut random = [seed; 64];
    random[0] = p.endpoint[0];
    Offer::new(p.endpoint, None, now, random)
}

fn off() -> Attestation {
    Attestation::off()
}

/// The whole handshake between `i` (dialing) and `r`.
fn run(i: &Phone, oi: Offer, r: &Phone, or: Offer, now: u64) -> Result<(Met, Met), MeetError> {
    let (mut init, hello) = Initiator::start(oi, or.touch.clone(), now)?;
    let mut resp = Responder::new(or, None);
    let commit = resp.on_hello(&hello, &i.endpoint, now)?;
    let m1 = init.on_commit(&commit, now)?;
    let m2 = resp.on_noise1(&m1, &r.card, now)?;
    let (m3, met_i) = init.on_noise2(&m2, &i.card, off())?;
    let (shown, met_r) = resp.on_noise3(&m3, off())?;
    assert_eq!(shown, Msg::Shown);
    Ok((met_i, met_r))
}

fn pair() -> (Phone, Offer, Phone, Offer) {
    let (a, b) = (phone(1), phone(2));
    let (oa, ob) = (offer(&a, 10, NOW), offer(&b, 20, NOW));
    (a, oa, b, ob)
}

#[test]
fn two_phones_see_the_same_emoji_and_each_other() {
    let (a, oa, b, ob) = pair();
    let (mut ma, mut mb) = run(&a, oa, &b, ob, NOW).unwrap();
    assert_eq!(ma.emoji, mb.emoji);
    assert_eq!(ma.their_key, b.signer.public_key());
    assert_eq!(mb.their_key, a.signer.public_key());
    assert!(ma.initiator && !mb.initiator);
    // Each has the other's name and photo (ADR 0065).
    assert_eq!(ma.card.profile, b.card.profile);
    assert_eq!(mb.card.profile, a.card.profile);
    // Both sign the same body; the signatures make a valid MetCert.
    let body = ma.cert_body(a.signer.public_key());
    assert_eq!(body, mb.cert_body(b.signer.public_key()));
    let bytes = body.signing_bytes();
    let (sa, sb) = (
        a.signer.sign(&bytes).unwrap(),
        b.signer.sign(&bytes).unwrap(),
    );
    let (sig_a, sig_b) = if body.a == a.signer.public_key() {
        (sa, sb)
    } else {
        (sb, sa)
    };
    assert!(MetCert { body, sig_a, sig_b }.verify());
    // The channel works both ways, and a message is read once.
    let sealed = ma.channel.seal(&Inner::Waiting);
    assert!(matches!(mb.channel.open(&sealed), Ok(Inner::Waiting)));
    assert_eq!(
        mb.channel.open(&sealed).err(),
        Some(MeetError::NotThisMeeting)
    );
    let back = mb.channel.seal(&Inner::Cancel);
    assert!(matches!(ma.channel.open(&back), Ok(Inner::Cancel)));
    // Its own message doesn't open on the sender's side.
    let own = ma.channel.seal(&Inner::Ack);
    assert!(ma.channel.open(&own).is_err());
    // A words step rides the same channel, both ways, and carries its bytes.
    let step = ma.channel.seal(&Inner::Words(vec![1, 2, 3]));
    match mb.channel.open(&step) {
        Ok(Inner::Words(bytes)) => assert_eq!(bytes, vec![1, 2, 3]),
        other => panic!("expected the words step, got {other:?}"),
    }
    let answer = mb.channel.seal(&Inner::Words(vec![9]));
    assert!(matches!(ma.channel.open(&answer), Ok(Inner::Words(b)) if b == vec![9]));
    // A words step can't be read twice either.
    assert!(mb.channel.open(&step).is_err());
}

#[test]
fn every_meeting_has_its_own_emoji_and_nonces() {
    let (a, b) = (phone(1), phone(2));
    let (m1, _) = run(&a, offer(&a, 10, NOW), &b, offer(&b, 20, NOW), NOW).unwrap();
    let (m2, _) = run(&a, offer(&a, 11, NOW), &b, offer(&b, 21, NOW), NOW).unwrap();
    assert_ne!(m1.emoji, m2.emoji);
    let me = a.signer.public_key();
    assert_ne!(m1.cert_body(me).nonce_a, m2.cert_body(me).nonce_a);
}

#[test]
fn the_touch_decides_who_dials() {
    let (_, oa, _, ob) = pair();
    let r = role(oa.touch(), ob.touch()).unwrap();
    assert_eq!(
        r == Role::Initiator,
        oa.touch().commitment < ob.touch().commitment
    );
}

/// 🔒 Someone in the middle with their own keys: each honest phone finishes
/// a handshake, but with the attacker, and the emoji differ.
#[test]
fn someone_in_the_middle_shows_different_emoji() {
    let (a, b, m) = (phone(1), phone(2), phone(3));
    // A touched the attacker's device thinking it was B, and so did B.
    let (ma, mm1) = run(&a, offer(&a, 10, NOW), &m, offer(&m, 30, NOW), NOW).unwrap();
    let (mm2, mb) = run(&m, offer(&m, 31, NOW), &b, offer(&b, 20, NOW), NOW).unwrap();
    assert_eq!(ma.emoji, mm1.emoji);
    assert_eq!(mm2.emoji, mb.emoji);
    assert_ne!(ma.emoji, mb.emoji, "A and B would see different emoji");
    // And each sees the attacker's identity, not the other's.
    assert_eq!(ma.their_key, m.signer.public_key());
    assert_eq!(mb.their_key, m.signer.public_key());
}

/// 🔒 Someone in the middle passing the Noise messages through unchanged
/// but giving each phone a touch with its own endpoint: the handshake breaks.
#[test]
fn passing_noise_through_with_swapped_touches_breaks() {
    let (a, b, m) = (phone(1), phone(2), phone(3));
    let (oa, ob) = (offer(&a, 10, NOW), offer(&b, 20, NOW));
    // A is given B's commitment with the attacker's endpoint.
    let mut fake_b = ob.touch().clone();
    fake_b.endpoint = m.endpoint;
    let mut fake_a = oa.touch().clone();
    fake_a.endpoint = m.endpoint;
    let (mut init, _) = Initiator::start(oa, fake_b, NOW).unwrap();
    let mut resp = Responder::new(ob, None);
    let hello = Msg::Hello {
        touch: fake_a,
        to: Some(resp.touch().commitment),
    };
    let commit = resp.on_hello(&hello, &m.endpoint, NOW).unwrap();
    let m1 = init.on_commit(&commit, NOW).unwrap();
    let m2 = resp.on_noise1(&m1, &b.card, NOW).unwrap();
    assert_eq!(
        init.on_noise2(&m2, &a.card, off()).err(),
        Some(MeetError::Broken)
    );
}

/// 🔒 ADR 0038 point 4: a responder that picks its key after seeing the
/// initiator's (to grind the emoji) is refused.
#[test]
fn a_responder_that_changes_its_key_after_committing_is_refused() {
    let (a, oa, b, ob) = pair();
    let committed = ob.touch().clone();
    let (mut init, hello) = Initiator::start(oa, committed.clone(), NOW).unwrap();
    let mut honest = Responder::new(ob, None);
    let commit = honest.on_hello(&hello, &a.endpoint, NOW).unwrap();
    let m1 = init.on_commit(&commit, NOW).unwrap();
    // The attacker answers Noise 1 with a fresh key of its choice.
    let ground = offer(&b, 99, NOW);
    let ground_c = ground.touch().commitment;
    let mut grinder = Responder::new(ground, None);
    let hello2 = Msg::Hello {
        touch: match &hello {
            Msg::Hello { touch, .. } => touch.clone(),
            _ => unreachable!(),
        },
        to: Some(ground_c),
    };
    grinder.on_hello(&hello2, &a.endpoint, NOW).unwrap();
    let Msg::Noise { bytes, .. } = &m1 else {
        unreachable!()
    };
    let m1_for_grinder = Msg::Noise {
        session: ground_c,
        bytes: bytes.clone(),
    };
    let Msg::Noise { bytes: m2, .. } = grinder.on_noise1(&m1_for_grinder, &b.card, NOW).unwrap()
    else {
        unreachable!()
    };
    let forged = Msg::Noise {
        session: committed.commitment,
        bytes: m2,
    };
    assert_eq!(
        init.on_noise2(&forged, &a.card, off()).err(),
        Some(MeetError::GroundKey)
    );
}

/// 🔒 The responder's `Commit` must be the commitment its touch carried.
#[test]
fn a_changed_commitment_is_refused() {
    let (_, oa, _, ob) = pair();
    let (mut init, _) = Initiator::start(oa, ob.touch().clone(), NOW).unwrap();
    let other = Msg::Commit {
        commitment: [7; 32],
    };
    assert_eq!(
        init.on_commit(&other, NOW).err(),
        Some(MeetError::WrongCommitment)
    );
}

/// 🔒 An initiator whose Noise key isn't the one its touch committed to.
#[test]
fn an_initiator_that_changes_its_key_is_refused() {
    let (a, oa, b, ob) = pair();
    let target = ob.touch().clone();
    let (_, hello) = Initiator::start(oa, target.clone(), NOW).unwrap();
    let mut resp = Responder::new(ob, None);
    let commit = resp.on_hello(&hello, &a.endpoint, NOW).unwrap();
    let (mut other, _) = Initiator::start(offer(&a, 77, NOW), target, NOW).unwrap();
    let m1 = other.on_commit(&commit, NOW).unwrap();
    assert_eq!(
        resp.on_noise1(&m1, &b.card, NOW).err(),
        Some(MeetError::GroundKey)
    );
}

/// 🔒 Touches expire: this phone's own after a minute, another's (with
/// some clock skew) too, at every step.
#[test]
fn an_expired_touch_is_refused() {
    let (a, b) = (phone(1), phone(2));
    let late = NOW + TOUCH_LIFETIME_SECS + 1;
    // Own touch too old to start.
    let r = Initiator::start(offer(&a, 1, NOW), offer(&b, 2, late).touch().clone(), late);
    assert_eq!(r.err(), Some(MeetError::Expired));
    // Their touch too old (or far in the future).
    let old = offer(
        &b,
        2,
        NOW - TOUCH_LIFETIME_SECS - crate::CLOCK_SKEW_SECS - 1,
    );
    let r = Initiator::start(offer(&a, 1, NOW), old.touch().clone(), NOW);
    assert_eq!(r.err(), Some(MeetError::Expired));
    let future = offer(&b, 2, NOW + crate::CLOCK_SKEW_SECS + 1);
    let r = Initiator::start(offer(&a, 1, NOW), future.touch().clone(), NOW);
    assert_eq!(r.err(), Some(MeetError::Expired));
    // A slightly fast clock on the other phone is fine.
    let skewed = offer(&b, 2, NOW + 5);
    assert!(Initiator::start(offer(&a, 1, NOW), skewed.touch().clone(), NOW).is_ok());
    // The responder's own touch expired before the Hello came.
    let ob = offer(&b, 2, NOW);
    let (_, hello) = Initiator::start(offer(&a, 1, late), ob.touch().clone(), late).unwrap();
    let mut resp = Responder::new(ob, None);
    assert_eq!(
        resp.on_hello(&hello, &a.endpoint, late).err(),
        Some(MeetError::Expired)
    );
    // ... or between the Hello and Noise 1.
    let (oa, ob) = (offer(&a, 3, NOW), offer(&b, 4, NOW));
    let (mut init, hello) = Initiator::start(oa, ob.touch().clone(), NOW).unwrap();
    let mut resp = Responder::new(ob, None);
    let commit = resp.on_hello(&hello, &a.endpoint, NOW).unwrap();
    assert_eq!(
        init.on_commit(&commit, late).err(),
        Some(MeetError::Expired)
    );
    let (oa, ob) = (offer(&a, 5, NOW), offer(&b, 6, NOW));
    let (mut init, hello) = Initiator::start(oa, ob.touch().clone(), NOW).unwrap();
    let mut resp = Responder::new(ob, None);
    let commit = resp.on_hello(&hello, &a.endpoint, NOW).unwrap();
    let m1 = init.on_commit(&commit, NOW).unwrap();
    assert_eq!(
        resp.on_noise1(&m1, &b.card, late).err(),
        Some(MeetError::Expired)
    );
}

/// 🔒 A touch is used once: a replayed `Hello` is refused, and a recorded
/// one doesn't work on a new touch.
#[test]
fn a_replayed_touch_is_refused() {
    let (a, oa, b, ob) = pair();
    let (_, hello) = Initiator::start(oa, ob.touch().clone(), NOW).unwrap();
    let mut resp = Responder::new(ob, None);
    resp.on_hello(&hello, &a.endpoint, NOW).unwrap();
    assert!(resp.taken());
    assert_eq!(
        resp.on_hello(&hello, &a.endpoint, NOW).err(),
        Some(MeetError::NotThisMeeting)
    );
    // The same Hello, recorded, to B's next touch.
    let mut next = Responder::new(offer(&b, 21, NOW), None);
    assert_eq!(
        next.on_hello(&hello, &a.endpoint, NOW).err(),
        Some(MeetError::NotThisMeeting)
    );
    assert!(
        !next.taken(),
        "a Hello that isn't for the touch doesn't use it up"
    );
    // A Hello without the commitment (from someone never given the touch).
    let blind = Msg::Hello {
        touch: offer(&a, 50, NOW).touch().clone(),
        to: None,
    };
    assert_eq!(
        next.on_hello(&blind, &a.endpoint, NOW).err(),
        Some(MeetError::NotThisMeeting)
    );
    assert!(!next.taken());
}

/// 🔒 Once the touch delivered the other's touch, only that phone is answered.
#[test]
fn only_the_phone_touched_is_answered() {
    let (a, oa, b, ob) = pair();
    let c = phone(3);
    let target = ob.touch().clone();
    let mut resp = Responder::new(ob, Some(oa.touch().clone()));
    let (_, from_c) = Initiator::start(offer(&c, 30, NOW), target.clone(), NOW).unwrap();
    assert_eq!(
        resp.on_hello(&from_c, &c.endpoint, NOW).err(),
        Some(MeetError::NotThisMeeting)
    );
    let (_, from_a) = Initiator::start(oa, target, NOW).unwrap();
    // From another endpoint than its touch names.
    assert_eq!(
        resp.on_hello(&from_a, &c.endpoint, NOW).err(),
        Some(MeetError::WrongEndpoint)
    );
    assert!(resp.on_hello(&from_a, &a.endpoint, NOW).is_ok());
    let _ = b;
}

/// 🔒 A card for another endpoint, mixed identities, a forged signature or
/// a missing attestation: refused.
#[test]
fn a_wrong_identity_is_refused() {
    let (a, b, c) = (phone(1), phone(2), phone(3));
    let attempt = |card: &Card, att: Attestation| {
        let (oa, ob) = (offer(&a, 10, NOW), offer(&b, 20, NOW));
        let (mut init, hello) = Initiator::start(oa, ob.touch().clone(), NOW).unwrap();
        let mut resp = Responder::new(ob, None);
        let commit = resp.on_hello(&hello, &a.endpoint, NOW).unwrap();
        let m1 = init.on_commit(&commit, NOW).unwrap();
        let m2 = resp.on_noise1(&m1, card, NOW).unwrap();
        init.on_noise2(&m2, &a.card, att).err()
    };
    // B presents C's records: C's cert names C's endpoint.
    assert_eq!(attempt(&c.card, off()), Some(MeetError::WrongEndpoint));
    // B's cert with C's device keys.
    let mixed = Card {
        device_keys: c.card.device_keys.clone(),
        ..b.card.clone()
    };
    assert_eq!(attempt(&mixed, off()), Some(MeetError::BadCard));
    // A forged signature.
    let mut forged = b.card.clone();
    forged.device_keys.prekey = [0; 32];
    assert_eq!(attempt(&forged, off()), Some(MeetError::BadCard));
    let mut forged = b.card.clone();
    forged.cert.relay = Some("https://evil.example/".into());
    assert_eq!(attempt(&forged, off()), Some(MeetError::BadCard));
    // No attestation, where one is required (release builds).
    assert_eq!(
        attempt(&b.card, Attestation::required()),
        Some(MeetError::Attestation)
    );
    assert_eq!(attempt(&b.card, off()), None);
    // A handed-in check sees the card's own key and attestation bytes.
    let mut attested = b.card.clone();
    attested.attestation = vec![1, 2, 3];
    let key = b.card.cert.identity;
    let only = move |k: &firl_types::PublicKey, p: &[u8]| *k == key && p == [1, 2, 3];
    assert_eq!(attempt(&attested, Attestation::with(only)), None);
    assert_eq!(
        attempt(&b.card, Attestation::with(only)),
        Some(MeetError::Attestation)
    );
}

/// The largest card there may be (the longest name, the largest photo and
/// attestation) fits in a Noise message and a meeting frame.
#[test]
fn the_largest_card_still_meets() {
    let (mut a, oa, mut b, ob) = pair();
    for p in [&mut a, &mut b] {
        p.card.attestation = vec![9; 16 * 1024];
        p.card.profile = Profile {
            name: "𝔉".repeat(MAX_PROFILE_NAME / 4),
            photo: jpeg(MAX_PHOTO),
        };
    }
    let (ma, mb) = run(&a, oa, &b, ob, NOW).unwrap();
    assert_eq!(ma.card.profile, b.card.profile);
    assert_eq!(mb.card.profile.photo.len(), MAX_PHOTO);
}

/// 🔒 A name or photo over the limits, or a photo that isn't a JPEG, ends
/// the meeting: a phone decodes only small JPEGs from a stranger.
#[test]
fn an_oversized_or_odd_profile_is_refused() {
    let attempt = |profile: Profile| {
        let (a, oa, mut b, ob) = pair();
        b.card.profile = profile;
        let (mut init, hello) = Initiator::start(oa, ob.touch().clone(), NOW).unwrap();
        let mut resp = Responder::new(ob, None);
        let commit = resp.on_hello(&hello, &a.endpoint, NOW).unwrap();
        let m1 = init.on_commit(&commit, NOW).unwrap();
        let m2 = resp.on_noise1(&m1, &b.card, NOW).unwrap();
        init.on_noise2(&m2, &a.card, off()).err()
    };
    let name = |name: String| Profile {
        name,
        photo: Vec::new(),
    };
    let photo = |photo: Vec<u8>| Profile {
        name: String::new(),
        photo,
    };
    assert_eq!(attempt(Profile::default()), None, "nothing is fine");
    assert_eq!(attempt(name("a".repeat(MAX_PROFILE_NAME))), None);
    assert_eq!(
        attempt(name("a".repeat(MAX_PROFILE_NAME + 1))),
        Some(MeetError::BadCard)
    );
    assert_eq!(
        attempt(photo(jpeg(MAX_PHOTO + 1))),
        Some(MeetError::BadCard)
    );
    let mut png = jpeg(500);
    png[..4].copy_from_slice(b"\x89PNG");
    assert_eq!(attempt(photo(png)), Some(MeetError::BadCard));
    let mut cut = jpeg(500);
    cut.pop();
    assert_eq!(attempt(photo(cut)), Some(MeetError::BadCard));
}

/// 🔒 Any changed byte in the handshake ends it.
#[test]
fn a_tampered_transcript_is_refused() {
    let flip = |m: &Msg, at: usize| -> Msg {
        let Msg::Noise { session, bytes } = m else {
            unreachable!()
        };
        let mut bytes = bytes.clone();
        let i = at.min(bytes.len() - 1);
        bytes[i] ^= 1;
        Msg::Noise {
            session: *session,
            bytes,
        }
    };
    let start = || {
        let (a, oa, b, ob) = pair();
        let (init, hello) = Initiator::start(oa, ob.touch().clone(), NOW).unwrap();
        let mut resp = Responder::new(ob, None);
        let commit = resp.on_hello(&hello, &a.endpoint, NOW).unwrap();
        (a, b, init, resp, commit)
    };
    // Noise 1: its key changed.
    let (_, b, mut init, mut resp, commit) = start();
    let m1 = init.on_commit(&commit, NOW).unwrap();
    assert_eq!(
        resp.on_noise1(&flip(&m1, 3), &b.card, NOW).err(),
        Some(MeetError::GroundKey)
    );
    // Noise 2: past the key, and in the key.
    for at in [40, 1000, 5] {
        let (a, b, mut init, mut resp, commit) = start();
        let m1 = init.on_commit(&commit, NOW).unwrap();
        let m2 = resp.on_noise1(&m1, &b.card, NOW).unwrap();
        let got = init.on_noise2(&flip(&m2, at), &a.card, off()).err();
        let want = if at < 32 {
            MeetError::GroundKey
        } else {
            MeetError::Broken
        };
        assert_eq!(got, Some(want), "byte {at}");
    }
    // Noise 3.
    for at in [0, 50, 1000] {
        let (a, b, mut init, mut resp, commit) = start();
        let m1 = init.on_commit(&commit, NOW).unwrap();
        let m2 = resp.on_noise1(&m1, &b.card, NOW).unwrap();
        let (m3, _) = init.on_noise2(&m2, &a.card, off()).unwrap();
        assert_eq!(
            resp.on_noise3(&flip(&m3, at), off()).err(),
            Some(MeetError::Broken)
        );
    }
    // A sealed message.
    let (a, oa, b, ob) = pair();
    let (mut ma, mut mb) = run(&a, oa, &b, ob, NOW).unwrap();
    let Msg::Sealed {
        session,
        nonce,
        mut bytes,
    } = ma.channel.seal(&Inner::Ack)
    else {
        unreachable!()
    };
    bytes[0] ^= 1;
    let bad = Msg::Sealed {
        session,
        nonce,
        bytes,
    };
    assert_eq!(mb.channel.open(&bad).err(), Some(MeetError::Broken));
    // ... or one claiming another nonce.
    let Msg::Sealed { session, bytes, .. } = ma.channel.seal(&Inner::Ack) else {
        unreachable!()
    };
    let moved = Msg::Sealed {
        session,
        nonce: 77,
        bytes,
    };
    assert_eq!(mb.channel.open(&moved).err(), Some(MeetError::Broken));
}

#[test]
fn messages_out_of_turn_or_for_another_meeting_are_refused() {
    let (a, oa, b, ob) = pair();
    let (mut init, hello) = Initiator::start(oa, ob.touch().clone(), NOW).unwrap();
    let mut resp = Responder::new(ob, None);
    let noise = Msg::Noise {
        session: [0; 32],
        bytes: vec![0; 32],
    };
    assert_eq!(
        resp.on_noise1(&noise, &b.card, NOW).err(),
        Some(MeetError::OutOfTurn)
    );
    assert_eq!(
        resp.on_hello(&Msg::Shown, &a.endpoint, NOW).err(),
        Some(MeetError::OutOfTurn)
    );
    assert_eq!(
        init.on_noise2(&noise, &a.card, off()).err(),
        Some(MeetError::OutOfTurn)
    );
    let commit = resp.on_hello(&hello, &a.endpoint, NOW).unwrap();
    assert_eq!(
        resp.on_noise3(&noise, off()).err(),
        Some(MeetError::OutOfTurn)
    );
    let _ = init.on_commit(&commit, NOW).unwrap();
    assert_eq!(
        init.on_commit(&commit, NOW).err(),
        Some(MeetError::OutOfTurn)
    );
    assert_eq!(
        init.on_noise2(&noise, &a.card, off()).err(),
        Some(MeetError::NotThisMeeting)
    );
    // This phone's own touch.
    let o = offer(&a, 40, NOW);
    let own = o.touch().clone();
    assert_eq!(Initiator::start(o, own, NOW).err(), Some(MeetError::Own));
}

#[test]
fn errors_say_something() {
    for e in [
        MeetError::Malformed,
        MeetError::Version,
        MeetError::Expired,
        MeetError::Own,
        MeetError::NotThisMeeting,
        MeetError::OutOfTurn,
        MeetError::GroundKey,
        MeetError::WrongCommitment,
        MeetError::Broken,
        MeetError::BadCard,
        MeetError::WrongEndpoint,
        MeetError::Attestation,
    ] {
        assert!(!e.to_string().is_empty());
    }
    let (a, oa, b, ob) = pair();
    let (ma, _) = run(&a, oa, &b, ob, NOW).unwrap();
    // 🔒 Nothing of the meeting reaches a log.
    assert_eq!(format!("{ma:?}"), "Met(..)");
}
