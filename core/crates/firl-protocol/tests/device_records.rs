//! Encryption-key records and pairwise messages (roadmap 1.6, ADR 0024).

mod common;

use common::Key;
use firl_protocol::records::*;
use firl_protocol::{
    decode_canonical, encode, from_frame, to_frame, ProtocolVersion, Record, VersionError,
};
use firl_types::PublicKey;

fn device_keys(k: &Key, signer: &Key) -> DeviceKeys {
    DeviceKeys::sign(k.pk, [1; 32], [2; 32], 10, signer.signer()).unwrap()
}

#[test]
fn device_keys_valid_and_round_trip() {
    let a = Key::new(1);
    let d = device_keys(&a, &a);
    d.verify().unwrap();
    let back: DeviceKeys = from_frame(&to_frame(&d)).unwrap();
    assert_eq!(back, d);
}

#[test]
fn device_keys_forged_or_swapped_are_rejected() {
    let (a, eve) = (Key::new(1), Key::new(9));
    // Eve publishes her encryption keys under Alice's identity.
    assert_eq!(
        device_keys(&a, &eve).verify(),
        Err(RecordError::BadSignature)
    );
    // Swapping in Eve's Curve25519 key after signing breaks it.
    let mut d = device_keys(&a, &a);
    d.curve25519 = [9; 32];
    assert_eq!(d.verify(), Err(RecordError::BadSignature));
    let mut d = device_keys(&a, &a);
    d.prekey = [9; 32];
    assert_eq!(d.verify(), Err(RecordError::BadSignature));
}

#[test]
fn device_keys_from_a_newer_app_are_rejected() {
    let a = Key::new(1);
    let mut d = device_keys(&a, &a);
    d.version = ProtocolVersion(ProtocolVersion::CURRENT.0 + 1);
    d.sig = a.signer()(&d.signing_bytes()).unwrap();
    assert!(matches!(
        d.verify(),
        Err(RecordError::Version(VersionError::TooNew(_)))
    ));
}

#[test]
fn direct_round_trips_and_isnt_another_kind() {
    let (a, b) = (Key::new(1), Key::new(2));
    let d = Direct {
        version: ProtocolVersion::CURRENT,
        from: a.pk,
        to: b.pk,
        prekey: true,
        ciphertext: vec![1, 2, 3],
    };
    let frame = to_frame(&d);
    assert_eq!(from_frame::<Direct>(&frame).unwrap(), d);
    assert!(from_frame::<DeviceKeys>(&frame).is_err());
    assert_eq!(Direct::KIND as u8, 14);
    assert_eq!(DeviceKeys::KIND as u8, 13);
}

#[test]
fn direct_plain_decodes_canonically() {
    let g = GroupId([5; 32]);
    let p = DirectPlain {
        version: ProtocolVersion::CURRENT,
        body: DirectBody::GroupKey {
            group: g,
            session_key: vec![7; 40],
        },
    };
    let bytes = encode(&p);
    assert_eq!(decode_canonical::<DirectPlain>(&bytes).unwrap(), p);
    let mut long = bytes.clone();
    long.push(0);
    assert!(decode_canonical::<DirectPlain>(&long).is_err());
}

#[test]
fn session_keys_are_never_printed() {
    let body = DirectBody::GroupKey {
        group: GroupId([5; 32]),
        session_key: vec![0xab; 40],
    };
    let shown = format!("{body:?}");
    assert!(!shown.contains("171") && !shown.contains("ab"), "{shown}");
}

#[test]
fn sync_replies_round_trip_and_are_never_printed() {
    let p = DirectPlain {
        version: ProtocolVersion::CURRENT,
        body: DirectBody::Sync {
            group: GroupId([5; 32]),
            payload: vec![0xab; 12],
        },
    };
    let bytes = encode(&p);
    assert_eq!(decode_canonical::<DirectPlain>(&bytes).unwrap(), p);
    let shown = format!("{:?}", p.body);
    assert!(
        shown.contains("12 bytes") && !shown.contains("171"),
        "{shown}"
    );
}

/// ADR 0043: the relay notes round-trip in one canonical form, and adding
/// them changed no older body's bytes.
#[test]
fn relay_notes_round_trip_and_older_bodies_keep_their_bytes() {
    let a = Key::new(1);
    let list = MailboxList {
        revision: 3,
        key: [8; 32],
        holders: vec![Holder {
            id: a.pk,
            key: [9; 32],
        }],
    };
    for note in [
        RelayNote::Ask,
        RelayNote::Answer { key: None },
        RelayNote::Answer { key: Some([7; 32]) },
        RelayNote::Stop,
        RelayNote::Mailbox(list),
    ] {
        let p = DirectPlain {
            version: ProtocolVersion::CURRENT,
            body: DirectBody::Relay(note),
        };
        let bytes = encode(&p);
        assert_eq!(bytes[1], 3, "the fourth body");
        assert_eq!(decode_canonical::<DirectPlain>(&bytes).unwrap(), p);
    }
    let hello = encode(&DirectPlain {
        version: ProtocolVersion::CURRENT,
        body: DirectBody::Hello,
    });
    assert_eq!(hello, [ProtocolVersion::CURRENT.0 as u8, 0]);
}

#[test]
fn a_mailbox_list_names_few_holders_once_each_and_never_its_owner() {
    let keys: Vec<PublicKey> = (1..=5).map(|i| Key::new(i).pk).collect();
    let list = |ids: &[PublicKey]| MailboxList {
        revision: 1,
        key: [0; 32],
        holders: ids
            .iter()
            .map(|id| Holder {
                id: *id,
                key: [1; 32],
            })
            .collect(),
    };
    let owner = keys[0];
    assert!(list(&[]).is_valid(owner));
    assert!(list(&keys[1..4]).is_valid(owner));
    assert!(!list(&keys[1..5]).is_valid(owner), "too many");
    assert!(!list(&[keys[1], keys[1]]).is_valid(owner), "twice");
    assert!(!list(&[keys[1], owner]).is_valid(owner), "the owner");
}
