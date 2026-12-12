//! Incremental application (ADR 0026): a message that had seen everything
//! stored is applied on top of the state instead of replaying the whole log,
//! and the state is always the one a full replay gives. Random histories are
//! checked against a full replay after every insert in `convergence.rs`.

mod common;

use common::{chat, create, guardian, met, msg, Key};
use firl_protocol::records::{
    Body, ContactRevocation, Envelope, GroupId, GroupRevocation, RemovalVote,
};
use firl_rules::{Group, Outcome, Reject, Status};
use std::time::Instant;

/// a, b and c found a group; then `n` chat messages, alternating authors,
/// each written having seen everything before it.
fn conversation(n: usize) -> (Vec<Key>, GroupId, Vec<Envelope>) {
    let keys: Vec<Key> = (1..=3).map(Key::new).collect();
    let (g, c) = create(&keys[0], &[&keys[0], &keys[1], &keys[2]], "Chat");
    let mut msgs = vec![c];
    let mut last = [1u64, 0, 0];
    for i in 0..n {
        let who = i % 3;
        last[who] += 1;
        let deps: Vec<(&Key, u64)> = (0..3)
            .filter(|o| *o != who && last[*o] > 0)
            .map(|o| (&keys[o], last[o]))
            .collect();
        msgs.push(msg(
            &keys[who],
            g,
            last[who],
            &deps,
            10 + i as u64,
            chat(&format!("m{i}")),
        ));
    }
    (keys, g, msgs)
}

fn checked_insert(group: &mut Group, env: Envelope) -> Result<(), Reject> {
    let r = group.insert(env);
    assert!(
        group.matches_full_replay(),
        "incremental state != full replay"
    );
    r
}

#[test]
fn messages_that_saw_everything_never_replay_the_log() {
    let (_, g, msgs) = conversation(200);
    let mut group = Group::new(g);
    for m in msgs {
        group.insert(m).unwrap();
    }
    assert_eq!(group.full_replays(), 0);
    assert_eq!(group.chats().len(), 200);
    assert!(group.matches_full_replay());
}

#[test]
fn a_message_that_missed_one_replays_the_log_with_the_same_result() {
    let (k, g, msgs) = conversation(0);
    let (a, b, c) = (&k[0], &k[1], &k[2]);
    let mut group = Group::new(g);
    checked_insert(&mut group, msgs[0].clone()).unwrap();
    // b and c write at the same time, each having seen only the Create.
    checked_insert(&mut group, msg(b, g, 1, &[(a, 1)], 2, chat("b"))).unwrap();
    assert_eq!(group.full_replays(), 0);
    checked_insert(&mut group, msg(c, g, 1, &[(a, 1)], 2, chat("c"))).unwrap();
    assert_eq!(group.full_replays(), 1);
    // Back in order: a has seen both.
    checked_insert(&mut group, msg(a, g, 2, &[(b, 1), (c, 1)], 3, chat("a"))).unwrap();
    assert_eq!(group.full_replays(), 1);
    assert_eq!(group.chats().len(), 3);
}

#[test]
fn messages_released_from_waiting_are_applied_in_turn() {
    let (_, g, msgs) = conversation(30);
    let mut group = Group::new(g);
    // Everything after the Create arrives first and waits.
    for m in msgs.iter().skip(1).rev() {
        checked_insert(&mut group, m.clone()).unwrap();
    }
    assert_eq!(group.pending_count(), 30);
    checked_insert(&mut group, msgs[0].clone()).unwrap();
    assert_eq!(group.pending_count(), 0);
    assert_eq!(group.chats().len(), 30);
    assert_eq!(group.full_replays(), 0);
}

