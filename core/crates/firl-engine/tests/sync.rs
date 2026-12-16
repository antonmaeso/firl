//! The sync planner and responder (ADR 0018, roadmap 1.8).

use firl_engine::sync::{
    admit, learn_exit, respond, Fetch, Planner, Refused, Request, Response, Summary, VersionVector,
    MAX_AHEAD_SECS, PENDING_PER_AUTHOR, PENDING_PER_GROUP, PLAN_AHEAD_PER_AUTHOR, PLAN_PER_SUMMARY,
};
use firl_protocol::records::{Body, Envelope, GroupId};
use firl_rules::Group;
use firl_types::{PublicKey, Signature};
use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature as EcdsaSignature, SigningKey};
use std::convert::Infallible;

fn key(seed: u8) -> (SigningKey, PublicKey) {
    let sk = SigningKey::from_slice(&[seed; 32]).unwrap();
    let pk = firl_crypto::parse_public_key(&sk.verifying_key().to_sec1_bytes()).unwrap();
    (sk, pk)
}

fn sign(sk: &SigningKey, msg: &[u8]) -> Result<Signature, Infallible> {
    let sig: EcdsaSignature = sk.sign(msg);
    Ok(firl_crypto::signature_from_raw(&sig.to_bytes()).unwrap())
}

fn vv(pairs: &[(PublicKey, u64)]) -> VersionVector {
    VersionVector(pairs.iter().copied().collect())
}

/// A summary without membership changes.
fn plain(pairs: &[(PublicKey, u64)]) -> Summary {
    Summary {
        have: vv(pairs),
        membership: VersionVector::default(),
    }
}

fn fetch(peer: PublicKey, author: PublicKey, from: u64, to: u64) -> Fetch {
    Fetch {
        peer,
        author,
        from,
        to,
    }
}

#[test]
fn the_first_responder_is_asked_for_what_it_has() {
    let ((_, a), (_, b), (_, fast), (_, slow)) = (key(1), key(2), key(3), key(4));
    let mut p = Planner::new(vv(&[(a, 2)]));
    let mut first = p.on_summary(fast, plain(&[(a, 5), (b, 1)]));
    first.sort_by_key(|f| (f.author != a, f.from));
    assert_eq!(first, vec![fetch(fast, a, 3, 5), fetch(fast, b, 1, 1)]);
    // The slower phone has the same plus one more: only the extra is asked.
    let second = p.on_summary(slow, plain(&[(a, 6), (b, 1)]));
    assert_eq!(second, vec![fetch(slow, a, 6, 6)]);
    assert_eq!(p.outstanding(), 5);
    for s in 3..=6 {
        p.on_received(a, s);
    }
    p.on_received(b, 1);
    assert_eq!(p.outstanding(), 0);
}

#[test]
fn a_dropped_peers_part_goes_to_the_next_responder() {
    let ((_, a), (_, fast), (_, slow)) = (key(1), key(3), key(4));
    let mut p = Planner::new(VersionVector::default());
    p.on_summary(fast, plain(&[(a, 4)]));
    p.on_summary(slow, plain(&[(a, 3)]));
    p.on_received(a, 1);
    // `fast` walks away: 2 and 3 move to `slow`; nobody else has 4.
    let moved = p.on_peer_failed(fast);
    assert_eq!(moved, vec![fetch(slow, a, 2, 3)]);
    assert_eq!(p.outstanding(), 2);
    // A failed peer's later summary asks it for nothing.
    assert!(p.on_summary(fast, plain(&[(a, 9)])).is_empty());
}

#[test]
fn only_members_are_answered() {
    let ((sk, founder), (_, stranger)) = (key(1), key(2));
    let salt = [9; 16];
    let group = GroupId::derive(founder, &salt, "g");
    let create = Envelope::sign(
        founder,
        group,
        1,
        Default::default(),
        100,
        Body::Create {
            name: "g".into(),
            salt,
            members: vec![founder],
            certs: vec![],
            guardians: vec![],
            approvals: vec![],
            recovery: vec![],
            moves: Vec::new(),
        },
        |b| sign(&sk, b),
    )
    .unwrap();
    let mut g = Group::new(group);
    g.insert(create).unwrap();

    assert!(matches!(
        respond(&g, stranger, &Request::Summary),
        Response::Denied { proof } if proof.is_empty()
    ));
    let fetch_all = Request::Fetch {
        author: founder,
        from: 1,
        to: 1,
    };
    assert!(matches!(
        respond(&g, stranger, &fetch_all),
        Response::Denied { proof } if proof.is_empty()
    ));
    let Response::Summary(s) = respond(&g, founder, &Request::Summary) else {
        panic!("a member gets a summary")
    };
    assert_eq!(s.have, vv(&[(founder, 1)]));
    assert_eq!(s.membership, vv(&[(founder, 1)]), "the Create");
    let Response::Messages(m) = respond(&g, founder, &fetch_all) else {
        panic!("a member gets messages")
    };
    assert_eq!(m.len(), 1);
}

