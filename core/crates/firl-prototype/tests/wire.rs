//! Records on the wire (roadmap 1.2): every record type travels as a
//! versioned `firl-protocol` frame, and records from other protocol versions
//! are refused cleanly instead of being misread.

use firl_protocol::records::Sealed;
use firl_protocol::{
    from_frame, read_header, to_frame, FrameError, ProtocolVersion, Record, VersionError,
};
use firl_prototype::group::{Proofs, Replica};
use firl_prototype::guardian::{Approval, GuardianCert};
use firl_prototype::message::{Body, Envelope};
use firl_prototype::metcert::MetCert;
use firl_prototype::sim::Sim;
use firl_prototype::Reject;

const NEWER: ProtocolVersion = ProtocolVersion(ProtocolVersion::CURRENT.0 + 1);
const OLDER: ProtocolVersion = ProtocolVersion(ProtocolVersion::OLDEST_SUPPORTED.0 - 1);

/// Encodes, decodes, and checks the decoded record encodes to the same bytes.
fn round_trip<R: Record>(r: &R) -> R {
    let frame = to_frame(r);
    assert_eq!(
        read_header(&frame).unwrap().version,
        ProtocolVersion::CURRENT
    );
    let back: R = from_frame(&frame).expect("own frames decode");
    assert_eq!(to_frame(&back), frame);
    back
}

/// Alice, Bob and Kid (supervised by Mum) in a group, with a message sent.
fn world() -> Sim {
    let mut sim = Sim::new(&["Alice", "Bob", "Mum", "Kid"]);
    sim.make_guardian("Mum", "Kid");
    sim.all_meet(&["Alice", "Bob", "Kid"]);
    sim.approve("Mum", "Kid", "Alice");
    sim.approve("Mum", "Kid", "Bob");
    let g = sim.create_group("Alice", "Pizza", &["Bob", "Kid"]).unwrap();
    sim.send("Alice", g, "pizza? 🍕");
    sim
}

#[test]
fn every_record_type_round_trips_as_a_frame() {
    let mut sim = world();
    let cert: MetCert = sim.phone("Alice").contacts[0].clone();
    assert!(round_trip(&cert).verify());
    let link: GuardianCert = sim.phone("Kid").guardians[0].clone();
    assert!(round_trip(&link).verify());
    let approval: Approval = sim.phone("Kid").approvals[0].clone();
    assert!(round_trip(&approval).verify());

    let alice = sim.id("Alice");
    let replica = sim.phone("Alice").groups.values().next().unwrap();
    // #1 is the Create (carrying nested MetCerts, guardian links, approvals).
    for env in replica.range(alice, 1, 2) {
        let back = round_trip(&env);
        assert!(back.verify_sig());
    }
}

#[test]
fn records_are_written_under_the_current_version() {
    let mut sim = world();
    assert_eq!(
        sim.phone("Alice").contacts[0].body.version,
        ProtocolVersion::CURRENT
    );
    assert_eq!(
        sim.phone("Kid").guardians[0].body.version,
        ProtocolVersion::CURRENT
    );
    assert_eq!(
        sim.phone("Kid").approvals[0].version,
        ProtocolVersion::CURRENT
    );
}

/// A message signed properly, but by an app that speaks protocol `v`.
fn message_from_app_version(sim: &mut Sim, v: ProtocolVersion) -> Envelope {
    let g = *sim.phone("Alice").groups.keys().next().unwrap();
    let alice = sim.phone("Alice").identity.clone();
    let mut env = sim.phone("Alice").groups[&g]
        .forge(
            &alice,
            0,
            Body::Chat(Sealed {
                session: [0; 32],
                ciphertext: "from the future".as_bytes().to_vec(),
            }),
        )
        .expect("software keys always sign");
    env.version = v;
    env.sig = alice.sign(&env.signing_bytes()).unwrap();
    env
}

