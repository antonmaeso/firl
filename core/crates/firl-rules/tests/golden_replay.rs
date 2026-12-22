//! Golden replay (ADR 0069, protocol 3 must not change versions 1 and 2): a
//! fixed log of creates, adds, removals, Friends and RecoveryKey moves, and
//! rejected entries, stored as frames in `golden/v2_log.txt`. Replaying it must
//! give the state recorded in `golden/v2_state.txt`. The fixtures were made on
//! `main` (protocol 2); a branch must reproduce them exactly.
//!
//! To regenerate on main: `FIRL_GOLDEN_WRITE=1 cargo test -p firl-rules --test golden_replay`.

mod common;

use common::{create_with_recovery, met, msg, recovery_cert, rotation, Key};
use firl_protocol::records::{Authority, Body, Envelope, RemovalVote, SOCIAL_RECOVERY_DELAY_SECS};
use firl_protocol::{from_frame, to_frame};
use firl_rules::Group;
use std::fmt::Write;

const LOG: &str = "tests/golden/v2_log.txt";
const STATE: &str = "tests/golden/v2_state.txt";
const DAY2: u64 = SOCIAL_RECOVERY_DELAY_SECS;

/// The fixed scenario. Keys are seeded, so every run builds the same keys.
fn scenario() -> Vec<Envelope> {
    let (a, b, c, d) = (Key::new(1), Key::new(2), Key::new(3), Key::new(4));
    let (r_a, r_b) = (Key::new(10), Key::new(20));
    let friends: Vec<Key> = (11..16).map(Key::new).collect();
    let fr: Vec<&Key> = friends.iter().collect();
    let cert_a = recovery_cert(&a, Some(&r_a), &fr);
    let cert_b = recovery_cert(&b, Some(&r_b), &[]);
    let (g, create) = create_with_recovery(&a, &[&a, &b, &c], vec![cert_a, cert_b]);

    let a2 = Key::new(30);
    let b2 = Key::new(31);
    let stranger = Key::new(40);

    let mut out = vec![create];
    // a adds d, with MetCerts to every current member.
    out.push(msg(
        &a,
        g,
        2,
        &[],
        200,
        Body::Add {
            member: d.pk,
            certs: vec![met(&d, &a, 150), met(&d, &b, 150), met(&d, &c, 150)],
            guardians: vec![],
            approvals: vec![],
            recovery: vec![],
            moves: vec![],
        },
    ));
    // a and b vote d out (two of the three others): a removal.
    out.push(msg(
        &a,
        g,
        3,
        &[],
        300,
        Body::Vote(RemovalVote::sign(g, a.pk, d.pk, 300, a.signer()).unwrap()),
    ));
    out.push(msg(
        &b,
        g,
        1,
        &[(&a, 3)],
        310,
        Body::Vote(RemovalVote::sign(g, b.pk, d.pk, 310, b.signer()).unwrap()),
    ));
    // A stranger's vote: refused.
    out.push(msg(
        &stranger,
        g,
        1,
        &[(&a, 3)],
        320,
        Body::Vote(RemovalVote::sign(g, stranger.pk, d.pk, 320, stranger.signer()).unwrap()),
    ));
    // a moves to a2 with three of its five friends (Friends, after 48 hours).
    let friends_move = rotation(
        &a,
        &a2,
        400,
        Authority::Friends(vec![friends[0].pk, friends[1].pk, friends[2].pk]),
        &[&friends[0], &friends[1], &friends[2]],
        None,
    );
    // Posted by c after 48 hours, so the move's sent_at is not early.
    out.push(msg(
        &c,
        g,
        1,
        &[(&a, 3), (&b, 1)],
        400 + DAY2,
        Body::KeyChange(friends_move),
    ));
    // b moves to b2 with its recovery key (RecoveryKey, immediate).
    let recovery_move = rotation(
        &b,
        &b2,
        400 + DAY2 + 10,
        Authority::RecoveryKey(r_b.pk),
        &[&r_b],
        None,
    );
    out.push(msg(
        &c,
        g,
        2,
        &[(&a, 3), (&b, 1)],
        400 + DAY2 + 10,
        Body::KeyChange(recovery_move),
    ));
    out
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

/// Replays `envs` in order and describes the result: each insert's answer,
/// each entry's outcome, the group's name, and every key's standing.
fn replay(envs: &[Envelope]) -> String {
    let mut out = String::new();
    let mut group = Group::new(envs[0].group);
    for (i, e) in envs.iter().enumerate() {
        let r = group.insert(e.clone());
        writeln!(out, "insert {i}: {r:?}").unwrap();
    }
    writeln!(out, "name: {:?}", group.name()).unwrap();
    for (i, e) in envs.iter().enumerate() {
        writeln!(out, "outcome {i}: {:?}", group.outcome(e.author, e.seq)).unwrap();
    }
    for seed in [1u8, 2, 3, 4, 30, 31, 40] {
        let k = Key::new(seed);
        writeln!(out, "status {seed}: {:?}", group.status(k.pk)).unwrap();
    }
    out
}

#[test]
fn v2_log_replays_to_the_recorded_state() {
    let writing = std::env::var_os("FIRL_GOLDEN_WRITE").is_some();
    if writing {
        let log: String = scenario()
            .iter()
            .map(|e| hex(&to_frame(e)) + "\n")
            .collect();
        std::fs::write(LOG, log).unwrap();
    }
    let log = std::fs::read_to_string(LOG).unwrap();
    let envs: Vec<Envelope> = log
        .lines()
        .map(|l| from_frame(&unhex(l)).unwrap())
        .collect();
    let state = replay(&envs);
    if writing {
        std::fs::write(STATE, &state).unwrap();
    }
    assert_eq!(state, std::fs::read_to_string(STATE).unwrap());
}