/// A one-member group founded by `sk`/`founder`.
fn solo_group(sk: &SigningKey, founder: PublicKey) -> (GroupId, Group) {
    let salt = [3; 16];
    let id = GroupId::derive(founder, &salt, "solo");
    let create = Envelope::sign(
        founder,
        id,
        1,
        Default::default(),
        100,
        Body::Create {
            name: "solo".into(),
            salt,
            members: vec![founder],
            certs: vec![],
            guardians: vec![],
            approvals: vec![],
            recovery: vec![],
            moves: Vec::new(),
        },
        |b| sign(sk, b),
    )
    .unwrap();
    let mut g = Group::new(id);
    g.insert(create).unwrap();
    (id, g)
}

fn chat_msg(sk: &SigningKey, author: PublicKey, group: GroupId, seq: u64) -> Envelope {
    Envelope::sign(
        author,
        group,
        seq,
        Default::default(),
        100 + seq,
        Body::Seen,
        |b| sign(sk, b),
    )
    .unwrap()
}

/// Inserts `env` the way sync does: through `admit` first.
fn receive(g: &mut Group, env: Envelope) -> Result<(), Refused> {
    admit(g, &env, 200 + PENDING_PER_GROUP as u64)?;
    let _ = g.insert(env);
    Ok(())
}

#[test]
fn one_author_cant_fill_the_waiting_list() {
    let (sk, a) = key(1);
    let (id, mut g) = solo_group(&sk, a);
    // Message 2 is withheld, so 3, 4, … all wait.
    let n = PENDING_PER_AUTHOR as u64;
    for seq in 3..3 + n {
        receive(&mut g, chat_msg(&sk, a, id, seq)).unwrap();
    }
    assert_eq!(g.pending_by(a), PENDING_PER_AUTHOR);
    let over = chat_msg(&sk, a, id, 3 + n);
    assert_eq!(receive(&mut g, over), Err(Refused::PendingFull));
    assert_eq!(g.pending_by(a), PENDING_PER_AUTHOR, "nothing more kept");
    // A duplicate of a waiting message, and a message that can be stored
    // at once, still get through; the latter releases the rest.
    receive(&mut g, chat_msg(&sk, a, id, 3)).unwrap();
    receive(&mut g, chat_msg(&sk, a, id, 2)).unwrap();
    assert_eq!(g.pending_count(), 0);
    assert_eq!(g.last_seq(a), 2 + n);
    // The one turned away is accepted on the next try.
    receive(&mut g, chat_msg(&sk, a, id, 3 + n)).unwrap();
    assert_eq!(g.last_seq(a), 3 + n);
}

#[test]
fn many_authors_cant_fill_the_waiting_list_either() {
    let (sk, a) = key(1);
    let (id, mut g) = solo_group(&sk, a);
    // Strangers' messages wait (their authors aren't named in the group).
    let per = PENDING_PER_AUTHOR as u64;
    let authors = (PENDING_PER_GROUP / PENDING_PER_AUTHOR) as u8;
    let mut strangers = Vec::new();
    for i in 0..=authors {
        strangers.push(key(10 + i));
    }
    for (sk_s, s) in &strangers[..authors as usize] {
        for seq in 1..=per {
            receive(&mut g, chat_msg(sk_s, *s, id, seq)).unwrap();
        }
    }
    assert_eq!(g.pending_count(), PENDING_PER_GROUP);
    let (sk_s, s) = &strangers[authors as usize];
    assert_eq!(
        receive(&mut g, chat_msg(sk_s, *s, id, 1)),
        Err(Refused::PendingFull)
    );
    // The member's own next message is stored at once, so it still passes.
    receive(&mut g, chat_msg(&sk, a, id, 2)).unwrap();
    assert_eq!(g.last_seq(a), 2);
}

#[test]
fn messages_dated_far_ahead_wait_for_their_time() {
    let (sk, a) = key(1);
    let (id, g) = solo_group(&sk, a);
    let now = 1_000;
    let at = |sent_at| {
        Envelope::sign(a, id, 2, Default::default(), sent_at, Body::Seen, |b| {
            sign(&sk, b)
        })
        .unwrap()
    };
    // A few minutes of clock difference is fine.
    assert_eq!(admit(&g, &at(now + MAX_AHEAD_SECS), now), Ok(()));
    // Further ahead waits until this phone's clock gets near it.
    let far = at(now + 86_400);
    assert_eq!(admit(&g, &far, now), Err(Refused::FromTheFuture));
    assert_eq!(admit(&g, &far, now + 86_400 - MAX_AHEAD_SECS), Ok(()));
}

