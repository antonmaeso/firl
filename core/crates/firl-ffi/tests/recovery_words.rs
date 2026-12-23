//! Words-and-friends recovery on a new phone (ADR 0069): the owner sets up
//! with five friends, then a new phone recovers with the words, meeting three
//! of them in person one at a time. Software keys stand in for the hardware
//! (dev build: attestation is skipped).

mod common;

use common::{connect, meet, open, pump, SoftKey};
use firl_ffi::{
    FirlError, FirlNode, FriendKey, KeyError, KeyOp, KeyOpResult, RecoveryAnswer,
    SavedRecoveryProblem, WordsRecoveryState, WordsShape, WordsState,
};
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
    for (i, (friend, _)) in phones.iter().enumerate().take(4).skip(1) {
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

/// A phone whose app can be closed and opened again on the same folder.
async fn open_app(dir: &tempfile::TempDir) -> (Arc<FirlNode>, tokio::task::JoinHandle<()>) {
    let folder = dir.path().to_str().unwrap().to_string();
    let node = FirlNode::open_dev(folder, None, false).await.unwrap();
    let key = attach(&node);
    node.start(Arc::new(common::Log::default()));
    let app = tokio::spawn(pump(node.clone(), key));
    (node, app)
}

/// What the app does in one friend's meeting: hold, ask until the friend has
/// unlocked, then end the meeting.
async fn friend_helps(newphone: &FirlNode, friend: &FirlNode, owner_id: &str) {
    friend.open_help_for(owner_id.to_string()).unwrap();
    touch_meet(newphone, friend).await;
    newphone.recovery_hold_in_meeting().await.unwrap();
    let end = Instant::now() + Duration::from_secs(60);
    while newphone.recovery_ask_in_meeting().await.unwrap() == RecoveryAnswer::Waiting {
        assert!(Instant::now() < end, "the friend didn't answer");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    newphone.words_meeting_end();
    assert!(
        newphone.recovery_ask_in_meeting().await.is_err(),
        "nothing more is asked once the meeting is over"
    );
}

/// The three-phone test (dev builds): one owner, two friends, both needed. The
/// new phone's app is closed between the friends, and resumes without the words.
#[tokio::test(flavor = "multi_thread")]
async fn two_friends_recover_a_phone_that_was_closed_in_between() {
    let dirs: Vec<_> = (0..4).map(|_| tempfile::tempdir().unwrap()).collect();
    let (owner, _a) = open_app(&dirs[0]).await;
    let (bo, _b) = open_app(&dirs[1]).await;
    let (cy, _c) = open_app(&dirs[2]).await;
    let owner_id = owner.me().id;
    owner
        .set_words_shape(WordsShape {
            friends_chosen: 2,
            word_count: 6,
        })
        .unwrap();
    let words = owner.begin_words_setup().unwrap();
    for (i, friend) in [&bo, &cy].into_iter().enumerate() {
        meet(&owner, friend, i + 1).await;
        owner
            .enrol_friend(friend.me().id, words.clone())
            .await
            .unwrap();
    }
    assert_eq!(owner.words_status().state, WordsState::Ready);
    // The friends get the owner's recovery cert in the background: without it
    // they could never follow the move. Then the owner's phone is gone.
    let end = Instant::now() + Duration::from_secs(90);
    while owner.words_status().contacts_without_cert > 0 {
        assert!(Instant::now() < end, "a friend never got the cert");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    owner.stop().await;

    let (newphone, app) = open_app(&dirs[3]).await;
    assert!(
        newphone.resume_words_recovery().is_err(),
        "nothing saved yet"
    );
    newphone.start_words_recovery(words).unwrap();
    assert_eq!(
        newphone.words_recovery_status().state,
        WordsRecoveryState::Collecting
    );
    // 🔒 A friend whose person hasn't picked who they help says nothing.
    touch_meet(&newphone, &bo).await;
    assert!(newphone.recovery_hold_in_meeting().await.is_err());
    friend_helps(&newphone, &bo, &owner_id).await;
    let status = newphone.words_recovery_status();
    assert_eq!((status.found, status.needed), (1, 2));

    // Saved, closed, opened again.
    newphone.save_words_recovery().unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    app.abort();
    let _ = app.await;
    newphone.stop().await;
    drop(newphone);
    let (newphone, _d) = open_app(&dirs[3]).await;
    assert_eq!(
        newphone.words_recovery_status().state,
        WordsRecoveryState::NotStarted
    );
    newphone.resume_words_recovery().unwrap();
    let end = Instant::now() + Duration::from_secs(20);
    while newphone.words_recovery_status().state == WordsRecoveryState::NotStarted {
        assert!(Instant::now() < end, "not resumed");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(newphone.words_recovery_status().found, 1);
    // It listens on a new address; with no relay here, tell the first friend.
    connect(&newphone, &bo);

    friend_helps(&newphone, &cy, &owner_id).await;
    assert_eq!(
        newphone.words_recovery_status().state,
        WordsRecoveryState::Ready
    );
    newphone.finish_words_recovery().await.unwrap();
    assert_eq!(
        newphone.words_recovery_status().state,
        WordsRecoveryState::Finished
    );

    // The friends find the move in the directory (a local one here), and their
    // 48 hours start when they first see it. The dev clock moves a day at a
    // time, as a tester does; the rule itself is never shortened.
    let dht = mainline::Testnet::builder(10)
        .bind_address(std::net::Ipv4Addr::LOCALHOST)
        .build()
        .unwrap();
    for phone in [&newphone, &bo, &cy] {
        phone.use_directory(dht.bootstrap.clone());
    }
    let new_id = newphone.me().id;
    let started = Instant::now();
    let follows = |p: &FirlNode| {
        let c = p.contacts();
        c.iter().any(|x| x.id == new_id) && c.iter().all(|x| x.id != owner_id)
    };
    let mut days = 0;
    while !(follows(&bo) && follows(&cy)) {
        assert!(
            started.elapsed() < Duration::from_secs(400),
            "after {days} days: bo {}, cy {}",
            follows(&bo),
            follows(&cy)
        );
        // One clock for every phone in this process. Contacts look for someone
        // silent for three days, about once a minute; 48 hours after they first
        // see the move, they follow it.
        newphone.move_clock_on(96);
        days += 4;
        let look = Instant::now();
        while look.elapsed() < Duration::from_secs(70) && !(follows(&bo) && follows(&cy)) {
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }
    assert!(days >= 8, "nobody follows before their 48 hours");
}

/// A key port that only notes what it was asked: the test answers by hand.
#[derive(Default)]
struct NotedKey(std::sync::Mutex<Vec<String>>);

impl FriendKey for NotedKey {
    fn create_keys(&self) -> Result<(), KeyError> {
        Ok(())
    }
    fn public_key(&self) -> Result<Vec<u8>, KeyError> {
        Err(KeyError::Unavailable)
    }
    fn start_op(&self, request_id: String, _op: KeyOp) {
        self.0.lock().unwrap().push(request_id);
    }
}

/// The chip answers in the background, so a saved recovery that won't open
/// (here: the phone's key is another one) is told in the status. It stays
/// saved until the person starts again.
#[tokio::test(flavor = "multi_thread")]
async fn a_saved_recovery_that_wont_open_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let (phone, _log) = open(&dir).await;
    let key = Arc::new(NotedKey::default());
    phone.attach_friend_key(key.clone() as Arc<dyn FriendKey>);
    let answer = |byte: u8| {
        let request_id = key.0.lock().unwrap().pop().expect("the chip was asked");
        phone.finish_key_op(KeyOpResult {
            request_id,
            output: vec![byte; 32],
            error: None,
        });
    };
    let words = ["abandon", "ability", "able", "about", "above", "absent"].map(String::from);
    phone.start_words_recovery(words.to_vec()).unwrap();
    phone.save_words_recovery().unwrap();
    answer(1);
    phone.resume_words_recovery().unwrap();
    assert_eq!(phone.words_recovery_status().saved_problem, None);
    answer(2);
    assert_eq!(
        phone.words_recovery_status().saved_problem,
        Some(SavedRecoveryProblem::Damaged)
    );
    // Still saved: the right key opens it, and the problem is gone.
    phone.resume_words_recovery().unwrap();
    assert_eq!(phone.words_recovery_status().saved_problem, None);
    answer(1);
    assert_eq!(phone.words_recovery_status().saved_problem, None);
    // Starting again erases it.
    phone.cancel_words_recovery();
    assert!(phone.resume_words_recovery().is_err(), "nothing saved");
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

/// Changing friends (ADR 0069) goes back only to a setup that worked: the
/// first one has none, and says so. Starting over can change the shape.
#[tokio::test(flavor = "multi_thread")]
async fn a_first_setup_has_nothing_to_go_back_to() {
    let dir = tempfile::tempdir().unwrap();
    let (phone, _log) = open(&dir).await;
    let key = attach(&phone);
    tokio::spawn(pump(phone.clone(), key));
    let shape = |friends_chosen, word_count| WordsShape {
        friends_chosen,
        word_count,
    };
    for wanted in [shape(5, 6), shape(3, 4)] {
        phone.set_words_shape(wanted).unwrap();
        let words = phone.begin_words_setup().unwrap();
        assert_eq!(words.len(), wanted.word_count as usize);
        let end = Instant::now() + Duration::from_secs(30);
        while phone.words_status().state != WordsState::Enrolling {
            assert!(Instant::now() < end, "the chip sealed the setup");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let status = phone.words_status();
        assert_eq!((status.shape, status.replacing), (wanted, false));
    }
    assert!(!phone.words_status().replacing);
}
