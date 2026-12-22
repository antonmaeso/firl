//! Two phones on this computer, used the way the app will (real network
//! connections, no relay).

use firl_ffi::{
    Event, EventListener, FirlError, FirlNode, HardwareKey, KeyError, KeyLevel, MailHelp,
    MailSettings, MailWith, MeetingState, Person, What,
};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Log(Mutex<Vec<Event>>);

impl EventListener for Log {
    fn on_event(&self, event: Event) {
        self.0.lock().unwrap().push(event);
    }
}

impl Log {
    async fn wait<T>(&self, what: &str, find: impl Fn(&Event) -> Option<T>) -> T {
        let end = Instant::now() + Duration::from_secs(120);
        loop {
            if let Some(found) = self.0.lock().unwrap().iter().find_map(&find) {
                return found;
            }
            assert!(
                Instant::now() < end,
                "no {what}: {:?}",
                self.0.lock().unwrap()
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    fn texts(&self) -> Vec<String> {
        let log = self.0.lock().unwrap();
        log.iter()
            .filter_map(|e| match e {
                Event::MessageReceived { message, .. } => message.text.clone(),
                _ => None,
            })
            .collect()
    }
}

struct Phone {
    node: Arc<FirlNode>,
    log: Arc<Log>,
    dir: tempfile::TempDir,
}

async fn open(dir: &tempfile::TempDir) -> (Arc<FirlNode>, Arc<Log>) {
    let folder = dir.path().to_str().unwrap().to_string();
    let node = FirlNode::open_dev(folder, None, false).await.unwrap();
    let log = Arc::new(Log::default());
    node.start(log.clone());
    (node, log)
}

async fn phone() -> Phone {
    let dir = tempfile::tempdir().unwrap();
    let (node, log) = open(&dir).await;
    Phone { node, log, dir }
}

fn connect(a: &FirlNode, b: &FirlNode) {
    a.reach_directly(b.local_address().unwrap()).unwrap();
    b.reach_directly(a.local_address().unwrap()).unwrap();
}

async fn meet(a: &Phone, b: &Phone) -> Person {
    connect(&a.node, &b.node);
    let (ca, cb) = (a.node.meet_code().unwrap(), b.node.meet_code().unwrap());
    assert_eq!(a.node.meet(cb).await.unwrap(), None);
    b.node.meet(ca).await.unwrap().expect("met");
    a.log
        .wait("contact", |e| match e {
            Event::ContactAdded { contact } if contact.id == b.node.me().id => {
                Some(contact.clone())
            }
            _ => None,
        })
        .await
}

#[tokio::test(flavor = "multi_thread")]
async fn two_phones_meet_chat_and_restart() {
    let (a, b) = (phone().await, phone().await);
    let bob = meet(&a, &b).await;
    assert_eq!(a.node.contacts(), vec![bob.clone()]);

    // K43: meeting again is reported to the phone that takes the code first.
    let (ca, cb) = (a.node.meet_code().unwrap(), b.node.meet_code().unwrap());
    assert_eq!(a.node.meet(cb).await.unwrap(), None);
    b.node.meet(ca).await.unwrap().expect("met again");
    let again = a
        .log
        .wait("the second meeting", |e| match e {
            Event::MetAgain { contact } => Some(contact.clone()),
            _ => None,
        })
        .await;
    assert_eq!(again, bob);
    assert_eq!(a.node.contacts(), vec![bob.clone()]);

    let chat = a
        .node
        .create_chat("pals".into(), vec![bob.id.clone()])
        .await
        .unwrap();
    assert_eq!(
        (chat.name.as_str(), chat.members.len(), chat.active),
        ("pals", 2, true)
    );
    let invited = b
        .log
        .wait("chat", |e| match e {
            Event::ChatAdded { chat } => Some(chat.clone()),
            _ => None,
        })
        .await;
    assert_eq!(invited.id, chat.id);

    a.node.send(chat.id.clone(), "hello bob 🦀".into()).unwrap();
    let got = b
        .log
        .wait("message", |e| match e {
            Event::MessageReceived {
                chat_id, message, ..
            } => Some((chat_id.clone(), message.clone())),
            _ => None,
        })
        .await;
    assert_eq!(got.0, chat.id);
    assert_eq!(got.1.text.as_deref(), Some("hello bob 🦀"));
    assert_eq!(got.1.author.id, a.node.me().id);
    let listed = &b.node.chats()[0];
    assert_eq!((listed.last.as_ref(), listed.unread), (Some(&got.1), 1));
    assert_eq!(listed.last_at, got.1.sent_at);
    b.node.mark_read(chat.id.clone()).unwrap();
    assert_eq!(b.node.chats()[0].unread, 0);
    assert_eq!(b.node.mark_read("00".into()), Err(FirlError::NotFound));
    b.node.send(chat.id.clone(), "hi alice".into()).unwrap();
    a.log
        .wait("answer", |e| {
            matches!(e, Event::MessageReceived { .. }).then_some(())
        })
        .await;

    let started = b.node.notes(chat.id.clone()).unwrap();
    assert_eq!(started.len(), 1);
    assert_eq!((&started[0].what, started[0].place), (&What::Started, 0));
    assert_eq!(started[0].by.id, a.node.me().id);

    // Both show the same messages, in the same order.
    let ids = |p: &FirlNode| -> Vec<(String, Option<String>)> {
        let all = p.messages(chat.id.clone()).unwrap();
        all.into_iter().map(|m| (m.id, m.text)).collect()
    };
    assert_eq!(ids(&a.node), ids(&b.node));
    assert_eq!(ids(&a.node).len(), 2);

    // Alice's phone hears that Bob's has her message. Someone else's
    // message says nothing about delivery.
    let hers = |p: &FirlNode| p.messages(chat.id.clone()).unwrap()[0].delivery.clone();
    for _ in 0..200 {
        if hers(&a.node).unwrap().reached == 1 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let all = firl_ffi::Delivery {
        with_friend: vec![],
        reached: 1,
        members: 1,
        have: vec![a.node.contacts()[0].clone()],
        waiting: vec![],
    };
    assert_eq!(hers(&a.node), Some(all));
    assert_eq!(hers(&b.node), None);

    // Bob closes the app. Alice writes; he opens it again and gets only the
    // new message as news, with the old ones still there.
    b.node.stop().await;
    let me = b.node.me();
    let Phone { node, dir, .. } = b;
    drop(node);
    a.node
        .send(chat.id.clone(), "while you were out".into())
        .unwrap();
    // Sent in the background; Bob's phone is off, so it waits for him.
    let last = |p: &FirlNode| p.messages(chat.id.clone()).unwrap().pop().unwrap();
    for _ in 0..300 {
        if last(&a.node).unsent.is_none() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let out = last(&a.node);
    assert_eq!(out.text.as_deref(), Some("while you were out"));
    assert_eq!(out.unsent, None);
    let waiting = out.delivery.unwrap();
    assert_eq!((waiting.reached, waiting.have.len()), (0, 0));
    assert_eq!(waiting.waiting, a.node.contacts());
    assert!(!out.id.starts_with("unsent-"));
    let (node, log) = open(&dir).await;
    assert_eq!(node.me(), me);
    connect(&a.node, &node);
    log.wait("missed message", |e| {
        matches!(e, Event::MessageReceived { .. }).then_some(())
    })
    .await;
    assert_eq!(log.texts(), vec!["while you were out"]);
    assert_eq!(node.messages(chat.id.clone()).unwrap().len(), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn mistakes_are_errors_not_crashes() {
    let (a, b, c) = (phone().await, phone().await, phone().await);
    let unknown = "00".repeat(33);
    let nobody = a.node.create_chat("x".into(), vec![unknown.clone()]).await;
    assert_eq!(nobody, Err(FirlError::NotFound));
    assert_eq!(
        a.node.send(unknown.clone(), "x".into()),
        Err(FirlError::NotFound)
    );
    assert_eq!(a.node.messages("🦀".into()), Err(FirlError::NotFound));
    assert_eq!(
        a.node.discard_unsent(unknown.clone(), "unsent-1".into()),
        Err(FirlError::NotFound)
    );
    for bad in ["", "x", "é@1", "00@127.0.0.1:1"] {
        assert!(a.node.reach_directly(bad.into()).is_err(), "{bad}");
    }
    a.node.meet_code().unwrap();
    let junk = a.node.meet("é🦀".into()).await;
    assert!(
        matches!(&junk, Err(FirlError::MeetingFailed { reason }) if reason == "not a meeting code"),
        "{junk:?}"
    );

    // Asking whose code it is gives the person a meeting then adds.
    let code = b.node.meet_code().unwrap();
    let asked = a.node.whose_code(code).unwrap();
    assert!(a.node.contacts().is_empty());
    assert!(a.node.whose_code("é🦀".into()).is_err());

    // 🔒 Bob and Carol never met: no chat for all three.
    let bob = meet(&a, &b).await;
    assert_eq!(asked, bob);
    // The app shows people this name of their own, to compare (`Person.firstName`).
    assert_eq!(bob.name, format!("contact-{}", &b.node.me().id[2..10]));
    let carol = meet(&a, &c).await;
    let all = a
        .node
        .create_chat("trio".into(), vec![bob.id.clone(), carol.id.clone()])
        .await;
    let names = |e: &FirlError| match e {
        FirlError::NotAllowed { reason } => {
            reason.contains(&bob.name)
                && reason.contains(&carol.name)
                && reason.ends_with("haven't met")
        }
        _ => false,
    };
    assert!(names(all.as_ref().unwrap_err()), "{all:?}");
    assert!(a.node.chats().is_empty());

    // 🔒 Nor can Carol be added to a chat with Bob.
    let duo = a.node.create_chat("duo".into(), vec![bob.id.clone()]);
    let duo = duo.await.unwrap();
    let added = a.node.add_member(duo.id.clone(), carol.id.clone()).await;
    assert!(names(added.as_ref().unwrap_err()), "{added:?}");
    a.node.leave_chat(duo.id.clone()).unwrap();
    assert!(!a.node.chats()[0].active);
    let twice = a.node.leave_chat(duo.id.clone());
    assert!(
        matches!(twice, Err(FirlError::NotAllowed { .. })),
        "{twice:?}"
    );
    let after = a.node.send(duo.id.clone(), "still here?".into());
    assert!(
        matches!(after, Err(FirlError::NotAllowed { .. })),
        "{after:?}"
    );
    assert!(
        a.node.messages(duo.id.clone()).unwrap().is_empty(),
        "nothing kept"
    );
    assert_eq!(a.node.contacts().len(), 2, "leaving isn't unfriending");
    assert_eq!(a.node.leave_chat("00".into()), Err(FirlError::NotFound));
}

/// ADR 0005, 0039: one side is enough, and the one who removes leaves.
#[tokio::test(flavor = "multi_thread")]
async fn removing_a_contact_reaches_the_other_phone() {
    let (a, b) = (phone().await, phone().await);
    let bob = meet(&a, &b).await;
    let chat = a.node.create_chat("pals".into(), vec![bob.id.clone()]);
    let chat = chat.await.unwrap();
    b.log
        .wait("chat", |e| {
            matches!(e, Event::ChatAdded { .. }).then_some(())
        })
        .await;
    assert_eq!(
        a.node.remove_contact("00".repeat(33)),
        Err(FirlError::NotFound)
    );
    a.node.remove_contact(bob.id.clone()).unwrap();
    assert!(a.node.contacts().is_empty());
    assert!(!a.node.chats()[0].active, "read-only");
    for (log, who) in [(&a.log, &bob.id), (&b.log, &a.node.me().id)] {
        log.wait("removal", |e| match e {
            Event::ContactRemoved { contact } if contact.id == *who => {
                assert!(contact.name.starts_with("contact-"), "{contact:?}");
                Some(())
            }
            _ => None,
        })
        .await;
    }
    assert!(b.node.contacts().is_empty());
    let theirs = b.node.chats().into_iter().find(|c| c.id == chat.id);
    let theirs = theirs.unwrap();
    assert!(theirs.active && theirs.members.iter().all(|m| m.is_me));
}

/// Other phones reach this one at the relay named here: it must be one URL
/// that stays the same.
#[test]
fn the_public_test_relay_is_one_secure_address() {
    let relay = firl_ffi::public_test_relay();
    assert_eq!(relay, "https://euc1-1.relay.n0.iroh.link/");
}

/// A chat started without a name shows each phone's own names for people,
/// and those never reach the other phone.
#[tokio::test(flavor = "multi_thread")]
async fn names_for_people_stay_on_the_phone() {
    let (a, b) = (phone().await, phone().await);
    let bob = meet(&a, &b).await;
    let kept = a
        .node
        .rename_contact(bob.id.clone(), " Bob the builder ".into());
    assert_eq!(kept.unwrap(), "Bob the builder");
    a.log
        .wait("the new name", |e| match e {
            Event::ContactRenamed { contact } if contact.name == "Bob the builder" => Some(()),
            _ => None,
        })
        .await;
    let chat = a.node.create_chat("  ".into(), vec![bob.id.clone()]);
    assert_eq!(chat.await.unwrap().name, "Bob the builder");
    let theirs = b
        .log
        .wait("chat", |e| match e {
            Event::ChatAdded { chat } => Some(chat.name.clone()),
            _ => None,
        })
        .await;
    assert_eq!(
        theirs,
        b.node.contacts()[0].name,
        "Bob's own name for Alice"
    );
    // Someone removed is still who the old chat was with.
    b.node.leave_chat(b.node.chats()[0].id.clone()).unwrap();
    assert_eq!(b.node.chats()[0].name, theirs);
    b.node.stop().await;
    let away = a.node.add_member(
        a.node.create_chat("x".into(), vec![]).await.unwrap().id,
        bob.id.clone(),
    );
    let who = "Bob the builder".to_string();
    assert_eq!(away.await, Err(FirlError::OutOfReach { who }));
    let nobody = a.node.rename_contact("00".into(), "x".into());
    assert_eq!(nobody, Err(FirlError::NotFound));
}

/// Roadmap 2.3: the app's meeting by touch, the touches handed over by
/// hand. Both screens get the same 4 emoji, the first to confirm waits, the
/// second completes it on both phones, and a message straight away arrives.
#[tokio::test(flavor = "multi_thread")]
async fn two_phones_meet_by_touch_and_chat() {
    let (a, b) = (phone().await, phone().await);
    connect(&a.node, &b.node);
    // Names and photos travel in the meeting (ADR 0065).
    let photo = [&[0xFF, 0xD8, 0xFF][..], &[7; 500], &[0xFF, 0xD9]].concat();
    a.node.set_profile("Alice".into(), photo.clone()).unwrap();
    b.node.set_profile(" Bob ".into(), Vec::new()).unwrap();
    assert!(matches!(
        b.node.set_profile("Bob".into(), b"\x89PNG...".to_vec()),
        Err(FirlError::NotAllowed { .. })
    ));
    let (ta, tb) = (a.node.touch_offer().unwrap(), b.node.touch_offer().unwrap());
    let (ma, mb) = (
        a.node.touched(tb).await.unwrap(),
        b.node.touched(ta).await.unwrap(),
    );
    assert!(ma.is_some() != mb.is_some(), "exactly one dials");
    let waiter = if ma.is_none() { &a } else { &b };
    waiter
        .log
        .wait("the meeting", |e| {
            matches!(e, Event::MeetingChanged).then_some(())
        })
        .await;
    let (ma, mb) = (a.node.meeting().unwrap(), b.node.meeting().unwrap());
    assert_eq!(ma.emoji.len(), 4);
    assert_eq!(ma.emoji, mb.emoji);
    assert_eq!(
        (ma.person.id.clone(), mb.person.id.clone()),
        (b.node.me().id, a.node.me().id)
    );
    assert_eq!(ma.state, MeetingState::Comparing);
    assert_eq!((ma.person.name.as_str(), ma.photo.len()), ("Bob", 0));
    assert_eq!((mb.person.name.as_str(), &mb.photo), ("Alice", &photo));
    assert!(
        !format!("{ma:?}").contains(&ma.emoji[0].name),
        "no emoji in logs"
    );
    // A touch while comparing is refused.
    assert!(matches!(
        a.node.touch_offer(),
        Err(FirlError::MeetingFailed { .. })
    ));
    assert_eq!(a.node.confirm_meeting().await.unwrap(), None);
    assert_eq!(
        a.node.meeting().unwrap().state,
        MeetingState::WaitingForThem
    );
    let alice = b.node.confirm_meeting().await.unwrap().expect("met");
    assert_eq!(alice.id, a.node.me().id);
    assert_eq!(alice.name, "Alice");
    assert_eq!(b.node.photo(alice.id.clone()).unwrap(), Some(photo));
    let bob = a
        .log
        .wait("contact", |e| match e {
            Event::ContactAdded { contact } => Some(contact.clone()),
            _ => None,
        })
        .await;
    assert_eq!(bob.id, b.node.me().id);
    assert_eq!(bob.name, "Bob");
    assert_eq!(a.node.photo(bob.id.clone()).unwrap(), None);
    assert_eq!(a.node.meeting().unwrap().state, MeetingState::Met);
    let chat = b
        .node
        .create_chat("touched".into(), vec![alice.id])
        .await
        .unwrap();
    b.node
        .send(chat.id, "right after the touch".into())
        .unwrap();
    let got = a
        .log
        .wait("message", |e| match e {
            Event::MessageReceived { message, .. } => message.text.clone(),
            _ => None,
        })
        .await;
    assert_eq!(got, "right after the touch");
}

/// 🔒 "Not them": the other phone hears it and nobody keeps anything.
#[tokio::test(flavor = "multi_thread")]
async fn not_them_keeps_nothing() {
    let (a, b) = (phone().await, phone().await);
    connect(&a.node, &b.node);
    let (ta, tb) = (a.node.touch_offer().unwrap(), b.node.touch_offer().unwrap());
    a.node.touched(tb).await.unwrap();
    b.node.touched(ta).await.unwrap();
    for p in [&a, &b] {
        p.log
            .wait("the meeting", |e| {
                matches!(e, Event::MeetingChanged).then_some(())
            })
            .await;
    }
    b.node.cancel_meeting().await;
    assert_eq!(b.node.meeting().unwrap().state, MeetingState::Cancelled);
    assert_eq!(a.node.meeting().unwrap().state, MeetingState::Cancelled);
    assert!(matches!(
        a.node.confirm_meeting().await,
        Err(FirlError::MeetingFailed { .. })
    ));
    assert!(a.node.contacts().is_empty() && b.node.contacts().is_empty());
    assert!(matches!(
        a.node.touched(vec![1, 2, 3]).await,
        Err(FirlError::MeetingFailed { .. })
    ));
}

/// The app's hardware key, in software: DER signatures as Android gives.
struct SoftKey(p256::ecdsa::SigningKey);

impl HardwareKey for SoftKey {
    fn public_key(&self) -> Vec<u8> {
        self.0
            .verifying_key()
            .to_sec1_point(false)
            .as_bytes()
            .to_vec()
    }

    fn attestation_chain(&self) -> Vec<Vec<u8>> {
        Vec::new()
    }

    fn sign(&self, message: Vec<u8>) -> Result<Vec<u8>, KeyError> {
        use p256::ecdsa::signature::Signer;
        let sig: p256::ecdsa::Signature = self.0.sign(&message);
        Ok(sig.to_der().as_bytes().to_vec())
    }
}

async fn open_hardware(
    dir: &tempfile::TempDir,
    key: &Arc<SoftKey>,
) -> Result<Arc<FirlNode>, FirlError> {
    let folder = dir.path().to_str().unwrap().to_string();
    FirlNode::open(folder, key.clone(), vec![5; 32], None, false).await
}

/// ADR 0060: a phone opened with the app's key (a dev build: no
/// attestation needed) meets a dev phone, chats and opens again as itself.
#[tokio::test(flavor = "multi_thread")]
async fn a_phone_with_the_apps_key_meets_chats_and_reopens() {
    let key = Arc::new(SoftKey(
        p256::ecdsa::SigningKey::from_slice(&[3; 32]).unwrap(),
    ));
    let dir = tempfile::tempdir().unwrap();
    let node = open_hardware(&dir, &key).await.unwrap();
    let me = node.me().id;
    let protection = node.key_protection();
    assert!(!protection.attested && !protection.software);
    assert_eq!(protection.level, KeyLevel::Unproven);
    assert_eq!(protection.problem.as_deref(), Some("no attestation"));
    let log = Arc::new(Log::default());
    node.start(log.clone());
    let hw = Phone { node, log, dir };
    let other = phone().await;
    let met = meet(&hw, &other).await;
    assert_eq!(met.id, other.node.me().id);
    let chat = hw
        .node
        .create_chat("hw".into(), vec![met.id])
        .await
        .unwrap();
    hw.node.send(chat.id, "signed in hardware".into()).unwrap();
    let got = other
        .log
        .wait("message", |e| match e {
            Event::MessageReceived { message, .. } => message.text.clone(),
            _ => None,
        })
        .await;
    assert_eq!(got, "signed in hardware");
    hw.node.stop().await;
    drop(hw.node);
    let again = open_hardware(&hw.dir, &key).await.unwrap();
    assert_eq!(again.me().id, me);
    assert_eq!(again.contacts().len(), 1);
    again.stop().await;
}

/// Wrong input from the app is an error, never a crash.
#[tokio::test(flavor = "multi_thread")]
async fn a_bad_key_or_storage_key_cannot_start() {
    let key = Arc::new(SoftKey(
        p256::ecdsa::SigningKey::from_slice(&[3; 32]).unwrap(),
    ));
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().to_str().unwrap().to_string();
    let short = FirlNode::open(folder.clone(), key.clone(), vec![5; 31], None, false).await;
    assert!(matches!(short, Err(FirlError::CannotStart { .. })));
    struct NotAKey;
    impl HardwareKey for NotAKey {
        fn public_key(&self) -> Vec<u8> {
            vec![4; 65]
        }
        fn attestation_chain(&self) -> Vec<Vec<u8>> {
            Vec::new()
        }
        fn sign(&self, _: Vec<u8>) -> Result<Vec<u8>, KeyError> {
            Err(KeyError::Unavailable)
        }
    }
    let bad = FirlNode::open(folder, Arc::new(NotAKey), vec![5; 32], None, false).await;
    assert!(matches!(bad, Err(FirlError::CannotStart { .. })));
}

/// ADR 0043: Bob asks Carol to hold his mail, she says yes; while he is
/// away, Alice's message waits with her, and Bob gets it from her.
#[tokio::test(flavor = "multi_thread")]
async fn a_friend_holds_mail() {
    let (a, b, c) = (phone().await, phone().await, phone().await);
    let bob = meet(&a, &b).await;
    let carol = meet(&b, &c).await;
    meet(&a, &c).await;
    let chat = a.node.create_chat("pals".into(), vec![bob.id.clone()]);
    let chat = chat.await.unwrap().id;
    b.log
        .wait("chat", |e| {
            matches!(e, Event::ChatAdded { .. }).then_some(())
        })
        .await;

    let nothing = MailWith {
        they: MailHelp::NotAsked,
        asks_me: false,
        i_hold: false,
    };
    assert_eq!(b.node.mail_with(carol.id.clone()), Ok(nothing));
    b.node.ask_to_hold(carol.id.clone()).unwrap();
    let asked = b.node.mail_with(carol.id.clone()).unwrap();
    assert_eq!(asked.they, MailHelp::Asked);
    let changed = |e: &Event| match e {
        Event::MailChanged { contact } => Some(contact.clone()),
        _ => None,
    };
    let asker = c.log.wait("the ask", changed).await;
    assert_eq!(asker.id, bob.id);
    assert_eq!(c.node.mail_requests(), vec![asker]);
    assert!(
        !c.node.mail_with(bob.id.clone()).unwrap().i_hold,
        "🔒 not yet"
    );
    c.node.answer_hold(bob.id.clone(), true).unwrap();
    assert!(c.node.mail_with(bob.id.clone()).unwrap().i_hold);
    until("Carol's yes", || {
        b.node.mail_with(carol.id.clone()).unwrap().they == MailHelp::Yes
    })
    .await;

    // Bob's phone tells Alice, then goes away.
    tokio::time::sleep(Duration::from_secs(5)).await;
    b.node.stop().await;
    let bobs = b.dir;
    drop(b.node);
    a.node.send(chat.clone(), "see you there".into()).unwrap();
    let delivery = || {
        let all = a.node.messages(chat.clone()).unwrap();
        all.last().and_then(|m| m.delivery.clone())
    };
    until("a friend keeping it", || {
        delivery().is_some_and(|d| !d.with_friend.is_empty())
    })
    .await;
    let d = delivery().unwrap();
    assert_eq!((d.waiting, d.with_friend), (vec![bob.clone()], vec![bob]));
    assert_eq!(c.node.mail_monitor().held.len(), 1);

    // Alice's phone goes off; Bob's comes back and asks Carol.
    a.node.stop().await;
    let (b, log) = open(&bobs).await;
    connect(&b, &c.node);
    log.wait("Alice's message from Carol", |e| match e {
        Event::MessageReceived { message, .. } => {
            (message.text.as_deref() == Some("see you there")).then_some(())
        }
        _ => None,
    })
    .await;

    c.node
        .stop_holding(c.node.contacts()[0].id.clone())
        .unwrap();
}

async fn until(what: &str, done: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(150);
    while !done() {
        assert!(Instant::now() < end, "no {what}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn mail_settings_are_checked_and_survive_a_restart() {
    let a = phone().await;
    let first = a.node.mail_settings();
    let set = |on, total_mib, largest_kib| MailSettings {
        on,
        total_mib,
        largest_kib,
    };
    assert_eq!(first, set(true, 5, 16));
    for bad in [set(true, 0, 16), set(true, 51, 16), set(true, 5, 64)] {
        let refused = a.node.set_mail_settings(bad);
        assert!(matches!(refused, Err(FirlError::NotAllowed { .. })));
        assert_eq!(a.node.mail_settings(), first);
    }
    a.node.set_mail_settings(set(false, 1, 4)).unwrap();
    a.node.stop().await;
    drop(a.node);
    let (again, _) = open(&a.dir).await;
    assert_eq!(again.mail_settings(), set(false, 1, 4));
    let unknown = "00".repeat(33);
    assert_eq!(again.ask_to_hold(unknown), Err(FirlError::NotFound));
}