#[test]
fn message_from_a_newer_app_is_refused_not_misread() {
    let mut sim = world();
    let env = message_from_app_version(&mut sim, NEWER);
    // As bytes: refused at the frame header, before the body is parsed.
    assert_eq!(
        from_frame::<Envelope>(&to_frame(&env)).err(),
        Some(FrameError::Version(VersionError::TooNew(NEWER)))
    );
    // As a struct handed straight to the rules: refused too, nothing stored.
    let bob = sim.phone("Bob").groups.values_mut().next().unwrap();
    assert_eq!(
        bob.insert(env),
        Err(Reject::UnsupportedVersion(VersionError::TooNew(NEWER)))
    );
    assert!(!bob
        .chats()
        .iter()
        .any(|(_, _, s)| s.ciphertext == b"from the future"));
}

#[test]
fn message_from_a_too_old_app_is_refused() {
    let mut sim = world();
    let env = message_from_app_version(&mut sim, OLDER);
    assert_eq!(
        from_frame::<Envelope>(&to_frame(&env)).err(),
        Some(FrameError::Version(VersionError::TooOld(OLDER)))
    );
    let bob = sim.phone("Bob").groups.values_mut().next().unwrap();
    assert_eq!(
        bob.insert(env),
        Err(Reject::UnsupportedVersion(VersionError::TooOld(OLDER)))
    );
}

#[test]
fn changing_the_version_of_a_signed_message_breaks_its_signature() {
    // The version is signed: a relay can't relabel a message as another version.
    let mut sim = world();
    let alice = sim.id("Alice");
    let replica = sim.phone("Alice").groups.values().next().unwrap();
    let mut env = replica.range(alice, 2, 2).pop().unwrap();
    let original = env.signing_bytes();
    env.version = NEWER;
    assert_ne!(env.signing_bytes(), original);
    assert!(!env.verify_sig());
}

#[test]
fn a_met_cert_from_a_newer_app_does_not_count() {
    // Both people genuinely signed it, but under rules this phone doesn't
    // know, so it can't prove they met.
    let mut sim = world();
    let mut cert = sim.phone("Alice").contacts[0].clone();
    cert.body.version = NEWER;
    let bytes = cert.body.signing_bytes();
    let (a, b) = (cert.body.a, cert.body.b);
    let (na, nb) = (sim.name_of(a), sim.name_of(b));
    let (ia, ib) = (
        sim.phone(&na).identity.clone(),
        sim.phone(&nb).identity.clone(),
    );
    cert.sig_a = ia.sign(&bytes).unwrap();
    cert.sig_b = ib.sign(&bytes).unwrap();
    assert!(!cert.verify());
    // A group whose only proof is that cert is refused by the rules.
    let proofs = Proofs {
        certs: vec![cert],
        ..Proofs::default()
    };
    let err = Replica::create(&ia, "Pizza", vec![a, b], proofs, 0)
        .err()
        .expect("refused");
    assert!(matches!(err, Reject::HaveNotMet(_, _)), "{err:?}");
}

#[test]
fn newer_peer_is_skipped_and_data_fetched_elsewhere() {
    let mut sim = Sim::new(&["Alice", "Bob", "Carol"]);
    sim.all_meet(&["Alice", "Bob", "Carol"]);
    let g = sim
        .create_group("Alice", "Pizza", &["Bob", "Carol"])
        .unwrap();
    sim.phone("Carol").online = false;
    sim.send("Alice", g, "see you at 8");
    sim.sync("Bob", g);
    sim.phone("Carol").online = true;
    sim.phone("Bob").newer_protocol = true; // Bob updated first
    sim.phone("Bob").latency_ms = 10; // and answers first

    let report = sim.sync("Carol", g);
    // Two frames from Bob are refused: Alice's #2 and Bob's own `Seen`
    // (which only Bob has, so Carol can't get it until she updates).
    assert_eq!(report.rejected.len(), 2);
    for r in &report.rejected {
        assert_eq!(
            r.3,
            Reject::Malformed(FrameError::Version(VersionError::TooNew(NEWER)))
        );
    }
    assert_eq!(sim.texts("Carol", g), vec!["Alice#2: see you at 8"]);
}
