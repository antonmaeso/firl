//! Words-and-friends recovery (ADR 0069), owner and friends in the simulator:
//! setup, enrolment one friend at a time, the secret erased at five.

mod amigos_world;

use amigos_world::*;
use firl_crypto::words_protocol::friend_answer;
use firl_node::directory;
use firl_node::NodeError;
use firl_ports::{Directory, Slot};
use firl_protocol::records::{Authority, KeyRotation};
use firl_types::PublicKey;
use p256::Scalar;

/// The owner's chip HMAC, a stand-in for the Keystore key in tests.
fn owner_chip(input: &[u8]) -> [u8; 32] {
    firl_crypto::hash(&[b"test owner chip", input])
}

/// The phone that recovers in the tests: a new phone, with no contacts, that
/// meets the friends by touch (phone 0 is the owner, 1..=5 are friends).
const RECOVERING: usize = 6;

/// Friend `i`'s chip: its agreement key, a fixed scalar per friend in tests.
fn friend_chip(i: usize) -> impl Fn(&[u8]) -> Result<[u8; 32], NodeError> {
    move |point: &[u8]| {
        friend_answer(&Scalar::from(100 + i as u64), point)
            .map_err(|_| NodeError::Recovery("bad point"))
    }
}

#[test]
fn friends_enrol_one_at_a_time_and_the_secret_is_erased_at_five() {
    let mut sim = Sim::new();
    for _ in 0..6 {
        sim.phone();
    }
    for i in 1..=5 {
        sim.meet(0, i);
    }
    let now = sim.now();
    let words = sim.d(0).words_setup(5, 6, now, &owner_chip).unwrap();
    assert_eq!(words.len(), 6);
    assert_eq!(sim.d(0).node().words_progress().unwrap().enrolled, 0);

    for i in 1..=5 {
        sim.d(0)
            .words_enrol_start(
                sim.id(i),
                &words,
                firl_protocol::records::ExchangeKind::Ecdh,
                &owner_chip,
            )
            .unwrap();
        // The friend's person unlocks; the owner asks until it has the answer.
        let mut tries = 0;
        loop {
            tries += 1;
            assert!(tries < 10, "enrolment of friend {i} stalls");
            sim.d(i).words_serve(&friend_chip(i)).unwrap();
            if block_on(sim.d(0).words_enrol_step()).unwrap() == firl_node::words::EnrolStep::Stored
            {
                break;
            }
        }
        assert!(sim.d(i).node().words_holds(&sim.id(0)));
        let p = sim.d(0).node().words_progress().unwrap();
        assert_eq!(p.enrolled, i);
    }
    let p = sim.d(0).node().words_progress().unwrap();
    assert!(p.finished, "five chosen and enrolled ends enrolment");
    assert_eq!((p.chosen, p.needed, p.words), (5, 3, 6));
}

#[test]
fn wrong_words_do_not_open_the_setup() {
    let mut sim = Sim::new();
    for _ in 0..3 {
        sim.phone();
    }
    sim.meet(0, 1);
    let now = sim.now();
    let right = sim.d(0).words_setup(3, 6, now, &owner_chip).unwrap();
    let mut wrong = right.clone();
    wrong[5] = if wrong[5] == "abstract" {
        "absurd"
    } else {
        "abstract"
    }
    .into();
    assert!(sim
        .d(0)
        .words_enrol_start(
            sim.id(1),
            &wrong,
            firl_protocol::records::ExchangeKind::Ecdh,
            &owner_chip
        )
        .is_err());
    // Nothing was started for friend 1, so the right words enrol it.
    sim.d(0)
        .words_enrol_start(
            sim.id(1),
            &right,
            firl_protocol::records::ExchangeKind::Ecdh,
            &owner_chip,
        )
        .unwrap();
}

#[test]
fn only_a_contact_can_be_enrolled() {
    let mut sim = Sim::new();
    for _ in 0..3 {
        sim.phone();
    }
    sim.meet(0, 1);
    let now = sim.now();
    let words = sim.d(0).words_setup(3, 6, now, &owner_chip).unwrap();
    assert!(sim
        .d(0)
        .words_enrol_start(
            sim.id(2),
            &words,
            firl_protocol::records::ExchangeKind::Ecdh,
            &owner_chip
        )
        .is_err());
}

#[test]
fn a_friend_stores_only_a_copy_from_a_contact() {
    let mut sim = Sim::new();
    for _ in 0..3 {
        sim.phone();
    }
    sim.meet(0, 1);
    assert!(!sim.d(2).node().words_holds(&sim.id(0)));
}

/// Enrols five friends under `words` (the setup of the recovery tests).
fn enrol_five(sim: &mut Sim) -> Vec<String> {
    enrol_n(sim, 5)
}

/// Sets up 5 friends and enrols the first `n` of them; enrolment stays open
/// when `n` is less than 5.
fn enrol_n(sim: &mut Sim, n: usize) -> Vec<String> {
    for _ in 0..7 {
        sim.phone();
    }
    for i in 1..=5 {
        sim.meet(0, i);
    }
    let now = sim.now();
    let words = sim.d(0).words_setup(5, 6, now, &owner_chip).unwrap();
    for i in 1..=n {
        sim.d(0)
            .words_enrol_start(
                sim.id(i),
                &words,
                firl_protocol::records::ExchangeKind::Ecdh,
                &owner_chip,
            )
            .unwrap();
        let mut tries = 0;
        loop {
            tries += 1;
            assert!(tries < 10, "enrolment of friend {i} stalls");
            sim.d(i).words_serve(&friend_chip(i)).unwrap();
            if block_on(sim.d(0).words_enrol_step()).unwrap() == firl_node::words::EnrolStep::Stored
            {
                break;
            }
        }
    }
    words
}

/// Meets phones `i` (the new phone) and `j` by touch (ADR 0045), both
/// confirm, and each phone does one round of background work, with no time
/// passing: the words step's five minutes start from the confirmation.
fn meet_now(sim: &Sim, i: usize, j: usize) {
    let now = sim.now();
    let ti = sim.d(i).node().touch_offer(now).unwrap();
    let tj = sim.d(j).node().touch_offer(now).unwrap();
    let vi = block_on(sim.d(i).touched(&tj)).unwrap();
    let vj = block_on(sim.d(j).touched(&ti)).unwrap();
    assert!(vi.is_some() != vj.is_some(), "exactly one dials");
    assert!(block_on(sim.d(i).confirm_meeting()).unwrap().is_none());
    block_on(sim.d(j).confirm_meeting()).unwrap().expect("met");
    for k in 0..sim.phones.len() {
        block_on(sim.d(k).step());
    }
}

/// Asks friends `from..=to` for their shares, each in its own meeting. The
/// friend's person unlocks on every round, inside the meeting.
fn ask_friends(sim: &mut Sim, from: usize, to: usize) -> Result<(), NodeError> {
    for i in from..=to {
        meet_now(sim, RECOVERING, i);
        let mut tries = 0;
        loop {
            tries += 1;
            assert!(tries < 10, "recovery from friend {i} stalls");
            sim.d(i).words_serve(&friend_chip(i)).unwrap();
            let before = sim
                .d(RECOVERING)
                .node()
                .words_recovery_progress()
                .unwrap()
                .found;
            let p = block_on(sim.d(RECOVERING).words_meeting_ask())?;
            if p.found > before {
                break;
            }
        }
        sim.d(RECOVERING).node().words_meeting_end();
    }
    Ok(())
}

/// What friend `friend` answers to a hold ask: the real packet, from its
/// own copy (the help screen is opened for the owner, phone 0).
fn real_hold(sim: &mut Sim, friend: usize) -> firl_protocol::records::Packet {
    let now = sim.now();
    let owner = sim.id(0);
    sim.d(friend).node().words_open_help(owner, now + 3600);
    sim.d(friend).node().words_on_hold_ask(owner, None, now)
}

/// The hold step with friends `from..=to`, each in its own meeting.
fn hold(sim: &mut Sim, from: usize, to: usize) {
    for i in from..=to {
        meet_now(sim, RECOVERING, i);
        block_on(sim.d(RECOVERING).words_meeting_hold()).unwrap();
        sim.d(RECOVERING).node().words_meeting_end();
    }
}

/// Opens the help screen of every friend `from..=to` for the owner (phone 0).
fn open_help(sim: &mut Sim, from: usize, to: usize) {
    let now = sim.now();
    for i in from..=to {
        let owner = sim.id(0);
        sim.d(i).node().words_open_help(owner, now + 3600);
    }
}

#[test]
fn three_of_five_friends_rebuild_the_secret_and_the_check_passes() {
    let mut sim = Sim::new();
    let words = enrol_five(&mut sim);
    open_help(&mut sim, 1, 5);
    sim.d(RECOVERING)
        .node()
        .words_recovery_begin(&words)
        .unwrap();
    hold(&mut sim, 1, 3);
    ask_friends(&mut sim, 1, 3).unwrap();
    assert_eq!(
        sim.d(RECOVERING)
            .node()
            .words_recovery_progress()
            .unwrap()
            .found,
        3,
        "three of five found"
    );
    sim.d(RECOVERING).node().words_recovery_check().unwrap();
    assert!(
        sim.d(RECOVERING).node().words_recovery_progress().is_none(),
        "the recovery is erased once it is checked"
    );
}

#[test]
fn wrong_words_fail_the_check_and_erase_the_recovery() {
    let mut sim = Sim::new();
    let words = enrol_five(&mut sim);
    open_help(&mut sim, 1, 5);
    let mut wrong = words.clone();
    wrong[5] = "abstract".into();
    sim.d(RECOVERING)
        .node()
        .words_recovery_begin(&wrong)
        .unwrap();
    hold(&mut sim, 1, 3);
    ask_friends(&mut sim, 1, 3).unwrap();
    assert!(sim.d(RECOVERING).node().words_recovery_check().is_err());
    assert!(sim.d(RECOVERING).node().words_recovery_progress().is_none());
}

#[test]
fn a_closed_help_screen_gives_no_hold_and_no_share() {
    let mut sim = Sim::new();
    let words = enrol_five(&mut sim);
    // No help screen open on the friend's phone: the meeting's ask is refused.
    sim.d(RECOVERING)
        .node()
        .words_recovery_begin(&words)
        .unwrap();
    meet_now(&sim, RECOVERING, 1);
    assert!(block_on(sim.d(RECOVERING).words_meeting_hold()).is_err());
    sim.d(RECOVERING).node().words_meeting_end();
    open_help(&mut sim, 1, 1);
    hold(&mut sim, 1, 1);
    sim.d(1).node().words_close_help();
    meet_now(&sim, RECOVERING, 1);
    assert!(block_on(sim.d(RECOVERING).words_meeting_ask()).is_err());
    sim.d(RECOVERING).node().words_meeting_end();
    assert_eq!(
        sim.d(RECOVERING)
            .node()
            .words_recovery_progress()
            .unwrap()
            .found,
        0
    );
}

