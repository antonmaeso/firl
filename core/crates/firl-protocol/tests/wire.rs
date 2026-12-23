//! Wire-format tests: frames round-trip, every malformed / non-canonical /
//! unsupported-version input is refused with the right error, and the signed
//! bytes are pinned.

use firl_protocol::*;
use proptest::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A stand-in record with the shapes real records use.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Note {
    version: ProtocolVersion,
    n: u64,
    text: String,
    tags: BTreeMap<u8, bool>,
    maybe: Option<[u8; 4]>,
}

impl Record for Note {
    const KIND: RecordKind = RecordKind::Message;
    fn version(&self) -> ProtocolVersion {
        self.version
    }
}

/// Same layout, another kind.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Other(ProtocolVersion);

impl Record for Other {
    const KIND: RecordKind = RecordKind::Approval;
    fn version(&self) -> ProtocolVersion {
        self.0
    }
}

/// A version-1 note: the byte layouts below are pinned at version 1, which
/// is still read (`OLDEST_SUPPORTED`); version 2 is pinned on its own.
/// Version 3 (ADR 0069) only changes the number in the header.
fn note() -> Note {
    Note {
        version: ProtocolVersion(1),
        n: 300,
        text: "hi".into(),
        tags: [(1, true), (2, false)].into(),
        maybe: None,
    }
}

/// A frame for `note()` with a different header version.
fn with_version(v: u16) -> Vec<u8> {
    let mut n = note();
    n.version = ProtocolVersion(v);
    to_frame(&n)
}

#[test]
fn frame_round_trips() {
    let n = note();
    assert_eq!(from_frame::<Note>(&to_frame(&n)), Ok(n));
}

#[test]
fn frame_layout_is_pinned() {
    // version 1 (varint) ‖ kind 4 ‖ version 1 ‖ n=300 (varint ac 02) ‖ "hi" ‖
    // 2 tags ‖ (1,true) (2,false) ‖ None
    let expected = [1, 4, 1, 0xac, 0x02, 2, b'h', b'i', 2, 1, 1, 2, 0, 0];
    assert_eq!(to_frame(&note()), expected);
    assert_eq!(
        read_header(&expected),
        Ok(Header {
            version: ProtocolVersion(1),
            kind: 4
        })
    );
}

#[test]
fn version_2_frame_layout_is_pinned() {
    // Only the two version bytes differ from version 1 (ADR 0063).
    let mut n = note();
    n.version = ProtocolVersion(2);
    let expected = [2, 4, 2, 0xac, 0x02, 2, b'h', b'i', 2, 1, 1, 2, 0, 0];
    assert_eq!(to_frame(&n), expected);
    assert_eq!(from_frame::<Note>(&expected), Ok(n));
    assert_eq!(ProtocolVersion::CURRENT, ProtocolVersion(4));
}

#[test]
fn record_kinds_are_fixed() {
    assert_eq!(RecordKind::MetCert as u8, 1);
    assert_eq!(RecordKind::GuardianCert as u8, 2);
    assert_eq!(RecordKind::Approval as u8, 3);
    assert_eq!(RecordKind::Message as u8, 4);
    assert_eq!(RecordKind::KeyRotation as u8, 5);
    assert_eq!(RecordKind::KeyRevocation as u8, 6);
    assert_eq!(RecordKind::ContactRevocation as u8, 7);
    assert_eq!(RecordKind::ApprovalRevocation as u8, 8);
    assert_eq!(RecordKind::GuardianshipEnd as u8, 9);
    assert_eq!(RecordKind::RemovalVote as u8, 10);
    for k in RecordKind::ALL {
        assert_eq!(RecordKind::from_byte(k as u8), Some(k));
    }
    assert_eq!(RecordKind::from_byte(0), None);
}

#[test]
fn newer_version_is_refused_before_reading_the_record() {
    // A newer app may have changed the record layout completely, so the body
    // here is garbage: the version check must come first.
    let mut frame = encode(&(ProtocolVersion::CURRENT.0 + 1));
    frame.extend([77, 0xff, 0xff, 0xff]);
    assert_eq!(
        from_frame::<Note>(&frame),
        Err(FrameError::Version(VersionError::TooNew(ProtocolVersion(
            ProtocolVersion::CURRENT.0 + 1
        ))))
    );
    // The header is still readable, so the app can say "Sam has a newer app".
    assert_eq!(
        read_header(&frame).unwrap().version,
        ProtocolVersion(ProtocolVersion::CURRENT.0 + 1)
    );
}

#[test]
fn older_than_supported_is_refused() {
    let old = ProtocolVersion::OLDEST_SUPPORTED.0 - 1;
    assert_eq!(
        from_frame::<Note>(&with_version(old)),
        Err(FrameError::Version(VersionError::TooOld(ProtocolVersion(
            old
        ))))
    );
}

#[test]
fn every_supported_version_is_accepted() {
    for v in ProtocolVersion::OLDEST_SUPPORTED.0..=ProtocolVersion::CURRENT.0 {
        assert!(from_frame::<Note>(&with_version(v)).is_ok(), "v{v}");
    }
}

#[test]
fn unknown_kind_is_refused() {
    for kind in [0u8, 99] {
        let mut frame = to_frame(&note());
        frame[1] = kind;
        assert_eq!(
            from_frame::<Note>(&frame),
            Err(FrameError::UnknownKind(kind))
        );
    }
}

#[test]
fn wrong_kind_is_refused() {
    let frame = to_frame(&Other(ProtocolVersion::CURRENT));
    assert_eq!(
        from_frame::<Note>(&frame),
        Err(FrameError::WrongKind {
            expected: RecordKind::Message,
            got: RecordKind::Approval
        })
    );
}

