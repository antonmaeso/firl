//! Endpoint certs and network packets (ADR 0033).

mod common;

use common::Key;
use firl_protocol::records::*;
use firl_protocol::{
    from_frame, to_frame, FrameError, ProtocolVersion, Record, RecordKind, VersionError,
};

fn cert(k: &Key, signer: &Key, relay: Option<&str>) -> EndpointCert {
    EndpointCert::sign(k.pk, [7; 32], relay.map(String::from), 10, signer.signer()).unwrap()
}

#[test]
fn endpoint_cert_valid_and_round_trip() {
    let a = Key::new(1);
    let c = cert(&a, &a, Some("https://pi.local:3340"));
    c.verify().unwrap();
    let back: EndpointCert = from_frame(&to_frame(&c)).unwrap();
    assert_eq!(back, c);
}

#[test]
fn endpoint_cert_forged_or_swapped_is_rejected() {
    let (a, eve) = (Key::new(1), Key::new(9));
    // Eve vouches for an endpoint in Alice's name.
    assert_eq!(
        cert(&a, &eve, None).verify(),
        Err(RecordError::BadSignature)
    );
    // Swapping in Eve's endpoint after signing breaks it.
    let mut c = cert(&a, &a, None);
    c.endpoint = [9; 32];
    assert_eq!(c.verify(), Err(RecordError::BadSignature));
    // So does pointing it at another relay.
    let mut c = cert(&a, &a, Some("https://pi.local"));
    c.relay = Some("https://evil.example".into());
    assert_eq!(c.verify(), Err(RecordError::BadSignature));
}

#[test]
fn endpoint_cert_signature_is_not_a_device_keys_signature() {
    // Domain separation: the same fields signed as device keys don't verify.
    let a = Key::new(1);
    let c = cert(&a, &a, None);
    let d = DeviceKeys::sign(a.pk, c.endpoint, [0; 32], 10, a.signer()).unwrap();
    let mut forged = c.clone();
    forged.sig = d.sig;
    assert_eq!(forged.verify(), Err(RecordError::BadSignature));
}

#[test]
fn endpoint_cert_with_a_huge_relay_url_is_malformed() {
    let a = Key::new(1);
    let long = "x".repeat(MAX_RELAY_URL + 1);
    assert!(matches!(
        cert(&a, &a, Some(&long)).verify(),
        Err(RecordError::Malformed(_))
    ));
}

#[test]
fn endpoint_cert_from_a_newer_app_is_rejected() {
    let a = Key::new(1);
    let mut c = cert(&a, &a, None);
    c.version = ProtocolVersion(ProtocolVersion::CURRENT.0 + 1);
    c.sig = a.signer()(&c.signing_bytes()).unwrap();
    assert!(matches!(
        c.verify(),
        Err(RecordError::Version(VersionError::TooNew(_)))
    ));
}

#[test]
fn packets_round_trip_as_frames() {
    let a = Key::new(1);
    let packets = vec![
        Packet::Cert(cert(&a, &a, None)),
        Packet::Ask {
            group: GroupId([3; 32]),
            request: vec![1, 2, 3],
        },
        Packet::Poke {
            group: GroupId([3; 32]),
        },
        Packet::ProofsAsk {
            members: vec![a.pk],
        },
        Packet::Proofs(ProofSet::default()),
        Packet::Ack,
        Packet::Refused,
        Packet::WordsAsk {
            salt: [8; 16],
            purpose: WordsPurpose::Enrol,
            owner: a.pk,
            kind: ExchangeKind::Ecdh,
            point: vec![2; 33],
        },
        Packet::WordsPending,
        Packet::WordsKeyAsk {
            purpose: WordsPurpose::Enrol,
            owner: a.pk,
            salt: vec![7; 16],
        },
        Packet::WordsKey {
            n: vec![9; 256],
            attestation: vec![4; 40],
        },
        Packet::WordsAnswer {
            kind: ExchangeKind::Ecdh,
            answer: vec![7; 32],
            stored: None,
        },
        Packet::WordsAnswer {
            kind: ExchangeKind::Rsa,
            answer: vec![7; 256],
            stored: Some(WordsShareCopy {
                salt: [1; 16],
                index: 2,
                masked: [9; 32],
                needed: 3,
                kind: ExchangeKind::Rsa,
                recovery_key: a.pk,
                cert: None,
            }),
        },
        Packet::WordsStore(WordsShareCopy {
            salt: [1; 16],
            index: 3,
            masked: [5; 32],
            needed: 3,
            kind: ExchangeKind::Ecdh,
            recovery_key: a.pk,
            cert: None,
        }),
        Packet::WordsHoldAsk { salt: None },
        Packet::WordsHoldAnswer {
            owner: a.pk,
            kind: ExchangeKind::Ecdh,
            salt: [4; 16],
            needed: 3,
            recovery_key: a.pk,
            cert: None,
            older: Some(firl_protocol::records::OlderSetup {
                salt: [6; 16],
                needed: 3,
                kind: ExchangeKind::Rsa,
                recovery_key: a.pk,
                cert: None,
            }),
        },
        Packet::MailboxDeposit {
            deposit: vec![7; 1024],
        },
        Packet::MailboxPass {
            holder: a.pk,
            deposit: vec![7; 1024],
        },
        Packet::MailboxPassed {
            deposit: [4; 32],
            receipt: Some((1_000, [6; 32])),
        },
        Packet::MailboxFetch { slot: a.pk },
        Packet::MailboxBlobs(vec![MailboxBlob {
            id: 3,
            sealed: vec![8; 4096],
        }]),
        Packet::MailboxAck {
            slot: a.pk,
            ids: vec![3],
        },
        Packet::MailboxKept {
            held_until: 1_000,
            proof: [6; 32],
        },
    ];
    for p in packets {
        let frame = to_frame(&PacketFrame::new(p.clone()));
        assert_eq!(frame[1], RecordKind::Packet as u8);
        let back: PacketFrame = from_frame(&frame).unwrap();
        assert_eq!(format!("{:?}", back.packet), format!("{p:?}"));
        assert_eq!(to_frame(&back), frame, "canonical");
    }
}

#[test]
fn a_packet_from_a_newer_app_is_refused_before_parsing() {
    let mut frame = to_frame(&PacketFrame::new(Packet::Ack));
    frame[0] = ProtocolVersion::CURRENT.0 as u8 + 1;
    assert!(matches!(
        from_frame::<PacketFrame>(&frame),
        Err(FrameError::Version(VersionError::TooNew(_)))
    ));
}

#[test]
fn a_packet_frame_is_not_another_record() {
    let frame = to_frame(&PacketFrame::new(Packet::Ack));
    assert!(matches!(
        from_frame::<EndpointCert>(&frame),
        Err(FrameError::WrongKind { .. })
    ));
    assert_eq!(PacketFrame::KIND as u8, 16);
    assert_eq!(EndpointCert::KIND as u8, 15);
}

#[test]
fn mailbox_blobs_debug_never_shows_the_sealed_bytes() {
    let blob = MailboxBlob {
        id: 9,
        sealed: vec![0xAB; 1024],
    };
    let shown = format!("{blob:?} {:?}", Packet::MailboxBlobs(vec![blob.clone()]));
    assert_eq!(shown, "MailboxBlob(9, 1024 bytes) MailboxBlobs(1 blobs)");
}