#[test]
fn a_remote_contact_cannot_ask_outside_a_meeting() {
    use firl_protocol::records::Packet;
    let mut sim = Sim::new();
    enrol_five(&mut sim);
    open_help(&mut sim, 1, 1);
    // An ordinary (remote) session: the hold step and a blinded ask are refused.
    let now = sim.now();
    let owner = sim.id(0);
    let (answer, _) = sim
        .d(1)
        .node()
        .handle(
            sim.id(0),
            Packet::WordsHoldAsk { salt: None },
            now,
            &mut Vec::new(),
        )
        .unwrap();
    assert!(matches!(answer, Packet::Refused));
    let ask = Packet::WordsAsk {
        purpose: firl_protocol::records::WordsPurpose::Recover,
        owner,
        kind: firl_protocol::records::ExchangeKind::Ecdh,
        point: vec![2; 33],
        salt: [7; 16],
    };
    let (answer, _) = sim
        .d(1)
        .node()
        .handle(sim.id(0), ask, now, &mut Vec::new())
        .unwrap();
    assert!(matches!(answer, Packet::Refused));
}

#[test]
fn the_words_step_closes_five_minutes_after_both_confirmed() {
    let mut sim = Sim::new();
    let words = enrol_five(&mut sim);
    open_help(&mut sim, 1, 1);
    meet_now(&sim, 0, 1);
    sim.later(5 * 60 + 1);
    assert!(block_on(sim.d(0).words_meeting_hold()).is_err(), "too late");
    assert!(sim.d(0).node().words_meeting_peer(sim.now()).is_none());
    let _ = words;
}

#[test]
fn a_friend_holding_for_two_owners_names_only_the_one_picked() {
    let mut sim = Sim::new();
    enrol_five(&mut sim);
    // Friend 1 also holds for phone 2 (its own owner), but its help screen
    // picks phone 2. Asking for phone 0's facts is refused.
    let now = sim.now();
    sim.d(1).node().words_open_help(sim.id(2), now + 3600);
    let answer = sim.d(1).node().words_on_hold_ask(sim.id(0), None, now);
    assert!(matches!(answer, firl_protocol::records::Packet::Refused));
}

#[test]
fn a_lying_friend_is_not_combined_and_the_disagreement_is_reported() {
    use firl_protocol::records::Packet;
    let mut sim = Sim::new();
    let words = enrol_five(&mut sim);
    open_help(&mut sim, 1, 5);
    sim.d(RECOVERING)
        .node()
        .words_recovery_begin(&words)
        .unwrap();
    hold(&mut sim, 1, 2);
    // Friend 3 says a different salt for the same owner.
    let Packet::WordsHoldAnswer {
        owner,
        kind,
        needed,
        recovery_key,
        cert,
        ..
    } = real_hold(&mut sim, 3)
    else {
        panic!("the friend should answer");
    };
    let lie = Packet::WordsHoldAnswer {
        owner,
        kind,
        salt: [9; 16],
        needed,
        recovery_key,
        cert,
        older: None,
    };
    // K222 (approved 2026-12-22): a disagreeing copy is kept apart as its own
    // setup. It is not refused, and it is never combined with the others.
    sim.d(RECOVERING)
        .node()
        .words_on_hold_answer(sim.id(3), lie)
        .expect("a disagreeing copy is kept apart, not refused");
    // The friends who agree still carry on, and the count is theirs alone.
    ask_friends(&mut sim, 1, 2).unwrap();
    assert_eq!(
        sim.d(RECOVERING)
            .node()
            .words_recovery_progress()
            .unwrap()
            .found,
        2
    );
}

#[test]
fn k_below_the_minimum_or_above_five_is_refused() {
    use firl_protocol::records::Packet;
    let mut sim = Sim::new();
    enrol_five(&mut sim);
    for bad in [0u8, 6] {
        let Packet::WordsHoldAnswer {
            owner,
            kind,
            salt,
            recovery_key,
            cert,
            ..
        } = real_hold(&mut sim, 1)
        else {
            panic!("the friend should answer");
        };
        let answer = Packet::WordsHoldAnswer {
            owner,
            kind,
            salt,
            needed: bad,
            recovery_key,
            cert,
            older: None,
        };
        assert!(sim
            .d(0)
            .node()
            .words_on_hold_answer(sim.id(1), answer)
            .is_err());
    }
}

#[test]
fn a_recovery_starts_with_the_words_and_asks_need_a_held_friend() {
    let mut sim = Sim::new();
    let words = enrol_five(&mut sim);
    // The words come first: the recovery starts with no facts yet.
    sim.d(RECOVERING)
        .node()
        .words_recovery_begin(&words)
        .unwrap();
    assert_eq!(
        sim.d(RECOVERING)
            .node()
            .words_recovery_progress()
            .unwrap()
            .needed,
        0
    );
    // An ask before any friend's facts is refused (inside a meeting).
    meet_now(&sim, RECOVERING, 1);
    assert!(block_on(sim.d(RECOVERING).words_meeting_ask()).is_err());
    sim.d(RECOVERING).node().words_meeting_end();
}

#[test]
fn the_meetings_keys_are_dropped_when_the_words_step_ends() {
    let mut sim = Sim::new();
    enrol_five(&mut sim);
    open_help(&mut sim, 1, 1);
    meet_now(&sim, 0, 1);
    assert!(sim.d(0).node().words_meeting_peer(sim.now()).is_some());
    block_on(sim.d(0).words_meeting_hold()).unwrap();
    sim.d(0).node().words_meeting_end();
    assert!(sim.d(0).node().words_meeting_peer(sim.now()).is_none());
    assert!(block_on(sim.d(0).words_meeting_hold()).is_err());
}

#[test]
fn a_recovery_survives_a_restart_and_resumes_with_the_words() {
    let mut sim = Sim::new();
    let words = enrol_five(&mut sim);
    open_help(&mut sim, 1, 5);
    sim.d(RECOVERING)
        .node()
        .words_recovery_begin(&words)
        .unwrap();
    hold(&mut sim, 1, 1);
    ask_friends(&mut sim, 1, 1).unwrap();
    sim.d(RECOVERING).words_recovery_save(&owner_chip).unwrap();
    // The phone restarts: nothing in memory, only the sealed progress.
    sim.restart(RECOVERING);
    assert!(sim.d(RECOVERING).node().words_recovery_progress().is_none());
    // The words are not typed again: an unlock (the chip) resumes it.
    sim.d(RECOVERING)
        .words_recovery_resume(&owner_chip)
        .unwrap();
    assert_eq!(
        sim.d(RECOVERING)
            .node()
            .words_recovery_progress()
            .unwrap()
            .found,
        1
    );
    // And it goes on: two more friends (their facts first), then the check passes.
    hold(&mut sim, 2, 3);
    ask_friends(&mut sim, 2, 3).unwrap();
    sim.d(RECOVERING).node().words_recovery_check().unwrap();
    assert!(sim.d(RECOVERING).node().words_recovery_progress().is_none());
}

#[test]
fn a_cancelled_recovery_is_gone_after_a_restart() {
    let mut sim = Sim::new();
    let words = enrol_five(&mut sim);
    open_help(&mut sim, 1, 5);
    sim.d(RECOVERING)
        .node()
        .words_recovery_begin(&words)
        .unwrap();
    hold(&mut sim, 1, 1);
    sim.d(RECOVERING).words_recovery_save(&owner_chip).unwrap();
    sim.d(RECOVERING).node().words_recovery_cancel();
    sim.restart(RECOVERING);
    assert!(sim
        .d(RECOVERING)
        .words_recovery_resume(&owner_chip)
        .is_err());
}

#[test]
fn a_recovery_makes_a_signed_move_from_the_old_key_to_the_new_phone() {
    use firl_protocol::records::Authority;
    let mut sim = Sim::new();
    let words = enrol_five(&mut sim);
    open_help(&mut sim, 1, 5);
    // The new phone is a fresh install: its own key.
    let new = sim.phone();
    let (r, _) = sim.d(0).node().words_recovery_facts().unwrap();
    let owner = sim.id(0);
    sim.d(new).node().words_recovery_begin(&words).unwrap();
    for i in 1..=3 {
        meet_now(&sim, new, i);
        block_on(sim.d(new).words_meeting_hold()).unwrap();
        sim.d(new).node().words_meeting_end();
    }
    for i in 1..=3 {
        let mut tries = 0;
        loop {
            tries += 1;
            assert!(tries < 10, "friend {i} stalls");
            meet_now(&sim, new, i);
            sim.d(i).words_serve(&friend_chip(i)).unwrap();
            let before = sim.d(new).node().words_recovery_progress().unwrap().found;
            let p = block_on(sim.d(new).words_meeting_ask()).unwrap();
            sim.d(new).node().words_meeting_end();
            if p.found > before {
                break;
            }
        }
    }
    let now = sim.now();
    let rot = sim.d(new).node().words_recovery_move(now).unwrap();
    assert_eq!(rot.body.old, owner, "the move is from the old key");
    assert_eq!(rot.body.new, sim.id(new), "to the new phone");
    assert_eq!(rot.body.authority, Authority::Words(r));
    assert!(rot.verify().is_ok());
    // At once, with no round in between: a contact who looks too early looks
    // again only a day later (found by the emulator flow, 2026-12-23).
    block_on(sim.d(new).publish_own_move());
    let there = words_slot_now(&sim, owner, r);
    assert!(there.iter().any(|(_, values)| !values.is_empty()));
}

/// A 2048-bit TEST KEY (generated for the crypto tests), used only here.
const TEST_RSA_N: &str = "b6fa7dca6943750df6e7ac8827d224b04bd825f9e09a6cd2141c55852ec03ea999680c0a83add10bae7148125bf871b5bdd50fd1dcbe099f5691b2edb5414d4a957d6e97f42a22f3ccdcafe32c87400b31d92f1251be267c5e3ab8bd480275ab3a5f978196e2942465bb9925ca9010eb4640e9ba11d3f4259fb0f6cf5a81968a5a36179f099f93d4f23cb76c6756dde4bf1af47a60370c42564590a265369f3bb2786e72f2dad74cbc801c9b41a254ad23338a5cc1e20a9e2773dc13500c0049ab2fc22263cf79984df0f79585f28d4de2eddf6dcd41ac755b3b8127d7df18721917586acaa3ca10cd85bcfa5797343aefbb670e25b64c13a7596c0b1e3c15e3";