#[test]
fn header_and_record_must_agree_on_version() {
    let mut frame = to_frame(&note());
    frame[2] = 0; // the record's own version field
    assert_eq!(
        from_frame::<Note>(&frame),
        Err(FrameError::VersionMismatch {
            frame: ProtocolVersion(1),
            record: ProtocolVersion(0)
        })
    );
}

#[test]
fn trailing_bytes_are_refused() {
    let mut frame = to_frame(&note());
    frame.push(0);
    assert_eq!(from_frame::<Note>(&frame), Err(FrameError::NonCanonical));
}

#[test]
fn over_long_numbers_are_refused() {
    // Header version 1 written as two bytes (0x81 0x00) instead of one.
    let mut frame = vec![0x81, 0x00];
    frame.extend(&to_frame(&note())[1..]);
    assert_eq!(read_header(&frame).unwrap().version, ProtocolVersion(1));
    assert_eq!(from_frame::<Note>(&frame), Err(FrameError::NonCanonical));

    // n = 300 written as three bytes (ac 82 00) instead of two (ac 02).
    let good = to_frame(&note());
    let mut padded = good[..3].to_vec();
    padded.extend([0xac, 0x82, 0x00]);
    padded.extend(&good[5..]);
    assert_eq!(from_frame::<Note>(&padded), Err(FrameError::NonCanonical));
}

#[test]
fn unsorted_map_is_refused() {
    let good = to_frame(&note());
    // Swap the two map entries: (2,false) (1,true).
    let mut swapped = good.clone();
    swapped[9..13].copy_from_slice(&[2, 0, 1, 1]);
    assert_eq!(from_frame::<Note>(&swapped), Err(FrameError::NonCanonical));
}

#[test]
fn truncated_frames_are_malformed() {
    let frame = to_frame(&note());
    for len in 0..frame.len() {
        assert_eq!(
            from_frame::<Note>(&frame[..len]),
            Err(FrameError::Malformed),
            "length {len}"
        );
    }
}

#[test]
fn decode_canonical_refuses_trailing_and_garbage() {
    let bytes = encode(&note());
    assert_eq!(decode_canonical::<Note>(&bytes), Ok(note()));
    let mut extra = bytes.clone();
    extra.push(1);
    assert_eq!(
        decode_canonical::<Note>(&extra),
        Err(FrameError::NonCanonical)
    );
    assert_eq!(decode_canonical::<Note>(&[]), Err(FrameError::Malformed));
}

#[test]
fn signing_bytes_are_pinned() {
    // ("firl/msg", v1, 5u64)
    let mut expected = vec![8];
    expected.extend(b"firl/msg");
    expected.extend([1, 5]);
    assert_eq!(
        signing_bytes(Domain::Message, ProtocolVersion(1), &5u64),
        expected
    );
}

#[test]
fn signing_bytes_separate_domains_and_versions() {
    let labels: std::collections::BTreeSet<_> = Domain::ALL.iter().map(|d| d.label()).collect();
    assert_eq!(labels.len(), Domain::ALL.len(), "labels are unique");
    for a in Domain::ALL {
        for b in Domain::ALL {
            if a != b {
                assert_ne!(
                    signing_bytes(a, ProtocolVersion::CURRENT, &note()),
                    signing_bytes(b, ProtocolVersion::CURRENT, &note())
                );
            }
        }
    }
    assert_ne!(
        signing_bytes(Domain::Message, ProtocolVersion(1), &note()),
        signing_bytes(Domain::Message, ProtocolVersion(2), &note())
    );
}

#[test]
fn errors_display() {
    let errs = [
        FrameError::Malformed,
        FrameError::NonCanonical,
        FrameError::Version(VersionError::TooNew(ProtocolVersion(2))),
        FrameError::UnknownKind(9),
        FrameError::WrongKind {
            expected: RecordKind::Message,
            got: RecordKind::MetCert,
        },
        FrameError::VersionMismatch {
            frame: ProtocolVersion(1),
            record: ProtocolVersion(2),
        },
    ];
    for e in errs {
        assert!(!e.to_string().is_empty());
    }
}

fn any_note() -> impl Strategy<Value = Note> {
    (
        any::<u64>(),
        ".{0,40}",
        proptest::collection::btree_map(any::<u8>(), any::<bool>(), 0..8),
        any::<Option<[u8; 4]>>(),
    )
        .prop_map(|(n, text, tags, maybe)| Note {
            version: ProtocolVersion::CURRENT,
            n,
            text,
            tags,
            maybe,
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn any_record_round_trips(n in any_note()) {
        prop_assert_eq!(from_frame::<Note>(&to_frame(&n)), Ok(n));
    }

    /// Whatever is accepted is exactly the canonical frame of what was
    /// decoded: no record has two accepted encodings.
    #[test]
    fn accepted_bytes_are_canonical(bytes in proptest::collection::vec(any::<u8>(), 0..64)) {
        if let Ok(n) = from_frame::<Note>(&bytes) {
            prop_assert_eq!(to_frame(&n), bytes);
        }
    }

    #[test]
    fn mutated_frames_never_panic_and_stay_canonical(n in any_note(), i in any::<usize>(), b in any::<u8>()) {
        let mut frame = to_frame(&n);
        let i = i % frame.len();
        frame[i] = b;
        if let Ok(m) = from_frame::<Note>(&frame) {
            prop_assert_eq!(to_frame(&m), frame);
        }
    }
}
