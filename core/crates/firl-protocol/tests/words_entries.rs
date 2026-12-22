//! The entries that a group's words path adds (ADR 0069, K220) are signed
//! envelopes that round-trip as frames, and they name the move they apply or
//! sight by its author and message number.

mod common;

use common::Key;
use firl_protocol::records::{Body, EntryRef, Envelope, GroupId, KeyChange};
use firl_protocol::{from_frame, to_frame};
use std::collections::BTreeMap;

fn entry(author: &Key, group: GroupId, seq: u64, body: KeyChange) -> Envelope {
    Envelope::sign(
        author.pk,
        group,
        seq,
        BTreeMap::new(),
        100 + seq,
        Body::KeyChange(body),
        |b| Ok::<_, std::convert::Infallible>(author.sign(b).unwrap()),
    )
    .unwrap()
}

#[test]
fn words_sighting_and_apply_round_trip_and_name_the_move() {
    let (a, b) = (Key::new(1), Key::new(2));
    let g = GroupId::derive(a.pk, &[7; 16], "Group");
    let of = EntryRef {
        author: b.pk,
        seq: 1,
    };
    for body in [KeyChange::WordsSeen(of), KeyChange::WordsApply(of)] {
        let env = entry(&b, g, 2, body.clone());
        assert!(env.verify_sig());
        let frame = to_frame(&env);
        let back: Envelope = from_frame(&frame).unwrap();
        assert_eq!(to_frame(&back), frame);
        match &back.body {
            Body::KeyChange(k) => assert_eq!(k, &body),
            other => panic!("not a key change: {other:?}"),
        }
    }
}