#[test]
fn membership_changes_are_fetched_before_chat() {
    let ((_, a), (_, b), (_, peer)) = (key(1), key(2), key(3));
    let mut p = Planner::new(VersionVector::default());
    // a: 1..=6 with a membership change at 4; b: 1..=3, none.
    let theirs = Summary {
        have: vv(&[(a, 6), (b, 3)]),
        membership: vv(&[(a, 4)]),
    };
    let fetches = p.on_summary(peer, theirs);
    assert_eq!(fetches[0], fetch(peer, a, 1, 4), "up to the change first");
    let mut rest = fetches[1..].to_vec();
    rest.sort_by_key(|f| (f.author != a, f.from));
    assert_eq!(rest, vec![fetch(peer, a, 5, 6), fetch(peer, b, 1, 3)]);
}

#[test]
fn an_empty_or_unrelated_proof_doesnt_put_a_member_out() {
    // A dishonest member's refusal can't make a phone think it's out: the
    // proof is only signed messages, checked by the rules.
    let (sk, a) = key(1);
    let (id, mut g) = solo_group(&sk, a);
    assert!(!learn_exit(&mut g, a, vec![], 1_000));
    let unrelated = chat_msg(&sk, a, id, 2);
    assert!(!learn_exit(&mut g, a, vec![unrelated], 1_000));
    assert!(g.is_active(a));
}

#[test]
fn a_member_who_left_gets_the_proof() {
    let (sk, a) = key(1);
    let (id, mut g) = solo_group(&sk, a);
    let leave = Envelope::sign(a, id, 2, Default::default(), 102, Body::Leave, |b| {
        sign(&sk, b)
    })
    .unwrap();
    g.insert(leave).unwrap();
    let Response::Denied { proof } = respond(&g, a, &Request::Summary) else {
        panic!("not a member any more")
    };
    assert_eq!(proof.len(), 2, "the Create and the Leave");
    // A phone that has only the Create learns it left.
    let (_, mut fresh) = solo_group(&sk, a);
    assert!(fresh.is_active(a));
    assert!(learn_exit(&mut fresh, a, proof, 1_000));
}

mod sealed_replies {
    use super::*;
    use firl_engine::sessions::{Received, SessionError, Sessions};
    use firl_engine::sync::{open_reply, seal_reply, ReplyError};
    use firl_protocol::records::DeviceKeys;

    struct P {
        sk: SigningKey,
        pk: PublicKey,
        s: Sessions,
    }
    impl P {
        fn new(seed: u8) -> P {
            let (sk, pk) = key(seed);
            P {
                s: Sessions::new(pk),
                sk,
                pk,
            }
        }
        fn keys(&self) -> DeviceKeys {
            self.s.device_keys(10, |b| sign(&self.sk, b)).unwrap()
        }
    }
    fn meet(a: &mut P, b: &mut P) {
        a.s.add_peer(b.keys()).unwrap();
        b.s.add_peer(a.keys()).unwrap();
        let hello = a.s.start(b.pk).unwrap();
        let Received::Hello { reply: Some(r) } = b.s.receive(&hello).unwrap() else {
            panic!("reply")
        };
        a.s.receive(&r).unwrap();
    }

    #[test]
    fn only_the_asker_opens_a_reply_from_the_phone_asked() {
        let (mut a, mut b, mut c) = (P::new(1), P::new(2), P::new(3));
        meet(&mut a, &mut b);
        meet(&mut a, &mut c);
        let (id, g) = solo_group(&a.sk, a.pk);
        let reply = respond(&g, a.pk, &Request::Summary);
        // a answers b.
        let sealed = seal_reply(&mut a.s, b.pk, id, &reply).unwrap();
        assert!(!sealed.ciphertext.windows(4).any(|w| w == b"solo"));
        // c can't open it, and b won't take it as from someone else or
        // about another group.
        assert_eq!(
            open_reply(&mut c.s, a.pk, id, &sealed).err(),
            Some(ReplyError::Session(SessionError::NotForMe))
        );
        assert_eq!(
            open_reply(&mut b.s, c.pk, id, &sealed).err(),
            Some(ReplyError::Unexpected)
        );
        let opened = open_reply(&mut b.s, a.pk, id, &sealed).unwrap();
        let Response::Summary(s) = opened else {
            panic!("a summary")
        };
        assert_eq!(s.have, vv(&[(a.pk, 1)]));
        let again = seal_reply(&mut a.s, b.pk, id, &reply).unwrap();
        assert_eq!(
            open_reply(&mut b.s, a.pk, GroupId([0; 32]), &again).err(),
            Some(ReplyError::Unexpected)
        );
    }