fn test_rsa_n() -> Vec<u8> {
    let s = TEST_RSA_N.trim();
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

/// The friend's phone makes the RSA key each enrolment asks for (the app's
/// step, ADR 0069). Dev builds skip the attestation, so the key is a test key.
fn friend_makes_key(sim: &mut Sim, i: usize) {
    // Collect first: the node guard is held while the loop body runs.
    let makes = sim.d(i).node().words_key_makes();
    for (id, _, _) in makes {
        sim.d(i)
            .node()
            .words_key_made(&id, test_rsa_n(), vec![5; 40])
            .unwrap();
    }
}

#[test]
fn a_friend_makes_its_key_for_a_setup_and_answers_with_it() {
    use firl_protocol::records::{Packet, WordsPurpose};
    let mut sim = Sim::new();
    for _ in 0..3 {
        sim.phone();
    }
    sim.meet(0, 1);
    let now = sim.now();
    let (owner, n) = (sim.id(0), test_rsa_n());
    let ask = Packet::WordsKeyAsk {
        purpose: WordsPurpose::Enrol,
        owner,
        salt: vec![7; 16],
    };
    let (first, _) = sim
        .d(1)
        .node()
        .handle(owner, ask.clone(), now, &mut Vec::new())
        .unwrap();
    assert!(
        matches!(first, Packet::WordsPending),
        "the key is being made"
    );
    friend_makes_key(&mut sim, 1);
    let (answer, _) = sim
        .d(1)
        .node()
        .handle(owner, ask, now, &mut Vec::new())
        .unwrap();
    match answer {
        Packet::WordsKey {
            n: got,
            attestation,
        } => {
            assert_eq!(got, n);
            assert_eq!(attestation, vec![5; 40]);
        }
        other => panic!("expected the key, got {other:?}"),
    }
}

#[test]
fn a_key_ask_from_a_stranger_or_a_remote_recovery_is_refused() {
    use firl_protocol::records::{Packet, WordsPurpose};
    let mut sim = Sim::new();
    for _ in 0..3 {
        sim.phone();
    }
    sim.meet(0, 1);
    let now = sim.now();
    let owner = sim.id(0);
    sim.d(1)
        .node()
        .words_store_friend_key(owner, test_rsa_n(), vec![5; 40])
        .unwrap();
    let stranger = Packet::WordsKeyAsk {
        purpose: WordsPurpose::Enrol,
        owner,
        salt: vec![7; 16],
    };
    let (answer, _) = sim
        .d(1)
        .node()
        .handle(sim.id(2), stranger, now, &mut Vec::new())
        .unwrap();
    assert!(matches!(answer, Packet::Refused));
    let recover = Packet::WordsKeyAsk {
        purpose: WordsPurpose::Recover,
        owner,
        salt: Vec::new(),
    };
    let (answer, _) = sim
        .d(1)
        .node()
        .handle(owner, recover, now, &mut Vec::new())
        .unwrap();
    assert!(
        matches!(answer, Packet::Refused),
        "recovery keys only in a meeting"
    );
}

#[test]
fn a_friend_refuses_to_store_a_key_that_is_not_a_2048_bit_odd_modulus() {
    let mut sim = Sim::new();
    for _ in 0..2 {
        sim.phone();
    }
    let owner = sim.id(0);
    let mut even = test_rsa_n();
    let last = even.len() - 1;
    even[last] &= !1;
    assert!(sim
        .d(1)
        .node()
        .words_store_friend_key(owner, even, vec![])
        .is_err());
    assert!(!sim.d(1).node().words_holds(&owner));
}

/// The test key's private exponent (the software chip's secret), TEST KEY only.
const TEST_RSA_D: &str = "b12f633bec2ebc5ce7687433ec8b9ba773ea3cebf948d073a5b1c246937ce9b105b23166c5183dc3d80a2e4648f50df77579aa360851a5b3bbfa9e8f7ce35d5b09e34a82ae9756fd4ab5b14484cbfb825ba4f9e5fd6dea8aa81ca8e3f1a52018cd0fe0004701e57e515d15f1f873054f2eda90f9f3659198154921d6acc7abe36e058638a8af5f70103accb639fd55b7bfbd2b288ad39149feb4404e7c9f28dc757d912740e35c7907bfd3d7dcaa2e19ade9f6cd81487e532d68f5c964a0c7be7c7e82ab3f8ed881be47fd2546a50d610658a2429323dead05796222116b7d25b053708004beaa9de3cd01280c2c76a82813bb639a2cf3e31bb17660cfb174b1";

#[test]
fn a_friend_answers_an_rsa_ask_with_its_chip_and_the_owner_unblinds_it() {
    use firl_crypto::rsa_exchange as rsa;
    use firl_protocol::records::{ExchangeKind, Packet, WordsPurpose};
    let mut sim = Sim::new();
    for _ in 0..3 {
        sim.phone();
    }
    sim.meet(0, 1);
    let now = sim.now();
    let owner = sim.id(0);
    let n = test_rsa_n();
    sim.d(1)
        .node()
        .words_store_friend_key(owner, n.clone(), vec![5; 40])
        .unwrap();
    // The owner's side: blind the point for this friend's key.
    let key = rsa::friend_key(&n, rsa::RSA_E).unwrap();
    let r = rsa::blinding(&[3; 64], &key).unwrap();
    let salt = [7u8; 16];
    let m = rsa::blind(b"test words", &salt, &key, &r).unwrap();
    let ask = Packet::WordsAsk {
        purpose: WordsPurpose::Enrol,
        owner,
        kind: ExchangeKind::Rsa,
        point: m.to_vec(),
        salt,
    };
    let (first, _) = sim
        .d(1)
        .node()
        .handle(owner, ask.clone(), now, &mut Vec::new())
        .unwrap();
    assert!(matches!(first, Packet::WordsPending));
    let d = hex_bytes(TEST_RSA_D);
    let chip = |m: &[u8], n: &[u8]| {
        let key = rsa::friend_key(n, rsa::RSA_E).map_err(|_| NodeError::Recovery("key"))?;
        rsa::software_chip(&key, &d, m).map_err(|_| NodeError::Recovery("chip"))
    };
    assert_eq!(sim.d(1).words_serve_rsa(&chip).unwrap(), 1);
    let (answer, _) = sim
        .d(1)
        .node()
        .handle(owner, ask, now, &mut Vec::new())
        .unwrap();
    let Packet::WordsAnswer {
        kind,
        answer: y,
        stored: None,
    } = answer
    else {
        panic!("expected the RSA answer");
    };
    assert_eq!(kind, ExchangeKind::Rsa);
    let y: [u8; 256] = y.try_into().unwrap();
    // The owner checks y^e == m and unblinds: x = h^d, as a direct computation.
    let x = rsa::unblind(&key, &m, &y, &r).unwrap();
    let mut direct = [0u8; 256];
    let h = rsa::point_bytes(b"test words", &salt, &key);
    direct.copy_from_slice(&rsa::software_chip(&key, &d, &h).unwrap());
    assert_eq!(x[..], direct[..]);
}

fn hex_bytes(s: &str) -> Vec<u8> {
    let s = s.trim();
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

/// The RSA chip stand-in for the friend in the tests below.
fn rsa_chip(m: &[u8], n: &[u8]) -> Result<[u8; 256], NodeError> {
    use firl_crypto::rsa_exchange as rsa;
    let key = rsa::friend_key(n, rsa::RSA_E).map_err(|_| NodeError::Recovery("key"))?;
    rsa::software_chip(&key, &hex_bytes(TEST_RSA_D), m).map_err(|_| NodeError::Recovery("chip"))
}

#[test]
fn an_rsa_enrolment_gives_the_friend_a_share_it_keeps() {
    let mut sim = Sim::new();
    for _ in 0..4 {
        sim.phone();
    }
    for i in 1..=3 {
        sim.meet(0, i);
    }
    let owner = sim.id(0);
    sim.d(1)
        .node()
        .words_store_friend_key(owner, test_rsa_n(), vec![5; 40])
        .unwrap();
    let now = sim.now();
    let words = sim.d(0).words_setup(3, 6, now, &owner_chip).unwrap();
    sim.d(0)
        .words_enrol_start(
            sim.id(1),
            &words,
            firl_protocol::records::ExchangeKind::Rsa,
            &owner_chip,
        )
        .unwrap();
    let mut tries = 0;
    loop {
        tries += 1;
        assert!(tries < 10, "the RSA enrolment stalls");
        friend_makes_key(&mut sim, 1);
        sim.d(1).words_serve_rsa(&rsa_chip).unwrap();
        if block_on(sim.d(0).words_enrol_step()).unwrap() == firl_node::words::EnrolStep::Stored {
            break;
        }
    }
    assert!(sim.d(1).node().words_holds(&owner));
}

#[test]
fn an_rsa_enrolment_refuses_a_key_that_is_not_a_2048_bit_odd_modulus() {
    use firl_protocol::records::Packet;
    let mut sim = Sim::new();
    for _ in 0..3 {
        sim.phone();
    }
    for i in 1..=2 {
        sim.meet(0, i);
    }
    let now = sim.now();
    let words = sim.d(0).words_setup(3, 6, now, &owner_chip).unwrap();
    sim.d(0)
        .words_enrol_start(
            sim.id(1),
            &words,
            firl_protocol::records::ExchangeKind::Rsa,
            &owner_chip,
        )
        .unwrap();
    let mut even = test_rsa_n();
    let last = even.len() - 1;
    even[last] &= !1;
    assert!(sim
        .d(0)
        .node()
        .words_on_key(sim.id(1), even, vec![], sim.now())
        .is_err());
    // Nothing was blinded: the enrolment still asks for the key.
    assert!(matches!(
        sim.d(0).node().words_asks().first().map(|(_, p)| p),
        Some(Packet::WordsKeyAsk { .. })
    ));
}

/// Enrols five friends under RSA (the Android exchange), with their keys stored.
fn enrol_five_rsa(sim: &mut Sim) -> Vec<String> {
    for _ in 0..7 {
        sim.phone();
    }
    for i in 1..=5 {
        sim.meet(0, i);
    }
    let now = sim.now();
    let words = sim.d(0).words_setup(5, 6, now, &owner_chip).unwrap();
    for i in 1..=5 {
        sim.d(0)
            .words_enrol_start(
                sim.id(i),
                &words,
                firl_protocol::records::ExchangeKind::Rsa,
                &owner_chip,
            )
            .unwrap();
        let mut tries = 0;
        loop {
            tries += 1;
            assert!(tries < 10, "RSA enrolment of friend {i} stalls");
            friend_makes_key(sim, i);
            sim.d(i).words_serve_rsa(&rsa_chip).unwrap();
            if block_on(sim.d(0).words_enrol_step()).unwrap() == firl_node::words::EnrolStep::Stored
            {
                break;
            }
        }
    }
    words
}

/// As [`ask_friends`], for RSA: each friend's chip answers the RSA asks.
fn ask_friends_rsa(sim: &mut Sim, from: usize, to: usize) -> Result<(), NodeError> {
    for i in from..=to {
        meet_now(sim, RECOVERING, i);
        let mut tries = 0;
        loop {
            tries += 1;
            assert!(tries < 10, "RSA recovery from friend {i} stalls");
            sim.d(i).words_serve_rsa(&rsa_chip).unwrap();
            let before = sim
                .d(RECOVERING)
                .node()
                .words_recovery_progress()
                .unwrap()
                .found;
            let p = block_on(sim.d(RECOVERING).words_meeting_ask())?;
            if p.found > before {
                break;
            }
        }
        sim.d(RECOVERING).node().words_meeting_end();
    }
    Ok(())
}

#[test]
fn three_of_five_rsa_friends_rebuild_the_secret_and_the_check_passes() {
    let mut sim = Sim::new();
    let words = enrol_five_rsa(&mut sim);
    open_help(&mut sim, 1, 5);
    sim.d(RECOVERING)
        .node()
        .words_recovery_begin(&words)
        .unwrap();
    hold(&mut sim, 1, 3);
    ask_friends_rsa(&mut sim, 1, 3).unwrap();
    assert_eq!(
        sim.d(RECOVERING)
            .node()
            .words_recovery_progress()
            .unwrap()
            .found,
        3,
        "three of five found"
    );
    sim.d(RECOVERING).node().words_recovery_check().unwrap();
    assert!(sim.d(RECOVERING).node().words_recovery_progress().is_none());
}

/// Enrols five friends with a mix of exchanges (ADR 0069): friend 1 answers
/// with ECDH, friends 2 to 5 with RSA. Each friend's kind is kept per friend.
fn enrol_five_mixed(sim: &mut Sim) -> Vec<String> {
    use firl_protocol::records::ExchangeKind;
    for _ in 0..7 {
        sim.phone();
    }
    for i in 1..=5 {
        sim.meet(0, i);
    }
    let now = sim.now();
    let words = sim.d(0).words_setup(5, 6, now, &owner_chip).unwrap();
    for i in 1..=5 {
        let kind = if i == 1 {
            ExchangeKind::Ecdh
        } else {
            ExchangeKind::Rsa
        };
        sim.d(0)
            .words_enrol_start(sim.id(i), &words, kind, &owner_chip)
            .unwrap();
        let mut tries = 0;
        loop {
            tries += 1;
            assert!(tries < 10, "mixed enrolment of friend {i} stalls");
            friend_makes_key(sim, i);
            if kind == ExchangeKind::Ecdh {
                sim.d(i).words_serve(&friend_chip(i)).unwrap();
            } else {
                sim.d(i).words_serve_rsa(&rsa_chip).unwrap();
            }
            if block_on(sim.d(0).words_enrol_step()).unwrap() == firl_node::words::EnrolStep::Stored
            {
                break;
            }
        }
    }
    words
}

#[test]
fn a_setup_with_mixed_exchanges_rebuilds_the_secret_and_the_check_passes() {
    let mut sim = Sim::new();
    let words = enrol_five_mixed(&mut sim);
    open_help(&mut sim, 1, 5);
    sim.d(RECOVERING)
        .node()
        .words_recovery_begin(&words)
        .unwrap();
    hold(&mut sim, 1, 3);
    // Friend 1 answers with ECDH, friends 2 and 3 with RSA.
    ask_friends(&mut sim, 1, 1).unwrap();
    ask_friends_rsa(&mut sim, 2, 3).unwrap();
    assert_eq!(
        sim.d(RECOVERING)
            .node()
            .words_recovery_progress()
            .unwrap()
            .found,
        3,
        "three of five found"
    );
    sim.d(RECOVERING).node().words_recovery_check().unwrap();
    assert!(sim.d(RECOVERING).node().words_recovery_progress().is_none());
}

#[test]
fn an_enrolment_key_ask_without_a_setup_salt_is_refused() {
    use firl_protocol::records::{Packet, WordsPurpose};
    let mut sim = Sim::new();
    for _ in 0..3 {
        sim.phone();
    }
    sim.meet(0, 1);
    let now = sim.now();
    let owner = sim.id(0);
    sim.d(1)
        .node()
        .words_store_friend_key(owner, test_rsa_n(), vec![5; 40])
        .unwrap();
    // A setup's salt is 16 bytes; anything else doesn't name a setup.
    for salt in [Vec::new(), vec![7; 15], vec![7; 17]] {
        let ask = Packet::WordsKeyAsk {
            purpose: WordsPurpose::Enrol,
            owner,
            salt,
        };
        let (answer, _) = sim
            .d(1)
            .node()
            .handle(owner, ask, now, &mut Vec::new())
            .unwrap();
        assert!(matches!(answer, Packet::Refused));
    }
}

#[test]
fn a_friend_makes_a_new_key_for_each_setup_and_refuses_a_bad_one() {
    use firl_protocol::records::{Packet, WordsPurpose};
    let mut sim = Sim::new();
    for _ in 0..3 {
        sim.phone();
    }
    sim.meet(0, 1);
    let now = sim.now();
    let owner = sim.id(0);
    let ask = |salt: u8| Packet::WordsKeyAsk {
        purpose: WordsPurpose::Enrol,
        owner,
        salt: vec![salt; 16],
    };
    let answer = |sim: &mut Sim, a: Packet| {
        sim.d(1)
            .node()
            .handle(owner, a, now, &mut Vec::new())
            .unwrap()
            .0
    };
    // Setup A: the phone is asked, makes a key, and then answers with it.
    assert!(matches!(answer(&mut sim, ask(1)), Packet::WordsPending));
    let makes = sim.d(1).node().words_key_makes();
    assert_eq!(makes.len(), 1);
    // A bad key (even modulus) is refused and nothing is stored.
    let mut even = test_rsa_n();
    let last = even.len() - 1;
    even[last] &= !1;
    assert!(sim
        .d(1)
        .node()
        .words_key_made(&makes[0].0, even, vec![5; 40])
        .is_err());
    assert_eq!(sim.d(1).node().words_key_makes().len(), 1);
    friend_makes_key(&mut sim, 1);
    assert!(matches!(answer(&mut sim, ask(1)), Packet::WordsKey { .. }));
    // Setup B has another salt: that key is not answered for it.
    assert!(matches!(answer(&mut sim, ask(2)), Packet::WordsPending));
    friend_makes_key(&mut sim, 1);
    assert!(matches!(answer(&mut sim, ask(2)), Packet::WordsKey { .. }));
    // An unknown request id is refused.
    assert!(sim
        .d(1)
        .node()
        .words_key_made("no such request", test_rsa_n(), vec![5; 40])
        .is_err());
    sim.d(1).node().words_key_make_failed("no such request");
}

/// The friend (phone `f`) answers an enrolment key ask from `from` with `salt`.
fn enrol_key_ask(
    sim: &mut Sim,
    f: usize,
    from: usize,
    salt: [u8; 16],
) -> firl_protocol::records::Packet {
    use firl_protocol::records::{Packet, WordsPurpose};
    let now = sim.now();
    let owner = sim.id(from);
    let ask = Packet::WordsKeyAsk {
        purpose: WordsPurpose::Enrol,
        owner,
        salt: salt.to_vec(),
    };
    sim.d(f)
        .node()
        .handle(owner, ask, now, &mut Vec::new())
        .unwrap()
        .0
}

/// Makes the friend's key for each enrolment asked of it (dev: a test key).
fn friend_makes_for_asks(sim: &mut Sim, f: usize) {
    let makes = sim.d(f).node().words_key_makes();
    for (id, _, _) in makes {
        sim.d(f)
            .node()
            .words_key_made(&id, test_rsa_n(), vec![5; 40])
            .unwrap();
    }
}

#[test]
fn a_friend_keeps_a_separate_key_for_each_owner() {
    use firl_protocol::records::Packet;
    let mut sim = Sim::new();
    for _ in 0..3 {
        sim.phone();
    }
    sim.meet(0, 2);
    sim.meet(1, 2);
    let (a, b) = (sim.id(0), sim.id(1));
    assert!(matches!(
        enrol_key_ask(&mut sim, 2, 0, [1; 16]),
        Packet::WordsPending
    ));
    friend_makes_for_asks(&mut sim, 2);
    assert!(matches!(
        enrol_key_ask(&mut sim, 2, 1, [2; 16]),
        Packet::WordsPending
    ));
    friend_makes_for_asks(&mut sim, 2);
    let ka = sim.d(2).node().words_owner_key_id(a).unwrap();
    let kb = sim.d(2).node().words_owner_key_id(b).unwrap();
    assert_eq!(ka.len(), 32);
    assert_ne!(ka, kb, "each owner's key has its own id");
    // Each owner gets its own key back.
    assert!(matches!(
        enrol_key_ask(&mut sim, 2, 0, [1; 16]),
        Packet::WordsKey { .. }
    ));
    assert!(sim.d(2).node().words_keys_to_delete().is_empty());
}

#[test]
fn an_owners_old_key_is_deleted_only_once_the_new_share_is_stored() {
    use firl_protocol::records::{ExchangeKind, Packet, WordsShareCopy};
    let mut sim = Sim::new();
    for _ in 0..2 {
        sim.phone();
    }
    sim.meet(0, 1);
    let owner = sim.id(0);
    assert!(matches!(
        enrol_key_ask(&mut sim, 1, 0, [1; 16]),
        Packet::WordsPending
    ));
    friend_makes_for_asks(&mut sim, 1);
    let old = sim.d(1).node().words_owner_key_id(owner).unwrap();
    // The second setup asks for a new key: the old one is kept, not deleted.
    assert!(matches!(
        enrol_key_ask(&mut sim, 1, 0, [2; 16]),
        Packet::WordsPending
    ));
    friend_makes_for_asks(&mut sim, 1);
    let new = sim.d(1).node().words_owner_key_id(owner).unwrap();
    assert_ne!(old, new, "the new setup has a new key id");
    assert!(sim.d(1).node().words_keys_to_delete().is_empty());
    // The new setup's share arrives: the old key is queued for deletion.
    let copy = WordsShareCopy {
        salt: [2; 16],
        index: 1,
        masked: [3; 32],
        needed: 3,
        kind: ExchangeKind::Rsa,
        recovery_key: owner,
        cert: None,
    };
    let now = sim.now();
    sim.d(1).node().words_on_store(owner, copy, now).unwrap();
    assert_eq!(sim.d(1).node().words_keys_to_delete(), vec![old.clone()]);
    // The app reports it deleted: nothing is left to delete.
    sim.d(1).node().words_key_deleted(&old).unwrap();
    assert!(sim.d(1).node().words_keys_to_delete().is_empty());
    assert_eq!(sim.d(1).node().words_owner_key_id(owner), Some(new));
}

/// The owner's words move to a new phone, signed as in
/// `a_recovery_makes_a_signed_move_from_the_old_key_to_the_new_phone`.
/// Returns the new phone's index and the move.
fn words_move_to_new_phone(sim: &mut Sim, words: &[String]) -> (usize, KeyRotation) {
    let new = sim.phone();
    let owner = sim.id(0);
    sim.d(new).node().words_recovery_begin(words).unwrap();
    for i in 1..=3 {
        meet_now(sim, new, i);
        block_on(sim.d(new).words_meeting_hold()).unwrap();
        sim.d(new).node().words_meeting_end();
    }
    for i in 1..=3 {
        let mut tries = 0;
        loop {
            tries += 1;
            assert!(tries < 10, "friend {i} stalls");
            meet_now(sim, new, i);
            sim.d(i).words_serve(&friend_chip(i)).unwrap();
            let before = sim.d(new).node().words_recovery_progress().unwrap().found;
            let p = block_on(sim.d(new).words_meeting_ask()).unwrap();
            sim.d(new).node().words_meeting_end();
            if p.found > before {
                break;
            }
        }
    }
    let now = sim.now();
    let rot = sim.d(new).node().words_recovery_move(now).unwrap();
    assert_eq!(rot.body.old, owner);
    (new, rot)
}

/// The owner's words move published in its words-move slot.
fn publish_words_move(sim: &Sim, rot: &KeyRotation) {
    let (slot, value) = directory::seal_words_move(rot).unwrap();
    block_on(sim.dir.publish(slot, value)).unwrap();
}

/// What is in the owner's words-move slot now, for contact phones to read.
fn words_slot_now(sim: &Sim, owner: PublicKey, r: PublicKey) -> Vec<(Slot, Vec<Vec<u8>>)> {
    let slot = directory::words_move_slot(&owner, &r);
    vec![(slot, block_on(sim.dir.lookup(slot)).unwrap())]
}

/// Sets up a words recovery and a new phone's signed move, with contact
/// phone 1 knowing the owner's cert (its recovery key).
fn setup_move() -> (Sim, KeyRotation, PublicKey, PublicKey) {
    let mut sim = Sim::new();
    let words = enrol_five(&mut sim);
    // Contacts take the owner's new cert after its 48 hours, so the move is
    // signed only once they hold it.
    sim.look();
    sim.later(3 * DAY);
    sim.look();
    open_help(&mut sim, 1, 5);
    let (r, _) = sim.d(0).node().words_recovery_facts().unwrap();
    let owner = sim.id(0);
    let (_, rot) = words_move_to_new_phone(&mut sim, &words);
    (sim, rot, owner, r)
}

#[test]
fn a_contact_counts_a_backdated_words_move_only_from_when_it_first_sees_it() {
    const HOUR: u64 = 3600;
    let (sim, rot, owner, r) = setup_move();
    // The move is signed, then published three days later: backdated.
    sim.later(3 * DAY);
    publish_words_move(&sim, &rot);
    let found = words_slot_now(&sim, owner, r);
    let seen = sim.now();
    let mut contact = sim.d(1).node();
    assert_eq!(contact.on_vouched_lookup(owner, &found, seen), None);
    // 47 hours after first sight: still waiting, even though the signing
    // date is long past.
    assert_eq!(
        contact.on_vouched_lookup(owner, &found, seen + 47 * HOUR),
        None
    );
    assert_eq!(
        contact.on_vouched_lookup(owner, &found, seen + 49 * HOUR),
        Some(rot.body.new)
    );
}

#[test]
fn an_overwritten_words_slot_does_not_restart_the_48_hours() {
    const HOUR: u64 = 3600;
    let (sim, rot, owner, r) = setup_move();
    publish_words_move(&sim, &rot);
    let t0 = sim.now();
    let first = words_slot_now(&sim, owner, r);
    let mut contact = sim.d(1).node();
    assert_eq!(contact.on_vouched_lookup(owner, &first, t0), None);
    // The slot is overwritten with other values: the move is not there.
    let gone: Vec<(Slot, Vec<Vec<u8>>)> = vec![(first[0].0, vec![vec![0u8; 4]])];
    assert_eq!(
        contact.on_vouched_lookup(owner, &gone, t0 + 20 * HOUR),
        None
    );
    // The move is published again, 30 hours after the first sight: it
    // counts from the first sight, not from the new one.
    let again = words_slot_now(&sim, owner, r);
    assert_eq!(
        contact.on_vouched_lookup(owner, &again, t0 + 30 * HOUR),
        None
    );
    assert_eq!(
        contact.on_vouched_lookup(owner, &again, t0 + 49 * HOUR),
        Some(rot.body.new)
    );
}

#[test]
fn an_emptied_words_slot_shows_no_move_and_starts_no_clock() {
    const HOUR: u64 = 3600;
    let (sim, rot, owner, r) = setup_move();
    // Nothing published yet: the slot is empty, and no clock starts.
    let empty = words_slot_now(&sim, owner, r);
    let mut contact = sim.d(1).node();
    assert_eq!(contact.on_vouched_lookup(owner, &empty, sim.now()), None);
    // The move appears 10 hours later: its clock starts then, not before.
    let later = sim.now() + 10 * HOUR;
    publish_words_move(&sim, &rot);
    let found = words_slot_now(&sim, owner, r);
    assert_eq!(contact.on_vouched_lookup(owner, &found, later), None);
    assert_eq!(
        contact.on_vouched_lookup(owner, &found, later + 47 * HOUR),
        None
    );
    assert_eq!(
        contact.on_vouched_lookup(owner, &found, later + 49 * HOUR),
        Some(rot.body.new)
    );
}

#[test]
fn a_cancel_in_the_words_slot_stops_the_move_for_a_contact() {
    use firl_protocol::records::KeyChangeCancel;
    const HOUR: u64 = 3600;
    let (sim, rot, owner, r) = setup_move();
    let old_key = sim.phones[0].identity.clone();
    let cancel =
        KeyChangeCancel::sign(owner, sim.now(), |b| Ok::<_, ()>(old_key.sign(b).unwrap())).unwrap();
    publish_words_move(&sim, &rot);
    let (slot, value) = firl_node::directory::seal_words_cancel(&owner, &r, &cancel).unwrap();
    block_on(sim.dir.publish(slot, value)).unwrap();
    let found = words_slot_now(&sim, owner, r);
    // The contact first sees the move now; its 48 hours count from here.
    let seen = sim.now();
    let t = seen + 49 * HOUR;
    // Control: the move alone (the same slot, without the cancel) is followed.
    assert_eq!(sim.d(1).node().on_vouched_lookup(owner, &found, seen), None);
    let without: Vec<(Slot, Vec<Vec<u8>>)> = vec![(
        found[0].0,
        found[0]
            .1
            .iter()
            .filter(|v| !v.is_empty() && open_cancel_count(&found[0].0, v, &owner, &r) == 0)
            .cloned()
            .collect(),
    )];
    assert_eq!(
        sim.d(1).node().on_vouched_lookup(owner, &without, t),
        Some(rot.body.new)
    );
    // With the cancel in the slot, the contact refuses the move.
    assert_eq!(sim.d(1).node().on_vouched_lookup(owner, &found, t), None);
}

/// How many cancels of `owner` under `r` open from `value` in `slot`.
fn open_cancel_count(slot: &Slot, value: &[u8], owner: &PublicKey, r: &PublicKey) -> usize {
    directory::open_words_cancels(owner, r, slot, &[value.to_vec()]).len()
}

/// The old phone (the owner) sees the signed move in its words slot, keeps
/// it, and cancels it: its cancel is sealed for the words slot too, so a
/// republish puts it where contacts look (ADR 0069, item 3).
#[test]
fn the_old_phone_cancels_a_words_move_into_the_words_slot() {
    let (sim, rot, owner, r) = setup_move();
    publish_words_move(&sim, &rot);
    let now = sim.now();
    let found = words_slot_now(&sim, owner, r);
    assert!(sim.d(0).node().on_own_move_found(&found, now).unwrap());
    block_on(sim.d(0).cancel_move()).unwrap();
    let slot = directory::words_move_slot(&owner, &r);
    assert!(sim
        .d(0)
        .node()
        .own_cancel_values()
        .iter()
        .any(|(s, _)| *s == slot));
    let values = block_on(sim.dir.lookup(slot)).unwrap();
    assert!(values
        .iter()
        .any(|v| open_cancel_count(&slot, v, &owner, &r) == 1));
}

#[test]
fn a_cancelled_words_move_marks_the_new_phones_pending_move() {
    use firl_protocol::records::KeyChangeCancel;
    let (sim, rot, owner, r) = setup_move();
    let new = (0..sim.phones.len())
        .find(|&i| sim.id(i) == rot.body.new)
        .unwrap();
    let old_key = sim.phones[0].identity.clone();
    // The new phone keeps its move; the old phone cancels it in the slot.
    let found_before = words_slot_now(&sim, owner, r);
    assert_eq!(found_before[0].1.len(), 0);
    assert_eq!(
        sim.d(new).node().pending_words_slot(),
        Some(directory::words_move_slot(&owner, &r))
    );
    let cancel =
        KeyChangeCancel::sign(owner, sim.now(), |b| Ok::<_, ()>(old_key.sign(b).unwrap())).unwrap();
    let (slot, value) = directory::seal_words_cancel(&owner, &r, &cancel).unwrap();
    block_on(sim.dir.publish(slot, value)).unwrap();
    let found = words_slot_now(&sim, owner, r);
    assert!(sim.d(new).node().on_pending_words_found(&found).unwrap());
    let status_ok = sim
        .d(new)
        .node()
        .words_pending_move(sim.now())
        .map(|(_, c)| c);
    assert_eq!(status_ok, Some(true));
}

/// ant's rule: a recovery works once three friends are enrolled, even if
/// enrolment is still open. The owner's cert is already with contacts, and
/// a words move from the owner counts for them.
#[test]
fn a_recovery_works_with_exactly_three_enrolled_and_enrolment_open() {
    let mut sim = Sim::new();
    let words = enrol_n(&mut sim, 3);
    // Enrolment is still open: two friends are still to come.
    let p = sim.d(0).node().words_progress().unwrap();
    assert!(!p.finished && p.recoverable && p.enrolled == 3);
    sim.look();
    sim.later(3 * DAY);
    sim.look();
    open_help(&mut sim, 1, 3);
    let (r, _) = sim.d(0).node().words_recovery_facts().unwrap();
    let owner = sim.id(0);
    let (_, rot) = words_move_to_new_phone(&mut sim, &words);
    assert_eq!(rot.body.authority, Authority::Words(r));
    publish_words_move(&sim, &rot);
    let mut contact = sim.d(1).node();
    let found = words_slot_now(&sim, owner, r);
    let seen = sim.now();
    assert_eq!(contact.on_vouched_lookup(owner, &found, seen), None);
    assert_eq!(
        contact.on_vouched_lookup(owner, &found, seen + 49 * 3600),
        Some(rot.body.new)
    );
}

/// Enrols three friends of a replacement setup (the owner's new words).
fn enrol_replacement(sim: &mut Sim, n: usize) -> Vec<String> {
    let now = sim.now();
    let words = sim.d(0).words_setup(5, 6, now, &owner_chip).unwrap();
    for i in 1..=n {
        sim.d(0)
            .words_enrol_start(
                sim.id(i),
                &words,
                firl_protocol::records::ExchangeKind::Ecdh,
                &owner_chip,
            )
            .unwrap();
        let mut tries = 0;
        loop {
            tries += 1;
            assert!(tries < 10, "re-enrolment of friend {i} stalls");
            sim.d(i).words_serve(&friend_chip(i)).unwrap();
            if block_on(sim.d(0).words_enrol_step()).unwrap() == firl_node::words::EnrolStep::Stored
            {
                break;
            }
        }
    }
    words
}

/// A replaced setup's cert takes effect on a contact only after 48 hours:
/// until then the old cert (and its R) is still the one the contact holds.
#[test]
fn a_replaced_setup_keeps_the_old_cert_for_contacts_for_48_hours() {
    const HOUR: u64 = 3600;
    let mut sim = Sim::new();
    enrol_n(&mut sim, 3);
    sim.look();
    sim.later(3 * DAY);
    sim.look();
    let (r_old, _) = sim.d(0).node().words_recovery_facts().unwrap();
    enrol_replacement(&mut sim, 3);
    let (r_new, _) = sim.d(0).node().words_recovery_facts().unwrap();
    assert_ne!(r_old, r_new);
    assert!(!sim.d(0).node().words_replacing(), "taken over");
    sim.look();
    let owner = sim.id(0);
    let seen = sim.now();
    let contact = sim.d(1).node();
    let r_of = |t: u64| {
        contact
            .contact_recovery_at(owner, t)
            .and_then(|c| c.body.recovery)
    };
    assert_eq!(r_of(seen), Some(r_old));
    assert_eq!(r_of(seen + 47 * HOUR), Some(r_old));
    assert_eq!(r_of(seen + 49 * HOUR), Some(r_new));
    let _ = owner;
}

/// A replacement that never reaches K friends can be cancelled: the earlier
/// setup comes back, with its cert still the owner's recovery cert.
#[test]
fn a_cancelled_replacement_puts_the_earlier_setup_back() {
    let mut sim = Sim::new();
    enrol_n(&mut sim, 3);
    let before = sim.d(0).node().words_progress().unwrap();
    let (r_old, _) = sim.d(0).node().words_recovery_facts().unwrap();
    // Replacement begun; only one friend enrolled into it.
    enrol_replacement(&mut sim, 1);
    assert!(sim.d(0).node().words_progress().unwrap().enrolled == 1);
    assert!(sim.d(0).node().words_replacing());
    sim.d(0).node().words_cancel_setup().unwrap();
    let after = sim.d(0).node().words_progress().unwrap();
    assert!(!sim.d(0).node().words_replacing());
    assert_eq!(after.enrolled, before.enrolled);
    assert_eq!(sim.d(0).node().words_recovery_facts().unwrap().0, r_old);
    // Nothing to go back to once the setup is back.
    assert!(sim.d(0).node().words_cancel_setup().is_err());
}

/// ADR 0069 item 4, end to end: a contact (phone 1) sees the owner's words
/// move first and hints the chat-mates of the owner. Chat-mate 4 looks at
/// once and starts its 48 hours from that sight. The old phone (the owner)
/// is hinted too, so it warns at once, and its cancel reaches the words slot
/// that 4 looks at.
#[test]
fn a_hint_gets_the_old_phone_to_warn_and_cancel_in_time() {
    const HOUR: u64 = 3600;
    let (sim, rot, owner, r) = setup_move_with_chat();
    // Phone 1 is a contact that has been silent for the owner for three days
    // (the owner's phone is off), so its own schedule makes it look now; the
    // owner's phone looked just before the move came out, so it isn't due.
    sim.later(3 * DAY);
    block_on(sim.d(0).directory_round(false));
    publish_words_move(&sim, &rot);
    // Control: the owner's phone isn't due, so it doesn't warn.
    block_on(sim.d(0).directory_round(false));
    assert!(sim.d(0).node().pending_move().is_none());
    // Phone 1 sees the move first, and hints the owner and its chat-mate 4.
    block_on(sim.d(1).directory_round(false));
    // The hint makes the owner's phone look at once: it warns.
    block_on(sim.d(0).directory_round(false));
    assert!(
        sim.d(0).node().pending_move().is_some(),
        "the old phone warns"
    );
    // Chat-mate 4 was hinted too, so it looks at once and starts its 48
    // hours from that sight.
    let found_before = words_slot_now(&sim, owner, r);
    block_on(sim.d(4).directory_round(false));
    let now = sim.now();
    assert!(!sim
        .d(4)
        .node()
        .on_move_first_seen(owner, &found_before, now));
    // The old phone cancels; the cancel reaches the words slot.
    let seen = sim.now();
    block_on(sim.d(0).cancel_move()).unwrap();
    let found_after = words_slot_now(&sim, owner, r);
    // 49 hours on: a contact that saw the move without the cancel follows it
    // (the control); with the cancel in the slot, it refuses it.
    let t = seen + 49 * HOUR;
    let mut contact = sim.d(4).node();
    assert_eq!(
        contact.on_vouched_lookup(owner, &found_before, t),
        Some(rot.body.new)
    );
    assert_eq!(contact.on_vouched_lookup(owner, &found_after, t), None);
}

/// The debug log can tell why a friend's phone follows or not (ADR 0081):
/// each step of a look, and when the next is due, but not every round.
#[test]
fn a_look_for_a_contact_who_moved_says_how_far_it_got() {
    use firl_node::LookStep as S;
    let (sim, rot, _, _) = setup_move();
    let steps = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = steps.clone();
    sim.d(1).set_look_log(std::sync::Arc::new(move |step, n| {
        log.lock().unwrap().push((step, n));
    }));
    let said = || std::mem::take(&mut *steps.lock().unwrap());
    let round = |sim: &Sim| block_on(sim.d(1).directory_round(false));
    round(&sim);
    assert!(matches!(said()[..], [(S::NextLook, Some(1..=72))]));
    round(&sim);
    assert_eq!(said(), [], "nothing new to say");
    // Silent for days, but no move is there yet.
    sim.later(4 * DAY);
    round(&sim);
    assert_eq!(
        said(),
        [
            (S::Looking, Some(1)),
            (S::NoMove, Some(0)),
            (S::NextLook, Some(24))
        ]
    );
    publish_words_move(&sim, &rot);
    sim.later(DAY);
    round(&sim);
    assert_eq!(
        said(),
        [
            (S::Looking, Some(1)),
            (S::MoveFound, Some(1)),
            (S::FirstSeen, None),
            (S::Waiting, Some(48)),
            (S::NextLook, Some(24))
        ]
    );
    // The wait is over, but the new phone left no card to find it by.
    sim.later(3 * DAY);
    round(&sim);
    assert_eq!(
        said(),
        [
            (S::Looking, Some(1)),
            (S::MoveFound, Some(1)),
            (S::NoCard, Some(0)),
            (S::NextLook, Some(24))
        ]
    );
}

/// The world of `setup_move`, with a chat: the owner, phone 1 and phone 4
/// are in one active group, and 1 and 4 are contacts.
fn setup_move_with_chat() -> (Sim, KeyRotation, PublicKey, PublicKey) {
    let (sim, rot, owner, r) = setup_move();
    sim.meet(1, 4);
    block_on(sim.d(0).create_group("us", &[sim.id(1), sim.id(4)])).unwrap();
    sim.settle();
    (sim, rot, owner, r)
}

/// The old phone's warning for a words move shows when it takes effect from
/// its first sight, not from the date in the move (a backdated move), and a
/// move the person kept isn't asked about again on later looks.
#[test]
fn a_kept_words_move_is_not_asked_about_again_and_a_backdated_one_shows_its_real_time() {
    let (sim, rot, owner, r) = setup_move();
    publish_words_move(&sim, &rot);
    // Found two days after it was signed: backdated.
    sim.later(2 * DAY);
    let found = words_slot_now(&sim, owner, r);
    let now = sim.now();
    assert!(sim.d(0).node().on_own_move_found(&found, now).unwrap());
    let view = sim.d(0).node().pending_move_view().unwrap();
    assert!(rot.body.created_at < now, "the move is backdated");
    assert_eq!(
        view.takes_effect_at,
        now + firl_protocol::records::SOCIAL_RECOVERY_DELAY_SECS,
        "counted from when this phone first sees it"
    );
    sim.d(0).node().keep_move().unwrap();
    assert!(sim.d(0).node().pending_move_view().is_none());
    assert!(!sim.d(0).node().on_own_move_found(&found, now).unwrap());
    assert!(sim.d(0).node().pending_move_view().is_none());
}

/// The entry check: the owner's own words fit this setup, wrong ones don't,
/// a wrong count doesn't, and nothing is left waiting afterwards.
#[test]
fn typed_words_are_checked_against_the_setup_and_nothing_is_left_behind() {
    let mut sim = Sim::new();
    for _ in 0..3 {
        sim.phone();
    }
    sim.meet(0, 1);
    let now = sim.now();
    let right = sim.d(0).words_setup(3, 6, now, &owner_chip).unwrap();
    assert_eq!(
        sim.d(0).words_check_fit(&right, &owner_chip).unwrap(),
        Some(true)
    );
    let mut wrong = right.clone();
    wrong[0] = if wrong[0] == "abstract" {
        "absurd"
    } else {
        "abstract"
    }
    .into();
    assert_eq!(
        sim.d(0).words_check_fit(&wrong, &owner_chip).unwrap(),
        Some(false)
    );
    assert_eq!(
        sim.d(0).words_check_fit(&right[..5], &owner_chip).unwrap(),
        Some(false)
    );
    assert!(
        sim.d(0).node().words_key_waits().is_empty(),
        "nothing waits"
    );
    // A chip that never answers: no result, and no check left waiting.
    let id = sim.d(0).node().words_check_begin(&right).unwrap();
    assert!(!id.is_empty());
    assert_eq!(sim.d(0).node().words_check_result(), None);
    sim.d(0).node().words_check_cancel();
    assert!(sim.d(0).node().words_key_waits().is_empty());
}

/// The app is told once when an enrolment asks this phone for its key, so it
/// can make the key under the unlock (ADR 0069). Nothing is reported for a
/// key already made, or for a request that was answered.
#[test]
fn a_friend_is_told_once_when_an_enrolment_asks_for_its_key() {
    use firl_node::watch::{Event, Watcher};
    use firl_protocol::records::{Packet, WordsPurpose};
    let mut sim = Sim::new();
    for _ in 0..3 {
        sim.phone();
    }
    sim.meet(0, 1);
    let mut w = Watcher::new(&mut sim.d(1).node());
    let now = sim.now();
    let owner = sim.id(0);
    let ask = |salt: u8| Packet::WordsKeyAsk {
        purpose: WordsPurpose::Enrol,
        owner,
        salt: vec![salt; 16],
    };
    assert!(w.changes(&mut sim.d(1).node()).is_empty());

    let (first, _) = sim
        .d(1)
        .node()
        .handle(owner, ask(7), now, &mut Vec::new())
        .unwrap();
    assert!(matches!(first, Packet::WordsPending));
    let news = w.changes(&mut sim.d(1).node());
    assert_eq!(news, vec![Event::KeyNeeded]);
    // Looking again with the key still waiting reports nothing new.
    assert!(w.changes(&mut sim.d(1).node()).is_empty());

    // A second enrolment is a new request: told once more.
    let (second, _) = sim
        .d(1)
        .node()
        .handle(owner, ask(8), now, &mut Vec::new())
        .unwrap();
    assert!(matches!(second, Packet::WordsPending));
    assert_eq!(w.changes(&mut sim.d(1).node()), vec![Event::KeyNeeded]);

    // Once both keys are made, nothing is waiting and nothing is reported.
    friend_makes_key(&mut sim, 1);
    assert!(sim.d(1).node().words_key_makes().is_empty());
    assert!(w.changes(&mut sim.d(1).node()).is_empty());
}

/// The hold and the ask with one friend can both run in the same confirmed
/// meeting, inside its five minutes: no protocol rule needs a second meeting
/// (ADR 0069). Each step is still refused outside the window.
#[test]
fn a_friend_is_held_and_asked_in_one_meeting() {
    let mut sim = Sim::new();
    let words = enrol_five(&mut sim);
    sim.d(RECOVERING)
        .node()
        .words_recovery_begin(&words)
        .unwrap();
    open_help(&mut sim, 1, 1);
    meet_now(&sim, RECOVERING, 1);
    let held = block_on(sim.d(RECOVERING).words_meeting_hold()).unwrap();
    let _ = held;
    let before = sim
        .d(RECOVERING)
        .node()
        .words_recovery_progress()
        .unwrap()
        .found;
    let mut tries = 0;
    loop {
        tries += 1;
        assert!(tries < 10, "the ask in the same meeting stalls");
        sim.d(1).words_serve(&friend_chip(1)).unwrap();
        let p = block_on(sim.d(RECOVERING).words_meeting_ask()).unwrap();
        if p.found > before {
            break;
        }
    }
    sim.d(RECOVERING).node().words_meeting_end();
    assert_eq!(
        sim.d(RECOVERING)
            .node()
            .words_recovery_progress()
            .unwrap()
            .found,
        before + 1
    );
}

/// A friend who declines a waiting request drops it, and the owner's next
/// ask for it gets an explicit refusal (ADR 0069). Nothing stays waiting.
#[test]
fn a_declined_request_is_dropped_and_the_owner_is_refused() {
    let mut sim = Sim::new();
    let words = enrol_five(&mut sim);
    sim.d(RECOVERING)
        .node()
        .words_recovery_begin(&words)
        .unwrap();
    open_help(&mut sim, 1, 1);
    meet_now(&sim, RECOVERING, 1);
    block_on(sim.d(RECOVERING).words_meeting_hold()).unwrap();
    // The friend has not unlocked: the request waits on its phone.
    block_on(sim.d(RECOVERING).words_meeting_ask()).unwrap();
    let waiting = sim.d(1).node().words_friend_requests();
    assert_eq!(waiting.len(), 1);
    sim.d(1)
        .node()
        .words_decline_request(&waiting[0].0)
        .unwrap();
    assert!(sim.d(1).node().words_friend_requests().is_empty());
    // Declining again, or an unknown request, is an error and changes nothing.
    assert!(sim
        .d(1)
        .node()
        .words_decline_request(&waiting[0].0)
        .is_err());
    // The owner's next ask is refused, which it sees as an error.
    let refused = block_on(sim.d(RECOVERING).words_meeting_ask());
    assert!(refused.is_err(), "the owner must learn of the refusal");
    sim.d(RECOVERING).node().words_meeting_end();
}

/// A friend who never answers the ask in the meeting: the ask fails with an
/// error the app can show ("touch again"), the count is unchanged, and the
/// words step still ends with the meeting (ADR 0069). The words step can't
/// wait on a phone that's gone: each request is one exchange, and the step
/// closes five minutes after the meeting was confirmed.
#[test]
fn a_friend_that_never_answers_leaves_no_half_made_state() {
    let mut sim = Sim::new();
    let words = enrol_five(&mut sim);
    sim.d(RECOVERING)
        .node()
        .words_recovery_begin(&words)
        .unwrap();
    open_help(&mut sim, 1, 1);
    meet_now(&sim, RECOVERING, 1);
    block_on(sim.d(RECOVERING).words_meeting_hold()).unwrap();
    // The friend drops off the network before the ask.
    sim.lose(1);
    let asked = block_on(sim.d(RECOVERING).words_meeting_ask());
    assert!(asked.is_err(), "an unanswered ask is an error, not a hang");
    let p = sim.d(RECOVERING).node().words_recovery_progress().unwrap();
    assert_eq!(
        p.found, 0,
        "nothing counted for a friend that never answered"
    );
    sim.d(RECOVERING).node().words_meeting_end();
    assert!(sim
        .d(RECOVERING)
        .node()
        .words_meeting_peer(sim.now())
        .is_none());
}

/// A slow friend: its phone is asked before it has unlocked. The ask gives
/// nothing yet and counts nothing; once the friend serves, the next ask
/// counts it exactly once (ADR 0069).
#[test]
fn a_slow_friend_counts_once_when_it_answers_late() {
    let mut sim = Sim::new();
    let words = enrol_five(&mut sim);
    sim.d(RECOVERING)
        .node()
        .words_recovery_begin(&words)
        .unwrap();
    open_help(&mut sim, 1, 1);
    meet_now(&sim, RECOVERING, 1);
    block_on(sim.d(RECOVERING).words_meeting_hold()).unwrap();
    // First ask: the friend hasn't unlocked, so nothing counts.
    block_on(sim.d(RECOVERING).words_meeting_ask()).unwrap();
    assert_eq!(
        sim.d(RECOVERING)
            .node()
            .words_recovery_progress()
            .unwrap()
            .found,
        0
    );
    // Asking again before it answers changes nothing either.
    block_on(sim.d(RECOVERING).words_meeting_ask()).unwrap();
    assert_eq!(
        sim.d(RECOVERING)
            .node()
            .words_recovery_progress()
            .unwrap()
            .found,
        0
    );
    // The friend unlocks and answers; the ask after that counts it once.
    let mut tries = 0;
    loop {
        tries += 1;
        assert!(tries < 10, "the slow friend never answers");
        sim.d(1).words_serve(&friend_chip(1)).unwrap();
        block_on(sim.d(RECOVERING).words_meeting_ask()).unwrap();
        if sim
            .d(RECOVERING)
            .node()
            .words_recovery_progress()
            .unwrap()
            .found
            == 1
        {
            break;
        }
    }
    // Asking again does not count it twice: the share is already in, so the
    // ask is refused and the count stays at one.
    assert!(block_on(sim.d(RECOVERING).words_meeting_ask()).is_err());
    assert_eq!(
        sim.d(RECOVERING)
            .node()
            .words_recovery_progress()
            .unwrap()
            .found,
        1
    );
    sim.d(RECOVERING).node().words_meeting_end();
}

/// K222 (step 1): when a friend stores the new setup's copy, it keeps the old
/// setup's copy for 48 hours, then erases it. The new copy stays.
#[test]
fn a_friend_keeps_the_old_copy_for_the_overlap_then_erases_it() {
    let mut sim = Sim::new();
    let old = enrol_five(&mut sim);
    let old_salt = sim.d(1).node().words_holds_salt(&sim.id(0)).unwrap();
    // The owner replaces the setup and enrols friend 1 again with the new words.
    let now = sim.now();
    let new = sim.d(0).words_setup(5, 6, now, &owner_chip).unwrap();
    assert_ne!(old, new);
    sim.d(0)
        .words_enrol_start(
            sim.id(1),
            &new,
            firl_protocol::records::ExchangeKind::Ecdh,
            &owner_chip,
        )
        .unwrap();
    let mut tries = 0;
    loop {
        tries += 1;
        assert!(tries < 10, "the new enrolment stalls");
        sim.d(1).words_serve(&friend_chip(1)).unwrap();
        if block_on(sim.d(0).words_enrol_step()).unwrap() == firl_node::words::EnrolStep::Stored {
            break;
        }
    }
    let owner = sim.id(0);
    let stored = sim.now();
    let (kept, until) = sim
        .d(1)
        .node()
        .words_overlap(&owner)
        .expect("old copy kept");
    assert_eq!(kept, old_salt, "the old setup's copy is the one kept");
    assert_eq!(until, stored + 48 * 3600);
    assert_ne!(sim.d(1).node().words_holds_salt(&owner).unwrap(), old_salt);
    // Still kept at 47 hours; erased at 48.
    sim.later(47 * 3600);
    sim.d(1).node().words_expire_overlap(sim.now());
    assert!(sim.d(1).node().words_overlap(&owner).is_some());
    sim.later(3600 + 1);
    sim.d(1).node().words_expire_overlap(sim.now());
    assert!(sim.d(1).node().words_overlap(&owner).is_none());
}

/// K222 (step 2): friend 1 is enrolled again with a new setup, so it holds
/// the new copy and keeps the old one for 48 hours. Returns (old, new) salts.
fn replace_setup_for_friend_one(sim: &mut Sim) -> ([u8; 16], [u8; 16]) {
    let old: [u8; 16] = sim
        .d(1)
        .node()
        .words_holds_salt(&sim.id(0))
        .unwrap()
        .try_into()
        .unwrap();
    let now = sim.now();
    let new_words = sim.d(0).words_setup(5, 6, now, &owner_chip).unwrap();
    sim.d(0)
        .words_enrol_start(
            sim.id(1),
            &new_words,
            firl_protocol::records::ExchangeKind::Ecdh,
            &owner_chip,
        )
        .unwrap();
    let mut tries = 0;
    loop {
        tries += 1;
        assert!(tries < 10, "the new enrolment stalls");
        sim.d(1).words_serve(&friend_chip(1)).unwrap();
        if block_on(sim.d(0).words_enrol_step()).unwrap() == firl_node::words::EnrolStep::Stored {
            break;
        }
    }
    let new: [u8; 16] = sim
        .d(1)
        .node()
        .words_holds_salt(&sim.id(0))
        .unwrap()
        .try_into()
        .unwrap();
    assert_ne!(old, new);
    (old, new)
}

/// A hold ask to friend 1 for `salt` (`None` = newest), with the help screen
/// open until `until`.
fn hold_ask_to_friend_one(
    sim: &mut Sim,
    salt: Option<[u8; 16]>,
    until: u64,
) -> firl_protocol::records::Packet {
    let owner = sim.id(0);
    let now = sim.now();
    sim.d(1).node().words_open_help(owner, until);
    sim.d(1).node().words_on_hold_ask(owner, salt, now)
}

#[test]
fn the_hold_ask_names_the_setup_and_the_answer_names_the_kept_one() {
    use firl_protocol::records::Packet;
    let mut sim = Sim::new();
    enrol_five(&mut sim);
    let (old, new) = replace_setup_for_friend_one(&mut sim);
    let until = sim.now() + 3600;
    // The newest copy, and the previous setup it still keeps.
    let Packet::WordsHoldAnswer { salt, older, .. } = hold_ask_to_friend_one(&mut sim, None, until)
    else {
        panic!("the newest copy should be answered");
    };
    assert_eq!(salt, new);
    assert_eq!(older.expect("the previous setup is named").salt, old);
    // Asked by salt: the previous setup's copy, then the newest's.
    let Packet::WordsHoldAnswer { salt, older, .. } =
        hold_ask_to_friend_one(&mut sim, Some(old), until)
    else {
        panic!("the kept copy should be answered by its salt");
    };
    assert_eq!(salt, old);
    assert!(
        older.is_none(),
        "only the newest answer names an older setup"
    );
    let Packet::WordsHoldAnswer { salt, .. } = hold_ask_to_friend_one(&mut sim, Some(new), until)
    else {
        panic!("the newest copy should be answered by its salt");
    };
    assert_eq!(salt, new);
    // Any other salt is refused.
    assert!(matches!(
        hold_ask_to_friend_one(&mut sim, Some([9; 16]), until),
        Packet::Refused
    ));
}

#[test]
fn the_new_phone_keeps_the_older_setup_the_friend_names() {
    let mut sim = Sim::new();
    enrol_five(&mut sim);
    let (old, new) = replace_setup_for_friend_one(&mut sim);
    let until = sim.now() + 3600;
    let answer = hold_ask_to_friend_one(&mut sim, None, until);
    sim.d(0)
        .node()
        .words_on_hold_answer(sim.id(1), answer)
        .unwrap();
    let peer = sim.id(1);
    let kept_salt = sim
        .d(0)
        .node()
        .words_hold_older(&peer)
        .expect("the older setup is kept as a fact")
        .salt;
    assert_eq!(kept_salt, old);
    assert_ne!(kept_salt, new);
}

#[test]
fn a_forged_older_setup_is_not_kept_and_the_newest_answer_still_stands() {
    use firl_protocol::records::{OlderSetup, Packet};
    let mut sim = Sim::new();
    enrol_five(&mut sim);
    let (old, _new) = replace_setup_for_friend_one(&mut sim);
    let until = sim.now() + 3600;
    let Packet::WordsHoldAnswer {
        owner,
        kind,
        salt,
        needed,
        recovery_key,
        cert,
        older,
    } = hold_ask_to_friend_one(&mut sim, None, until)
    else {
        panic!("the newest copy should be answered");
    };
    let older = older.expect("the friend names the old setup");
    // The old setup's R is swapped for someone else's: its cert no longer names it.
    let forged = OlderSetup {
        recovery_key: sim.id(4),
        ..older.clone()
    };
    let answer = Packet::WordsHoldAnswer {
        owner,
        kind,
        salt,
        needed,
        recovery_key,
        cert,
        older: Some(forged),
    };
    let facts = sim.d(0).node().words_on_hold_answer(sim.id(1), answer);
    assert!(facts.is_ok(), "the newest answer still counts");
    assert!(sim.d(0).node().words_hold_older(&sim.id(1)).is_none());
    assert_eq!(older.salt, old);
}

#[test]
fn a_kept_setup_is_refused_after_48_hours_and_the_newest_stands() {
    use firl_protocol::records::Packet;
    let mut sim = Sim::new();
    enrol_five(&mut sim);
    let (old, new) = replace_setup_for_friend_one(&mut sim);
    // 48 hours later, the previous copy is over (not yet erased: no expiry run).
    sim.later(48 * 3600);
    let until = sim.now() + 3600;
    assert!(matches!(
        hold_ask_to_friend_one(&mut sim, Some(old), until),
        Packet::Refused
    ));
    let Packet::WordsHoldAnswer { salt, older, .. } = hold_ask_to_friend_one(&mut sim, None, until)
    else {
        panic!("the newest copy should still be answered");
    };
    assert_eq!(salt, new);
    assert!(older.is_none(), "an over setup is not named");
}

#[test]
fn an_ask_for_the_kept_setup_waits_for_its_own_unlock_then_is_refused_after_48_hours() {
    use firl_protocol::records::ExchangeKind;
    use firl_protocol::records::{Packet, WordsPurpose};
    let mut sim = Sim::new();
    let words = enrol_five(&mut sim);
    let (old, _new) = replace_setup_for_friend_one(&mut sim);
    let owner = sim.id(0);
    let canonical = firl_crypto::words::canonical_words(&words).unwrap();
    let point = firl_crypto::words_protocol::owner_blind(&canonical, &old, &[3; 32])
        .unwrap()
        .point
        .to_vec();
    let now = sim.now();
    sim.d(1).node().words_open_help(owner, now + 3600);
    // The ask for the kept setup is queued for the person's unlock; nothing
    // is answered until they unlock it.
    let answer = sim.d(1).node().words_on_ask(
        owner,
        WordsPurpose::Recover,
        owner,
        ExchangeKind::Ecdh,
        point.clone(),
        old,
        now,
    );
    assert!(matches!(answer, Ok(Packet::WordsPending)));
    let requests = sim.d(1).node().words_friend_requests();
    assert_eq!(
        requests.len(),
        1,
        "the kept setup's ask waits for the unlock"
    );
    // After 48 hours the same ask is refused, and nothing new is queued.
    sim.later(48 * 3600);
    sim.d(1).node().words_open_help(owner, sim.now() + 3600);
    let later = sim.d(1).node().words_on_ask(
        owner,
        WordsPurpose::Recover,
        owner,
        ExchangeKind::Ecdh,
        point,
        old,
        sim.now(),
    );
    assert!(matches!(later, Ok(Packet::Refused)));
}

/// K222 (step 3): a friend that names a made-up salt for the owner's real
/// setup is kept apart. It doesn't block the honest friends, who finish.
#[test]
fn a_liar_with_a_made_up_salt_does_not_block_the_honest_friends() {
    use firl_protocol::records::Packet;
    let mut sim = Sim::new();
    let words = enrol_five(&mut sim);
    sim.d(RECOVERING)
        .node()
        .words_recovery_begin(&words)
        .unwrap();
    open_help(&mut sim, 1, 5);
    // Friend 3 answers first with a made-up salt for the same setup.
    let Packet::WordsHoldAnswer {
        owner,
        kind,
        needed,
        recovery_key,
        cert,
        ..
    } = real_hold(&mut sim, 3)
    else {
        panic!("the friend should answer");
    };
    let lie = Packet::WordsHoldAnswer {
        owner,
        kind,
        salt: [9; 16],
        needed,
        recovery_key,
        cert,
        older: None,
    };
    sim.d(RECOVERING)
        .node()
        .words_on_hold_answer(sim.id(3), lie)
        .expect("a disagreeing copy is kept apart, not refused");
    // The honest friends 1, 2 and 4 finish the recovery without friend 3.
    hold(&mut sim, 1, 2);
    hold(&mut sim, 4, 4);
    ask_friends(&mut sim, 1, 2).unwrap();
    ask_friends(&mut sim, 4, 4).unwrap();
    let progress = sim.d(RECOVERING).node().words_recovery_progress().unwrap();
    assert_eq!(progress.found, 3);
    assert!(sim.d(RECOVERING).node().words_recovery_check().is_ok());
}

/// K222 (step 3): the blinded point depends on the setup's salt, so asking
/// under two setups gives a guesser no shortcut: each setup's point is its own.
#[test]
fn the_same_words_blind_to_different_points_under_two_setups() {
    let words =
        firl_crypto::words::canonical_words(&["one".into(), "two".into(), "three".into()]).unwrap();
    let r = [5u8; 32];
    let a = firl_crypto::words_protocol::owner_blind(&words, &[1; 16], &r).unwrap();
    let b = firl_crypto::words_protocol::owner_blind(&words, &[2; 16], &r).unwrap();
    assert_ne!(a.point, b.point);
}

/// The group-wait read (ADR 0069, K220): with no words move in a group, it
/// shows none. The waiting cases are covered on the K220 probe branch, which
/// posts the move straight into the group. Reads state only.
#[test]
fn a_group_with_no_words_move_shows_no_wait() {
    use firl_node::WordsWait;
    let (sim, _rot, _owner, _r) = setup_move_with_chat();
    let g = *sim.d(1).node().groups().next().unwrap().0;
    assert_eq!(sim.d(1).node().group_words_wait(g), WordsWait::None);
    assert_eq!(
        sim.d(2).node().group_words_wait(g),
        WordsWait::NotInGroup,
        "a phone that isn't in the group knows nothing"
    );
}
