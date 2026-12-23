//! Recovery through the app's calls (roadmap 3.2): words made once, checked
//! word by word, a new phone recovering through a directory (a local
//! Mainline DHT), found by a friend's background work.

use firl_ffi::{
    check_secret_words, Event, EventListener, FirlNode, FriendKey, RecoveryAnswer,
    WordsRecoveryState, WordsShape, WordsState,
};

#[path = "common/mod.rs"]
mod common;

/// A soft friend key on this phone, so a words setup can start.
fn attach_soft_key(node: &FirlNode) -> Arc<SoftKey> {
    let key = Arc::new(SoftKey::default());
    node.attach_friend_key(key.clone() as Arc<dyn FriendKey>);
    key
}
use common::{pump, SoftKey};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Log(Mutex<Vec<Event>>);

impl EventListener for Log {
    fn on_event(&self, event: Event) {
        self.0.lock().unwrap().push(event);
    }
}

async fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(120);
    while !done() {
        assert!(Instant::now() < end, "no {what}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

async fn open(dir: &tempfile::TempDir, bootstrap: &[String]) -> (Arc<FirlNode>, Arc<Log>) {
    let folder = dir.path().to_str().unwrap().to_string();
    let node = FirlNode::open_dev(folder, None, false).await.unwrap();
    if !bootstrap.is_empty() {
        node.use_directory(bootstrap.to_vec());
        wait_for("the directory", || node.recovery().has_directory).await;
    }
    let log = Arc::new(Log::default());
    node.start(log.clone());
    (node, log)
}

fn connect(a: &FirlNode, b: &FirlNode) {
    a.reach_directly(b.local_address().unwrap()).unwrap();
    b.reach_directly(a.local_address().unwrap()).unwrap();
}

/// Words setup (ADR 0069) makes the words, and typed words are checked word
/// by word; a recovery needs valid words and a directory. Moved from the
/// 24-word path (the 24-word path was removed). Not moved: the check that a
/// setup is refused once a friend may hold the words; the words path has no
/// such refusal to test (see the joint-review list).
#[tokio::test(flavor = "multi_thread")]
async fn words_setup_makes_and_checks_the_words() {
    let dir = tempfile::tempdir().unwrap();
    let (a, _) = open(&dir, &[]).await;
    let _key = attach_soft_key(&a);
    assert_eq!(a.words_status().state, WordsState::NotSetUp);
    a.set_words_shape(WordsShape {
        friends_chosen: 3,
        word_count: 6,
    })
    .unwrap();
    let words = a.begin_words_setup().unwrap();
    assert_eq!(words.len(), 6);
    // The setup shows as started only once a friend is enrolled.
    assert_eq!(a.words_status().state, WordsState::NotSetUp);
    // Nobody has them yet: a new setup replaces them.
    let words = a.begin_words_setup().unwrap();
    assert_eq!(words.len(), 6);
    let typed = words.clone();
    let check = check_secret_words(typed.clone(), 6);
    assert_eq!(
        (check.wanted, check.unknown.len(), check.complete),
        (6, 0, true)
    );
    let typo = check_secret_words(
        vec![
            words[0].clone(),
            words[1].clone(),
            words[2].clone(),
            words[3].clone(),
            words[4].clone(),
            "zzz".into(),
        ],
        6,
    );
    assert_eq!((typo.unknown, typo.complete), (vec![6], false));
    // A short entry is not complete either.
    let short = check_secret_words(words[..5].to_vec(), 6);
    assert!(!short.complete);

    // A phone with no directory yet, starting a recovery.
    let new = tempfile::tempdir().unwrap();
    let (n, _) = open(&new, &[]).await;
    // GAP (joint review): the words path's start doesn't refuse a phone with
    // no directory; the 24-word path did. Not asserted here.
    let started = n.start_words_recovery(typed.clone());
    // 🔒 Errors never hold the words.
    if let Err(e) = &started {
        let shown = format!("{e:?}");
        for w in &words {
            assert!(!shown.contains(&format!(" {w} ")), "{shown}");
        }
    }
    a.stop().await;
    n.stop().await;
}

/// Roadmap 3.2: a phone restored from the words through the app's calls is
/// found by a friend's background work, through the directory alone. Words
/// path (ADR 0069): three friends are enrolled, and the new phone meets each
/// of them in person to get its share; then the move is signed and it waits
/// 48 hours, which the test moves on with the dev clock.
#[tokio::test(flavor = "multi_thread")]
async fn a_recovered_phone_is_found_by_a_friends_background_work() {
    let dht = mainline::Testnet::builder(10)
        .bind_address(std::net::Ipv4Addr::LOCALHOST)
        .build()
        .unwrap();
    let boot = dht.bootstrap.clone();
    let dirs: Vec<_> = (0..5).map(|_| tempfile::tempdir().unwrap()).collect();
    // a: the owner. b, c, d: friends (b is the chat-mate). dn: the new phone.
    let (a, _) = open_pumped(&dirs[0], &boot).await;
    let (b, _) = open_pumped(&dirs[1], &boot).await;
    let (c, _) = open_pumped(&dirs[2], &boot).await;
    let (d, _) = open_pumped(&dirs[3], &boot).await;
    let old = a.me();

    // The owner sets up with three friends, each met and enrolled.
    a.set_words_shape(WordsShape {
        friends_chosen: 3,
        word_count: 6,
    })
    .unwrap();
    let words = a.begin_words_setup().unwrap();
    for (i, friend) in [&b, &c, &d].into_iter().enumerate() {
        common::meet(&a, friend, i + 1).await;
        a.enrol_friend(friend.me().id, words.clone()).await.unwrap();
    }
    assert_eq!(a.words_status().state, WordsState::Ready);
    let chat = a.create_chat("us".into(), vec![b.me().id]).await.unwrap();
    wait_for("the chat", || !b.chats().is_empty()).await;

    // The owner stays online a little after the last friend is enrolled, so
    // its words cert reaches every contact (another thread's finding).
    tokio::time::sleep(Duration::from_secs(15)).await;

    // Alice loses her phone; the new one recovers from her words, meeting
    // each friend in person.
    a.stop().await;
    drop(a);
    let dn = tempfile::tempdir().unwrap();
    let (n, nlog) = open_pumped(&dn, &boot).await;
    n.start_words_recovery(words.clone()).unwrap();
    for (i, friend) in [&b, &c, &d].into_iter().enumerate() {
        friend.open_help_for(old.id.clone()).unwrap();
        touch_meet(&n, friend).await;
        n.recovery_hold_in_meeting().await.unwrap();
        let end = Instant::now() + Duration::from_secs(120);
        loop {
            match n.ask_friend_for_recovery(friend.me().id).await.unwrap() {
                RecoveryAnswer::Found { found } => {
                    assert_eq!(found as usize, i + 1);
                    break;
                }
                RecoveryAnswer::Waiting => {
                    assert!(Instant::now() < end, "friend {i} didn't answer");
                    tokio::time::sleep(Duration::from_millis(300)).await;
                }
            }
        }
    }
    n.finish_words_recovery().await.unwrap();
    assert_eq!(
        n.words_recovery_status().state,
        WordsRecoveryState::Finished
    );
    let new = n.me().id;

    // Bob's app restarts: its background work finds Alice out of reach and
    // looks in the directory. Its 48 hours start at its first sight of the
    // move, so the dev clock moves on while it waits.
    b.stop().await;
    drop(b);
    let (b, _) = open_pumped(&dirs[1], &boot).await;
    connect(&n, &b);
    let end = Instant::now() + Duration::from_secs(120);
    while !b.contacts().iter().any(|c| c.id == new) {
        assert!(Instant::now() < end, "no Bob following the move");
        move_clock_on_hours(&b, 49);
        tokio::time::sleep(Duration::from_millis(1000)).await;
    }
    // Bob drops the old key once the hand-over is done (its own background
    // work). Each round moves the clock on, and gives a directory round a minute.
    for _ in 0..3 {
        if !b.contacts().iter().any(|c| c.id == old.id) {
            break;
        }
        move_clock_on_hours(&b, 96);
        let end = Instant::now() + Duration::from_secs(70);
        while b.contacts().iter().any(|c| c.id == old.id) && Instant::now() < end {
            tokio::time::sleep(Duration::from_millis(1000)).await;
        }
    }
    assert!(
        b.contacts().iter().all(|c| c.id != old.id),
        "Bob still has the old key"
    );
    // The new phone finds Bob's card in its own background work.
    wait_for("Bob on the new phone", || !n.contacts().is_empty()).await;
    wait_for("the event", || {
        let log = nlog.0.lock().unwrap();
        log.iter().any(|e| matches!(e, Event::ContactAdded { .. }))
    })
    .await;
    // And chat goes on in the old chat.
    // The group runs its own 48 hours, started by a member's phone after it
    // sees the new key (coordinator's note). Move past it and let both sync.
    move_clock_on_hours(&b, 49);
    let end = Instant::now() + Duration::from_secs(120);
    while !n.chats().iter().any(|c| c.id == chat.id && c.active) {
        if Instant::now() >= end - Duration::from_secs(60) {
            move_clock_on_hours(&b, 49);
        }
        if Instant::now() >= end {
            // Diagnostic: is the chat missing on the new phone, or present and inactive?
            let mine: Vec<_> = n.chats().iter().map(|c| (c.id.clone(), c.active)).collect();
            let theirs: Vec<_> = b.chats().iter().map(|c| (c.id.clone(), c.active)).collect();
            eprintln!(
                "DIAG chat {} new phone chats {:?} Bob chats {:?}",
                chat.id, mine, theirs
            );
            panic!("no the chat on the new phone");
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    n.send(chat.id.clone(), "I'm back".into()).unwrap();
    wait_for("the message", || {
        let all = b.messages(chat.id.clone()).unwrap();
        all.iter().any(|m| m.text.as_deref() == Some("I'm back"))
    })
    .await;
    n.stop().await;
    b.stop().await;
}

/// Opens a phone with the directory and the software key pump (as the app).
async fn open_pumped(dir: &tempfile::TempDir, bootstrap: &[String]) -> (Arc<FirlNode>, Arc<Log>) {
    let folder = dir.path().to_str().unwrap().to_string();
    let node = FirlNode::open_dev(folder, None, false).await.unwrap();
    node.use_directory(bootstrap.to_vec());
    wait_for("the directory", || node.recovery().has_directory).await;
    let key = Arc::new(SoftKey::default());
    node.attach_friend_key(key.clone() as Arc<dyn FriendKey>);
    let log = Arc::new(Log::default());
    node.start(log.clone());
    tokio::spawn(pump(node.clone(), key));
    (node, log)
}

/// Dev only: moves the (process-wide) dev clock on, as the 48-hour waits
/// need (ADR 0063 part 8). The phone argument only names the call.
fn move_clock_on_hours(phone: &FirlNode, hours: u32) {
    let _ = phone.clock_ahead_hours();
    phone.move_clock_on(hours);
}

/// Meets in person by touch: the hold step and the asks run in this meeting.
async fn touch_meet(a: &FirlNode, b: &FirlNode) {
    connect(a, b);
    let (ta, tb) = (a.touch_offer().unwrap(), b.touch_offer().unwrap());
    let va = a.touched(tb).await.unwrap();
    let vb = b.touched(ta).await.unwrap();
    assert!(va.is_some() != vb.is_some(), "exactly one dials");
    let ra = a.confirm_meeting().await.unwrap();
    let rb = b.confirm_meeting().await.unwrap();
    assert!(ra.is_some() || rb.is_some(), "both confirmed: met");
}