    #[test]
    fn no_session_no_reply() {
        let (mut a, b) = (P::new(1), P::new(2));
        let (id, g) = solo_group(&a.sk, a.pk);
        let reply = respond(&g, a.pk, &Request::Summary);
        assert!(matches!(
            seal_reply(&mut a.s, b.pk, id, &reply),
            Err(ReplyError::Session(_))
        ));
    }
}

/// 🔒 Found by fuzzing (roadmap 1.11): a member asking for messages
/// `from` after `to` made the answering phone panic. It gets nothing.
#[test]
fn a_backwards_fetch_gets_an_empty_answer() {
    let (sk, founder) = key(1);
    let (_, g) = solo_group(&sk, founder);
    let backwards = Request::Fetch {
        author: founder,
        from: 2,
        to: 1,
    };
    assert!(matches!(
        respond(&g, founder, &backwards),
        Response::Messages(m) if m.is_empty()
    ));
}

/// Found by fuzzing (roadmap 1.11): a received message numbered 0 made
/// `admit` panic where overflow is checked, before its signature was
/// looked at. It is let through to `insert`, which keeps it waiting.
#[test]
fn a_message_numbered_zero_is_admitted_without_panicking() {
    let (sk, founder) = key(1);
    let (id, mut g) = solo_group(&sk, founder);
    let zero = chat_msg(&sk, founder, id, 0);
    assert_eq!(receive(&mut g, zero), Ok(()));
    assert!(g.is_pending(founder, 0));
}

#[test]
fn a_summary_claiming_two_to_the_sixty_messages_is_planned_quickly_k47() {
    // K47 (ADR 0052): a contact's sealed reply claiming 2^60 messages from
    // each of many authors used to make the planner list every number. Now
    // one summary plans a bounded window, fast and in bounded memory.
    let peer = key(3).1;
    let authors: Vec<_> = (10..60).map(|i| key(i).1).collect();
    let mut p = Planner::new(VersionVector::default());
    let huge: Vec<_> = authors.iter().map(|a| (*a, 1u64 << 60)).collect();
    let started = std::time::Instant::now();
    let fetches = p.on_summary(
        peer,
        Summary {
            have: vv(&huge),
            membership: vv(&huge),
        },
    );
    let planned: u64 = fetches.iter().map(|f| f.to - f.from + 1).sum();
    assert!(planned <= PLAN_PER_SUMMARY as u64, "{planned}");
    assert!(p.outstanding() <= PLAN_PER_SUMMARY);
    for f in &fetches {
        assert!(f.to <= PLAN_AHEAD_PER_AUTHOR, "{f:?}");
    }
    // The liar never delivers: once it fails, nothing more is planned.
    assert!(p.on_peer_failed(peer).is_empty());
    assert!(p.next_window().is_empty());
    assert_eq!(p.outstanding(), 0);
    assert!(started.elapsed() < std::time::Duration::from_secs(10));
}

#[test]
fn the_largest_number_is_planned_without_overflow_k47() {
    let ((_, a), (_, peer)) = (key(1), key(2));
    let mut p = Planner::new(vv(&[(a, u64::MAX - 1)]));
    let f = p.on_summary(peer, plain(&[(a, u64::MAX)]));
    assert_eq!(f, vec![fetch(peer, a, u64::MAX, u64::MAX)]);
    p.on_received(a, u64::MAX);
    assert!(p.next_window().is_empty());
    let mut p = Planner::new(vv(&[(a, u64::MAX)]));
    assert!(p.on_summary(peer, plain(&[(a, u64::MAX)])).is_empty());
}

#[test]
fn an_honest_long_catch_up_comes_a_window_at_a_time_k47() {
    // A phone far behind gets everything, a window per round, from the
    // fastest phone that has it.
    let ((_, a), (_, fast), (_, slow)) = (key(1), key(2), key(3));
    let total = 3 * PLAN_AHEAD_PER_AUTHOR + 7;
    let mut p = Planner::new(VersionVector::default());
    let mut queue = p.on_summary(fast, plain(&[(a, total)]));
    assert!(p.on_summary(slow, plain(&[(a, total)])).is_empty());
    let mut got = 0;
    let mut windows = 1;
    loop {
        for f in queue.drain(..) {
            assert_eq!(f.peer, fast);
            for s in f.from..=f.to {
                p.on_received(a, s);
                got += 1;
            }
        }
        queue = p.next_window();
        if queue.is_empty() {
            break;
        }
        windows += 1;
    }
    assert_eq!(got, total);
    assert_eq!(windows, 4);
    assert_eq!(p.outstanding(), 0);
}
