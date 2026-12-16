//! Recovery through the app's calls (roadmap 3.2): words made once, checked
//! word by word, a new phone recovering through a directory (a local
//! Mainline DHT), found by a friend's background work.

use firl_ffi::{check_recovery_words, Event, EventListener, FirlError, FirlNode, RecoveryState};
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

async fn meet(a: &FirlNode, b: &FirlNode) {
    connect(a, b);
    let (ca, cb) = (a.meet_code().unwrap(), b.meet_code().unwrap());
    assert_eq!(a.meet(cb).await.unwrap(), None);
    b.meet(ca).await.unwrap().expect("met");
    wait_for("meeting", || !a.contacts().is_empty()).await;
}

/// Words can be made again only until the first meeting; typed words are
/// checked word by word; a recovery needs valid words, a directory and an
/// empty phone.
#[tokio::test(flavor = "multi_thread")]
async fn recovery_words_are_made_and_checked() {
    let dir = tempfile::tempdir().unwrap();
    let (a, _) = open(&dir, &[]).await;
    let status = a.recovery();
    assert_eq!(status.state, RecoveryState::NotSetUp);
    assert!(status.can_recover && !status.has_directory);
    let words = a.set_up_recovery().unwrap();
    assert_eq!(words.len(), 24);
    assert!(matches!(a.recovery().state, RecoveryState::SetUp { .. }));
    // Nobody has them yet: new ones replace them.
    let words = a.set_up_recovery().unwrap();
    let typed = words.join(" ");
    let check = check_recovery_words(typed.clone());
    assert_eq!(
        (check.count, check.unknown.len(), check.valid),
        (24, 0, true)
    );
    let typo = check_recovery_words(format!("{} zzz", words[..23].join(" ")));
    assert_eq!((typo.unknown, typo.valid), (vec![24], false));

    // No directory yet: nobody could find the new phone.
    let new = tempfile::tempdir().unwrap();
    let (n, _) = open(&new, &[]).await;
    let refused = n.recover(typed.clone()).await;
    assert!(matches!(refused, Err(FirlError::RecoveryFailed { .. })));
    // 🔒 Errors never hold the words.
    let shown = format!("{refused:?} {:?}", n.recover("abandon".into()).await);
    for w in &words {
        assert!(!shown.contains(&format!(" {w} ")), "{shown}");
    }
    // Once someone may have the recovery key, the words stay.
    let db = tempfile::tempdir().unwrap();
    let (b, _) = open(&db, &[]).await;
    meet(&a, &b).await;
    assert!(matches!(
        a.set_up_recovery(),
        Err(FirlError::RecoveryFailed { .. })
    ));
    assert!(!a.recovery().can_recover);
    a.stop().await;
    b.stop().await;
    n.stop().await;
}

/// Roadmap 3.2: a phone restored from the words through the app's calls is
/// found by a friend's background work, through the directory alone.
#[tokio::test(flavor = "multi_thread")]
async fn a_recovered_phone_is_found_by_a_friends_background_work() {
    let dht = mainline::Testnet::builder(10)
        .bind_address(std::net::Ipv4Addr::LOCALHOST)
        .build()
        .unwrap();
    let boot = dht.bootstrap.clone();
    let (da, db) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (a, _) = open(&da, &boot).await;
    let words = a.set_up_recovery().unwrap().join(" ");
    let (b, _) = open(&db, &boot).await;
    meet(&a, &b).await;
    let old = a.me();
    let chat = a.create_chat("us".into(), vec![b.me().id]).await.unwrap();
    wait_for("the chat", || !b.chats().is_empty()).await;

    // Alice loses her phone; a new one recovers from her words.
    a.stop().await;
    drop(a);
    let dn = tempfile::tempdir().unwrap();
    let (n, nlog) = open(&dn, &boot).await;
    connect(&n, &b);
    n.recover(words.clone()).await.unwrap();
    let RecoveryState::Recovering { needs_words, .. } = n.recovery().state else {
        panic!("recovering");
    };
    assert!(!needs_words);
    // Nobody answered yet: other words could still be tried.
    assert!(n.recovery().can_recover);

    // Bob's app restarts: his background work finds Alice out of reach and
    // looks in the directory.
    b.stop().await;
    drop(b);
    let (b, _) = open(&db, &boot).await;
    connect(&n, &b);
    let new = n.me().id;
    wait_for("Bob following the move", || {
        b.contacts().iter().any(|c| c.id == new)
    })
    .await;
    assert!(b.contacts().iter().all(|c| c.id != old.id));
    // The new phone finds Bob's card in its own background work.
    wait_for("Bob on the new phone", || !n.contacts().is_empty()).await;
    assert!(!n.recovery().can_recover);
    wait_for("the event", || {
        let log = nlog.0.lock().unwrap();
        log.iter().any(|e| matches!(e, Event::ContactAdded { .. }))
    })
    .await;
    // And chat goes on in the old chat.
    wait_for("the chat on the new phone", || {
        n.chats().iter().any(|c| c.id == chat.id && c.active)
    })
    .await;
    n.send(chat.id.clone(), "I'm back".into()).unwrap();
    wait_for("the message", || {
        let all = b.messages(chat.id.clone()).unwrap();
        all.iter().any(|m| m.text.as_deref() == Some("I'm back"))
    })
    .await;
    n.stop().await;
    b.stop().await;
}
