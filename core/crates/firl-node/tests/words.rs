//! Words-and-friends recovery (ADR 0069), owner and friends in the simulator:
//! setup, enrolment one friend at a time, the secret erased at five.

mod amigos_world;

use amigos_world::*;
use firl_crypto::words_protocol::friend_answer;
use firl_node::NodeError;
use p256::Scalar;

/// The owner's chip HMAC, a stand-in for the Keystore key in tests.
fn owner_chip(input: &[u8]) -> [u8; 32] {
    firl_crypto::hash(&[b"test owner chip", input])
}

/// Friend `i`'s chip: its agreement key, a fixed scalar per friend in tests.
fn friend_chip(i: usize) -> impl Fn(&[u8]) -> Result<[u8; 32], NodeError> {
    move |point: &[u8]| {
        friend_answer(&Scalar::from(100 + i as u64), point)
            .map_err(|_| NodeError::Recovery("bad point"))
    }
}

fn words6() -> Vec<String> {
    ["abandon", "ability", "able", "about", "above", "absent"]
        .iter()
        .map(|w| w.to_string())
        .collect()
}

#[test]
fn friends_enrol_one_at_a_time_and_the_secret_is_erased_at_five() {
    let mut sim = Sim::new();
    for _ in 0..6 {
        sim.phone(false);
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
            .words_enrol_start(sim.id(i), &words, &owner_chip)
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
        sim.phone(false);
    }
    sim.meet(0, 1);
    let now = sim.now();
    sim.d(0).words_setup(3, 6, now, &owner_chip).unwrap();
    let mut wrong = words6();
    wrong[5] = "abstract".into();
    assert!(sim
        .d(0)
        .words_enrol_start(sim.id(1), &wrong, &owner_chip)
        .is_err());
}

#[test]
fn only_a_contact_can_be_enrolled() {
    let mut sim = Sim::new();
    for _ in 0..3 {
        sim.phone(false);
    }
    sim.meet(0, 1);
    let now = sim.now();
    let words = sim.d(0).words_setup(3, 6, now, &owner_chip).unwrap();
    assert!(sim
        .d(0)
        .words_enrol_start(sim.id(2), &words, &owner_chip)
        .is_err());
}

#[test]
fn a_friend_stores_only_a_copy_from_a_contact() {
    let mut sim = Sim::new();
    for _ in 0..3 {
        sim.phone(false);
    }
    sim.meet(0, 1);
    assert!(!sim.d(2).node().words_holds(&sim.id(0)));
}

/// Enrols five friends under `words` (the setup of the recovery tests).
fn enrol_five(sim: &mut Sim) -> Vec<String> {
    for _ in 0..6 {
        sim.phone(false);
    }
    for i in 1..=5 {
        sim.meet(0, i);
    }
    let now = sim.now();
    let words = sim.d(0).words_setup(5, 6, now, &owner_chip).unwrap();
    for i in 1..=5 {
        sim.d(0)
            .words_enrol_start(sim.id(i), &words, &owner_chip)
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

/// Asks friends `from..=to` for their shares until each has answered; the
/// friends' persons unlock on every round.
fn ask_friends(sim: &mut Sim, from: usize, to: usize) -> Result<(), NodeError> {
    for i in from..=to {
        let mut tries = 0;
        loop {
            tries += 1;
            assert!(tries < 10, "recovery from friend {i} stalls");
            sim.d(i).words_serve(&friend_chip(i)).unwrap();
            let before = sim.d(0).node().words_recovery_progress().unwrap().found;
            let p = block_on(sim.d(0).words_recovery_ask_friend(sim.id(i)))?;
            if p.found > before {
                break;
            }
        }
    }
    Ok(())
}

#[test]
fn three_of_five_friends_rebuild_the_secret_and_the_check_passes() {
    let mut sim = Sim::new();
    let words = enrol_five(&mut sim);
    let (r, salt) = sim.d(0).node().words_recovery_facts().unwrap();
    let owner = sim.id(0);
    let now = sim.now();
    for i in 1..=5 {
        sim.d(i).node().words_open_help(now + 3600);
    }
    sim.d(0)
        .node()
        .words_recovery_begin(owner, salt, r, 3, &words)
        .unwrap();
    ask_friends(&mut sim, 1, 3).unwrap();
    assert_eq!(
        sim.d(0).node().words_recovery_progress().unwrap().found,
        3,
        "three of five found"
    );
    sim.d(0).node().words_recovery_check().unwrap();
    assert!(
        sim.d(0).node().words_recovery_progress().is_none(),
        "the recovery is erased once it is checked"
    );
}

#[test]
fn wrong_words_fail_the_check_and_erase_the_recovery() {
    let mut sim = Sim::new();
    let words = enrol_five(&mut sim);
    let (r, salt) = sim.d(0).node().words_recovery_facts().unwrap();
    let owner = sim.id(0);
    let now = sim.now();
    for i in 1..=5 {
        sim.d(i).node().words_open_help(now + 3600);
    }
    let mut wrong = words.clone();
    wrong[5] = "abstract".into();
    sim.d(0)
        .node()
        .words_recovery_begin(owner, salt, r, 3, &wrong)
        .unwrap();
    ask_friends(&mut sim, 1, 3).unwrap();
    assert!(sim.d(0).node().words_recovery_check().is_err());
    assert!(sim.d(0).node().words_recovery_progress().is_none());
}

#[test]
fn a_friend_answers_a_recovery_only_while_help_is_open() {
    let mut sim = Sim::new();
    let words = enrol_five(&mut sim);
    let (r, salt) = sim.d(0).node().words_recovery_facts().unwrap();
    let owner = sim.id(0);
    sim.d(0)
        .node()
        .words_recovery_begin(owner, salt, r, 3, &words)
        .unwrap();
    // No help screen open on the friends' phones: the ask is refused.
    let ask = sim.d(0).node().words_recovery_ask(sim.id(1)).unwrap();
    let answer = sim.d(1).node().words_on_ask(
        sim.id(0),
        firl_protocol::records::WordsPurpose::Recover,
        owner,
        match &ask {
            firl_protocol::records::Packet::WordsAsk { point, .. } => point.clone(),
            _ => unreachable!(),
        },
        sim.now(),
    );
    assert!(matches!(
        answer.unwrap(),
        firl_protocol::records::Packet::Refused
    ));
}