#[test]
fn a_guardian_link_replays_the_log() {
    let (k, g, msgs) = conversation(3);
    let (a, b, c) = (&k[0], &k[1], &k[2]);
    let d = Key::new(4);
    let mut group = Group::new(g);
    for m in msgs {
        checked_insert(&mut group, m).unwrap();
    }
    assert_eq!(group.full_replays(), 0);
    // Guardian links count wherever they are in the log, so earlier
    // messages could be judged differently: this one is never appended.
    let add = Body::Add {
        member: d.pk,
        certs: vec![met(a, &d, 1), met(b, &d, 1), met(c, &d, 1)],
        guardians: vec![guardian(a, &d)],
        approvals: vec![],
        recovery: vec![],
        moves: Vec::new(),
    };
    let _ = checked_insert(&mut group, msg(a, g, 3, &[(b, 1), (c, 1)], 20, add));
    assert_eq!(group.full_replays(), 1);
}

#[test]
fn an_unfriend_that_saw_everything_takes_effect_incrementally() {
    let (k, g, msgs) = conversation(3);
    let (a, b, c) = (&k[0], &k[1], &k[2]);
    let mut group = Group::new(g);
    for m in msgs {
        checked_insert(&mut group, m).unwrap();
    }
    let unfriend = Body::Revoke(GroupRevocation::Contact(
        ContactRevocation::sign(b.pk, c.pk, 20, b.signer()).unwrap(),
    ));
    checked_insert(&mut group, msg(b, g, 2, &[(a, 2), (c, 1)], 20, unfriend)).unwrap();
    assert_eq!(group.status(b.pk), Some(Status::Left));
    // b's next message, having seen its own unfriend, is void.
    let late = msg(b, g, 3, &[(a, 2), (c, 1)], 21, chat("still here?"));
    assert!(matches!(
        checked_insert(&mut group, late),
        Err(Reject::Removed { .. })
    ));
    assert_eq!(group.full_replays(), 0);
}

#[test]
fn a_removal_vote_that_saw_everything_cuts_off_incrementally() {
    let (k, g, msgs) = conversation(3);
    let (a, b, c) = (&k[0], &k[1], &k[2]);
    let mut group = Group::new(g);
    for m in msgs {
        checked_insert(&mut group, m).unwrap();
    }
    let vote =
        |by: &Key, at| Body::Vote(RemovalVote::sign(g, by.pk, c.pk, at, by.signer()).unwrap());
    checked_insert(&mut group, msg(a, g, 3, &[(b, 1), (c, 1)], 20, vote(a, 20))).unwrap();
    checked_insert(&mut group, msg(b, g, 2, &[(a, 3), (c, 1)], 21, vote(b, 21))).unwrap();
    assert_eq!(group.status(c.pk), Some(Status::Removed));
    assert_eq!(group.full_replays(), 0);
    // c's racing message (it hadn't seen the votes) arrives late: replayed,
    // and cut off.
    let racing = msg(c, g, 2, &[(a, 2), (b, 1)], 22, chat("racing"));
    assert!(matches!(
        checked_insert(&mut group, racing),
        Err(Reject::Removed { .. })
    ));
    assert_eq!(group.full_replays(), 1);
    assert!(matches!(group.outcome(c.pk, 2), Some(Outcome::Void(_))));
}

/// Not a pass/fail test: compares building a group message by message with
/// a full replay on every insert (the old behaviour). Run with
/// `cargo test --release -p firl-rules --test incremental -- --ignored --nocapture`.
#[test]
#[ignore = "benchmark"]
fn bench_incremental_vs_full_replay() {
    for n in [250, 500, 1000, 2000] {
        let (_, g, msgs) = conversation(n);
        let start = Instant::now();
        let mut group = Group::new(g);
        for m in &msgs {
            group.insert(m.clone()).unwrap();
        }
        let incremental = start.elapsed();
        let start = Instant::now();
        let mut group = Group::new(g);
        for m in &msgs {
            group.insert(m.clone()).unwrap();
            group.replay_from_scratch();
        }
        let full = start.elapsed();
        println!("{n:>5} messages: incremental {incremental:>10.2?}, full replay each insert {full:>10.2?}");
    }
}
