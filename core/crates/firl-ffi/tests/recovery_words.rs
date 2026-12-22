//! Words-and-friends recovery on a new phone (ADR 0069): the owner sets up
//! with five friends, then a new phone recovers with the words, meeting three
//! of them in person one at a time. Software keys stand in for the hardware
//! (dev build: attestation is skipped).

mod common;

use common::{connect, meet, open, pump, SoftKey};
use firl_ffi::{FirlError, FriendKey, RecoveryAnswer, WordsRecoveryState, WordsShape, WordsState};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn attach(node: &firl_ffi::FirlNode) -> Arc<SoftKey> {
    let key = Arc::new(SoftKey::default());
    node.attach_friend_key(key.clone() as Arc<dyn FriendKey>);
    key
}

/// Meets in person by touch: the hold step and the asks run in this meeting.
async fn touch_meet(a: &firl_ffi::FirlNode, b: &firl_ffi::FirlNode) {
    connect(a, b);
    let (ta, tb) = (a.touch_offer().unwrap(), b.touch_offer().unwrap());
    let va = a.touched(tb).await.unwrap();
    let vb = b.touched(ta).await.unwrap();
    assert!(va.is_some() != vb.is_some(), "exactly one dials");
    let ra = a.confirm_meeting().await.unwrap();
    let rb = b.confirm_meeting().await.unwrap();
    assert!(ra.is_some() || rb.is_some(), "both confirmed: met");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_phone_recovers_with_three_of_five_friends() {
    let dirs: Vec<_> = (0..7).map(|_| tempfile::tempdir().unwrap()).collect();
    let mut phones = Vec::new();
    for dir in &dirs {
        let (node, log) = open(dir).await;
        let key = attach(&node);
        tokio::spawn(pump(node.clone(), key));
        phones.push((node, log));
    }
    let owner = phones[0].0.clone();
    let newphone = phones[6].0.clone();
    let owner_id = owner.me().id;

    // The owner sets up with five friends, all enrolled.
    owner
        .set_words_shape(WordsShape {
            friends_chosen: 5,
            word_count: 6,
        })
        .unwrap();
    let words = owner.begin_words_setup().unwrap();
    for (i, (friend, _)) in phones.iter().enumerate().take(6).skip(1) {
        meet(&owner, friend, i).await;
        owner
            .enrol_friend(friend.me().id, words.clone())
            .await
            .unwrap();
    }
    assert_eq!(owner.words_status().state, WordsState::Ready);

    // The new phone starts with the words, and no friend is met yet.
    newphone.start_words_recovery(words.clone()).unwrap();
    assert_eq!(newphone.words_recovery_status().found, 0);
    let stranger = phones[1].0.me().id;
    assert!(matches!(
        newphone.ask_friend_for_recovery(stranger.clone()).await,
        Err(FirlError::NotFound)
    ));

    // Three friends, each met in person and asked in that meeting.
    for (i, phone) in (1..=3).zip(&phones[1..=3]) {
        let friend = &phone.0;
        friend.open_help_for(owner_id.clone()).unwrap();
        touch_meet(&newphone, friend).await;
        newphone.recovery_hold_in_meeting().await.unwrap();
        let friend_id = friend.me().id;
        let end = Instant::now() + Duration::from_secs(120);
        loop {
            match newphone
                .ask_friend_for_recovery(friend_id.clone())
                .await
                .unwrap()
            {
                RecoveryAnswer::Found { found } => {
                    assert_eq!(found as usize, i);
                    break;
                }
                RecoveryAnswer::Waiting => {
                    assert!(Instant::now() < end, "friend {i} didn't answer");
                    tokio::time::sleep(Duration::from_millis(300)).await;
                }
            }
        }
    }
    let status = newphone.words_recovery_status();
    assert_eq!(status.found, 3);
    assert_eq!(status.needed, 3);
    assert_eq!(status.state, WordsRecoveryState::Ready);

    // The secret rebuilds and checks against the recovery key; the move is signed.
    newphone.finish_words_recovery().await.unwrap();
    // The move is signed and waits 48 hours: the status says when they end.
    let waiting = newphone.words_recovery_status();
    assert_eq!(waiting.state, WordsRecoveryState::Finished);
    let ends = waiting.wait_ends_at.expect("the wait has an end");
    let now = (firl_node::driver::system_clock())();
    assert!(ends >= now + 47 * 3600 && ends <= now + 48 * 3600 + 60);
}

/// The entry screens check each typed word against the 2,048 words: a word
/// that isn't one is named, and the set is complete only with every word.
#[test]
fn typed_words_are_checked_against_the_2048_word_list() {
    use firl_ffi::check_secret_words;
    let check = check_secret_words(vec!["abandon".into(), "zzzz".into()], 2);
    assert_eq!(check.unknown, vec![2]);
    assert!(!check.complete);
    let check = check_secret_words(vec!["abandon".into(), "zoo".into()], 2);
    assert!(check.unknown.is_empty());
    assert!(check.complete);
    assert!(!check_secret_words(vec!["abandon".into()], 2).complete);
}
