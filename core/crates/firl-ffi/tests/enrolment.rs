//! Words-and-friends setup through the app's calls (ADR 0069): the owner
//! makes the words, enrols three friends one at a time, and finishes.

mod common;

use common::{meet, open};
use firl_ffi::{WordsShape, WordsState};

#[tokio::test(flavor = "multi_thread")]
async fn the_owner_enrols_three_friends_and_finishes() {
    let dirs: Vec<_> = (0..4).map(|_| tempfile::tempdir().unwrap()).collect();
    let mut phones = Vec::new();
    for dir in &dirs {
        phones.push(open(dir).await);
    }
    let owner = phones[0].0.clone();
    // Shape: friends and words are checked before anything is made.
    assert!(owner
        .set_words_shape(WordsShape {
            friends_chosen: 2,
            word_count: 6
        })
        .is_err());
    assert!(owner
        .set_words_shape(WordsShape {
            friends_chosen: 3,
            word_count: 11
        })
        .is_err());
    owner
        .set_words_shape(WordsShape {
            friends_chosen: 3,
            word_count: 6,
        })
        .unwrap();
    assert_eq!(owner.words_status().state, WordsState::NotSetUp);
    let words = owner.begin_words_setup().unwrap();
    assert_eq!(words.len(), 6);

    let owner_id = owner.me().id;
    for (i, (friend, _)) in phones.iter().enumerate().skip(1) {
        meet(&owner, friend, i).await;
        let friend_id = friend.me().id;
        // The friend's challenge is fixed by the owner and the setup's salt.
        assert!(friend
            .words_key_challenge(owner_id.clone(), vec![1; 15])
            .is_err());
        owner.enrol_friend(friend_id, words.clone()).await.unwrap();
        assert_eq!(owner.words_status().friends_enrolled as usize, i);
    }
    // Three of three chosen: enrolment ends by itself (ADR 0069).
    let status = owner.words_status();
    assert_eq!(status.friends_enrolled, 3);
    assert_eq!(status.state, WordsState::Ready);

    // Finishing again is harmless.
    owner.finish_enrolment().await.unwrap();
    assert_eq!(owner.words_status().state, WordsState::Ready);
}
