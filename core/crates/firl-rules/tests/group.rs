//! `firl_rules::Group`: what gets stored, what waits, and what is void.

mod common;

use common::{chat, create, guardian, met, msg, texts, Key};
use firl_protocol::records::{
    Approval, ApprovalRevocation, Body, ContactRevocation, GroupRevocation, RemovalVote,
};
use firl_protocol::ProtocolVersion;
use firl_rules::{Group, Outcome, Reject, Status};
use std::collections::BTreeSet;

fn keys() -> (Key, Key, Key, Key) {
    (Key::new(1), Key::new(2), Key::new(3), Key::new(4))
}

#[test]
fn create_makes_the_founders_list_active() {
    let (a, b, c, _) = keys();
    let (g, env) = create(&a, &[&a, &b, &c], "Pizza");
    let mut group = Group::new(g);
    group.insert(env).unwrap();
    assert_eq!(group.name(), Some("Pizza"));
    assert_eq!(group.active_members().len(), 3);
    assert_eq!(group.outcome(a.pk, 1), Some(&Outcome::Applied));
}

#[test]
fn messages_for_another_group_are_refused() {
    let (a, b, _, _) = keys();
    let (g, _) = create(&a, &[&a, &b], "One");
    let (_, other) = create(&a, &[&a, &b], "Two");
    let mut group = Group::new(g);
    assert_eq!(group.insert(other), Err(Reject::WrongGroup));
}

#[test]
fn forged_signatures_are_refused_and_not_stored() {
    let (a, b, _, _) = keys();
    let (g, mut env) = create(&a, &[&a, &b], "Pizza");
    env.sent_at += 1; // signed bytes changed
    let mut group = Group::new(g);
    assert_eq!(group.insert(env), Err(Reject::BadSignature));
    assert!(!group.has(a.pk, 1));
}

#[test]
fn newer_protocol_versions_are_refused() {
    let (a, b, _, _) = keys();
    let (g, mut env) = create(&a, &[&a, &b], "Pizza");
    env.version = ProtocolVersion(ProtocolVersion::CURRENT.0 + 1);
    env.sig = a.sign(&env.signing_bytes()).unwrap();
    let mut group = Group::new(g);
    assert!(matches!(
        group.insert(env),
        Err(Reject::UnsupportedVersion(_))
    ));
}

#[test]
fn equivocation_is_refused_and_the_first_copy_kept() {
    let (a, b, _, _) = keys();
    let (g, create) = create(&a, &[&a, &b], "Pizza");
    let mut group = Group::new(g);
    group.insert(create).unwrap();
    let one = msg(&a, g, 2, &[], 2, chat("one"));
    let two = msg(&a, g, 2, &[], 2, chat("two"));
    group.insert(one.clone()).unwrap();
    group.insert(one).unwrap(); // a duplicate is fine
    assert_eq!(
        group.insert(two),
        Err(Reject::Equivocation {
            author: a.pk,
            seq: 2
        })
    );
    assert_eq!(texts(&group)[0], "one");
}

#[test]
fn depending_on_yourself_is_refused() {
    let (a, b, _, _) = keys();
    let (g, create) = create(&a, &[&a, &b], "Pizza");
    let mut group = Group::new(g);
    group.insert(create).unwrap();
    let bad = msg(&a, g, 2, &[(&a, 1)], 2, chat("x"));
    assert_eq!(group.insert(bad), Err(Reject::BadDeps));
}

#[test]
fn messages_wait_for_what_they_depend_on() {
    let (a, b, _, _) = keys();
    let (g, create) = create(&a, &[&a, &b], "Pizza");
    let a2 = msg(&a, g, 2, &[], 2, chat("a2"));
    let b1 = msg(&b, g, 1, &[(&a, 2)], 3, chat("b1"));
    let mut group = Group::new(g);
    assert!(group.would_wait(&b1));
    group.insert(b1.clone()).unwrap();
    group.insert(a2).unwrap();
    assert_eq!(group.pending_count(), 2, "nothing without the Create");
    assert_eq!((group.pending_by(a.pk), group.pending_by(b.pk)), (1, 1));
    assert!(group.is_pending(b.pk, 1) && !group.is_pending(b.pk, 2));
    assert!(!group.would_wait(&create), "the Create needs nothing");
    group.insert(create).unwrap();
    assert_eq!(group.pending_count(), 0);
    assert!(!group.is_pending(b.pk, 1) && !group.would_wait(&b1));
    assert_eq!(group.chats().len(), 2);
}

#[test]
fn strangers_messages_never_enter_the_log() {
    let (a, b, _, eve) = keys();
    let (g, create) = create(&a, &[&a, &b], "Pizza");
    let mut group = Group::new(g);
    group.insert(create).unwrap();
    let spam = msg(&eve, g, 1, &[], 2, chat("buy now"));
    group.insert(spam).unwrap();
    assert!(!group.has(eve.pk, 1));
    assert_eq!(group.pending_count(), 1);
}

#[test]
fn a_create_by_someone_else_is_void() {
    let (a, b, c, _) = keys();
    let (g, create1) = create(&a, &[&a, &b, &c], "Pizza");
    let mut group = Group::new(g);
    group.insert(create1).unwrap();
    // b is a member, so their message is stored, but a second Create is void.
    let (_, mut second) = create(&b, &[&a, &b, &c], "Pizza");
    second.group = g;
    second.sig = b.sign(&second.signing_bytes()).unwrap();
    assert_eq!(group.insert(second), Err(Reject::BadCreate));
    assert!(group.has(b.pk, 1));
    assert_eq!(group.name(), Some("Pizza"));
}

#[test]
fn adding_someone_who_hasnt_met_everyone_is_void() {
    let (a, b, c, _) = keys();
    let (g, create) = create(&a, &[&a, &b], "Pizza");
    let mut group = Group::new(g);
    group.insert(create).unwrap();
    let add = Body::Add {
        member: c.pk,
        certs: vec![met(&a, &c, 1)], // c never met b
        guardians: vec![],
        approvals: vec![],
        recovery: vec![],
        moves: Vec::new(),
    };
    let err = group.insert(msg(&a, g, 2, &[], 2, add)).unwrap_err();
    assert!(matches!(err, Reject::HaveNotMet(_, _)));
    assert!(!group.is_active(c.pk));
}

#[test]
fn approval_revocation_from_a_non_guardian_is_void() {
    let (a, b, kid, mum) = keys();
    let stranger = Key::new(9);
    // Group: a, b and kid (supervised by mum, who approved a and b).
    let salt = [7; 16];
    let g = firl_protocol::records::GroupId::derive(a.pk, &salt, "Park");
    let mut members = vec![a.pk, b.pk, kid.pk];
    members.sort();
    let approve = |c: &Key| Approval::sign(mum.pk, kid.pk, c.pk, 0, mum.signer()).unwrap();
    let body = Body::Create {
        name: "Park".into(),
        salt,
        members,
        certs: vec![met(&a, &b, 1), met(&a, &kid, 1), met(&b, &kid, 1)],
        guardians: vec![guardian(&mum, &kid)],
        approvals: vec![approve(&a), approve(&b)],
        recovery: vec![],
        moves: Vec::new(),
    };
    let mut group = Group::new(g);
    group.insert(msg(&a, g, 1, &[], 1, body)).unwrap();

    let fake = ApprovalRevocation::sign(stranger.pk, kid.pk, b.pk, 5, stranger.signer()).unwrap();
    let post = msg(
        &b,
        g,
        1,
        &[(&a, 1)],
        5,
        Body::Revoke(GroupRevocation::Approval(fake)),
    );
    assert_eq!(group.insert(post), Err(Reject::NotGuardian));
    assert!(group.is_active(kid.pk));

    let real = ApprovalRevocation::sign(mum.pk, kid.pk, b.pk, 6, mum.signer()).unwrap();
    let post = msg(
        &b,
        g,
        2,
        &[(&a, 1)],
        6,
        Body::Revoke(GroupRevocation::Approval(real)),
    );
    group.insert(post).unwrap();
    assert_eq!(group.status(kid.pk), Some(Status::Left));
}

#[test]
fn records_posted_by_someone_else_are_void() {
    let (a, b, c, _) = keys();
    let (g, create) = create(&a, &[&a, &b, &c], "Pizza");
    let mut group = Group::new(g);
    group.insert(create).unwrap();
    // b posts a vote signed by c: doesn't count as anybody's vote.
    let v = RemovalVote::sign(g, c.pk, a.pk, 2, c.signer()).unwrap();
    let err = group.insert(msg(&b, g, 1, &[(&a, 1)], 2, Body::Vote(v)));
    assert_eq!(err, Err(Reject::WrongRecord));
    // A vote for another group doesn't count either.
    let (other, _) = common::create(&a, &[&a, &b], "Other");
    let v = RemovalVote::sign(other, b.pk, a.pk, 2, b.signer()).unwrap();
    let err = group.insert(msg(&b, g, 2, &[(&a, 1)], 2, Body::Vote(v)));
    assert_eq!(err, Err(Reject::WrongRecord));
}

#[test]
fn unfriend_between_people_not_both_in_the_group_changes_nothing() {
    let (a, b, c, d) = keys();
    let (g, create) = create(&a, &[&a, &b, &c], "Pizza");
    let mut group = Group::new(g);
    group.insert(create).unwrap();
    let r = ContactRevocation::sign(a.pk, d.pk, 2, a.signer()).unwrap();
    group
        .insert(msg(
            &a,
            g,
            2,
            &[],
            2,
            Body::Revoke(GroupRevocation::Contact(r)),
        ))
        .unwrap();
    assert!(group.is_active(a.pk));
}

#[test]
fn messages_before_create_in_the_order_are_void() {
    // b writes a message that doesn't depend on the Create (a modified app).
    // Whether it sorts before the Create (void) or after (applied) depends
    // on hashes, but it's the same on every phone, whatever arrived first.
    let (a, b, _, _) = keys();
    let (g, create) = create(&a, &[&a, &b], "Pizza");
    let early = msg(&b, g, 1, &[], 0, chat("early"));
    let mut one = Group::new(g);
    one.insert(create.clone()).unwrap();
    let _ = one.insert(early.clone());
    let mut two = Group::new(g);
    let _ = two.insert(early);
    two.insert(create).unwrap();
    assert_eq!(one.outcomes_in_order(), two.outcomes_in_order());
}

/// c adds d. The other members acknowledge it. Then a posts an unfriend
/// of d with stale `deps` (claiming not to have seen the add).
fn settled_add_then_stale_unfriend(with_b_ack: bool) -> (Group, [Key; 4]) {
    let (a, b, c, d) = keys();
    let (g, create) = create(&a, &[&a, &b, &c], "Pizza");
    let add = Body::Add {
        member: d.pk,
        certs: vec![met(&d, &a, 1), met(&d, &b, 1), met(&d, &c, 1)],
        guardians: vec![],
        approvals: vec![],
        recovery: vec![],
        moves: Vec::new(),
    };
    let mut group = Group::new(g);
    group.insert(create).unwrap();
    group.insert(msg(&c, g, 1, &[(&a, 1)], 2, add)).unwrap();
    group
        .insert(msg(&d, g, 1, &[(&a, 1), (&c, 1)], 3, Body::Seen))
        .unwrap();
    let unfriend = ContactRevocation::sign(a.pk, d.pk, 100, a.signer()).unwrap();
    let stale = msg(
        &a,
        g,
        2,
        &[],
        100,
        Body::Revoke(GroupRevocation::Contact(unfriend)),
    );
    if with_b_ack {
        // b acknowledged the add before the unfriend existed.
        group
            .insert(msg(&b, g, 1, &[(&a, 1), (&c, 1)], 4, Body::Seen))
            .unwrap();
        // Its effect (a leaves at the add) is applied right after the add,
        // and the stale message itself is applied too, wherever the entry
        // ids put it among the concurrent messages (K31, ADR 0049).
        group.insert(stale).unwrap();
    } else {
        group.insert(stale).unwrap();
        // b's first message after the add has also seen the unfriend.
        group
            .insert(msg(&b, g, 1, &[(&a, 2), (&c, 1)], 101, Body::Seen))
            .unwrap();
    }
    (group, [a, b, c, d])
}

#[test]
fn a_stale_unfriend_cannot_undo_an_add_everyone_acknowledged() {
    let (group, [a, _, c, d]) = settled_add_then_stale_unfriend(true);
    assert_eq!(group.outcome(c.pk, 1), Some(&Outcome::Applied));
    assert!(group.is_active(d.pk));
    // The unfriend still has its forward effect: the unfriender leaves.
    assert_eq!(group.status(a.pk), Some(Status::Left));
}

#[test]
fn an_excused_revocation_is_never_void_by_its_own_effect_k31() {
    // K31 (ADR 0049): whichever way the entry ids order the stale unfriend
    // and the add, the unfriend is applied (its effect ran at the add), not
    // void because its author had already left by that very effect.
    let (a, b, c, d) = keys();
    let mut orders = BTreeSet::new();
    for at in 100..400 {
        // A different group name per date gives different entry ids, so the
        // acknowledgements land in both orders (see the comment above).
        let name = format!("Pizza {at}");
        let (g, create) = create(&a, &[&a, &b, &c], &name);
        let add = Body::Add {
            member: d.pk,
            certs: vec![met(&d, &a, 1), met(&d, &b, 1), met(&d, &c, 1)],
            guardians: vec![],
            approvals: vec![],
            recovery: vec![],
            moves: Vec::new(),
        };
        let unfriend = ContactRevocation::sign(a.pk, d.pk, at, a.signer()).unwrap();
        let stale = msg(
            &a,
            g,
            2,
            &[],
            at,
            Body::Revoke(GroupRevocation::Contact(unfriend)),
        );
        let mut group = Group::new(g);
        group.insert(create).unwrap();
        group.insert(msg(&c, g, 1, &[(&a, 1)], 2, add)).unwrap();
        group
            .insert(msg(&d, g, 1, &[(&a, 1), (&c, 1)], 3, Body::Seen))
            .unwrap();
        group
            .insert(msg(&b, g, 1, &[(&a, 1), (&c, 1)], 4, Body::Seen))
            .unwrap();
        assert_eq!(group.insert(stale), Ok(()), "dated {at}");
        assert_eq!(
            group.outcome(a.pk, 2),
            Some(&Outcome::Applied),
            "dated {at}"
        );
        assert!(group.is_active(d.pk));
        assert_eq!(group.status(a.pk), Some(Status::Left));
        assert!(group.matches_full_replay());
        let order = group.order();
        let pos = |k| order.iter().position(|x| *x == k).unwrap();
        // Entry ids (which depend on the protocol version) decide where the
        // stale unfriend lands. Dates where it comes before the add were
        // checked above all the same; the places tracked here are the two
        // after it: among the acknowledgements, or last.
        if pos((c.pk, 1)) > pos((a.pk, 2)) {
            continue;
        }
        orders.insert(pos((a.pk, 2)) == order.len() - 1);
    }
    // Both places were tried.
    assert_eq!(orders.len(), 2);
}

#[test]
fn an_unfriend_racing_an_add_before_the_unfrienders_own_add_still_counts_k156() {
    // K156: b adds e while c adds d; d (who saw only its own add) unfriends
    // c. The unfriend's effect runs at e's add, which everyone acknowledged
    // first. When the ids put e's add before d's, d isn't a member yet
    // there, so nothing happens: the unfriend must still take d out at its
    // own turn, not be skipped as if its effect had run.
    let (a, b, c, d) = keys();
    let e = Key::new(5);
    let mut orders = BTreeSet::new();
    for at in 100..160 {
        let (g, create) = create(&a, &[&a, &b, &c], "Pizza");
        let add = |who: &Key, other: &Key| Body::Add {
            member: who.pk,
            certs: vec![
                met(who, &a, 1),
                met(who, &b, 1),
                met(who, &c, 1),
                met(who, other, 1),
            ],
            guardians: vec![],
            approvals: vec![],
            recovery: vec![],
            moves: Vec::new(),
        };
        let unfriend = ContactRevocation::sign(d.pk, c.pk, at + 10, d.signer()).unwrap();
        let mut group = Group::new(g);
        group.insert(create).unwrap();
        group
            .insert(msg(&b, g, 1, &[(&a, 1)], at, add(&e, &d)))
            .unwrap();
        group
            .insert(msg(&c, g, 1, &[(&a, 1)], 2, add(&d, &e)))
            .unwrap();
        // Everyone but d acknowledges both adds (not d's unfriend).
        let both = [(&a, 1), (&b, 1), (&c, 1)];
        let others = |k: &Key| -> Vec<(&Key, u64)> {
            both.iter().copied().filter(|(m, _)| m.pk != k.pk).collect()
        };
        for (k, seq, t) in [(&a, 2, 1), (&e, 1, 2), (&b, 2, 3), (&c, 2, 4)] {
            group
                .insert(msg(k, g, seq, &others(k), at + t, Body::Seen))
                .unwrap();
        }
        group
            .insert(msg(
                &d,
                g,
                1,
                &[(&a, 1), (&c, 1)],
                at + 10,
                Body::Revoke(GroupRevocation::Contact(unfriend)),
            ))
            .unwrap();
        assert!(group.is_active(e.pk), "dated {at}");
        assert_eq!(
            group.outcome(d.pk, 1),
            Some(&Outcome::Applied),
            "dated {at}"
        );
        assert_eq!(group.status(d.pk), Some(Status::Left), "dated {at}");
        assert!(group.is_active(c.pk), "dated {at}");
        assert!(group.matches_full_replay());
        let order = group.order();
        let pos = |k| order.iter().position(|x| *x == k).unwrap();
        orders.insert(pos((b.pk, 1)) < pos((c.pk, 1)));
    }
    // Both orders of the two adds were tried.
    assert_eq!(orders.len(), 2);
}

#[test]
fn an_unacknowledged_add_still_loses_to_a_concurrent_unfriend() {
    let (group, [a, _, c, d]) = settled_add_then_stale_unfriend(false);
    assert!(matches!(
        group.outcome(c.pk, 1),
        Some(Outcome::Void(Reject::HaveNotMet(_, _)))
    ));
    assert!(!group.is_active(d.pk));
    assert!(group.is_active(a.pk));
}

#[test]
fn needs_ack_until_a_message_has_seen_the_change() {
    let (a, b, _, _) = keys();
    let (g, create) = create(&a, &[&a, &b], "Pizza");
    let mut group = Group::new(g);
    group.insert(create).unwrap();
    assert!(
        !group.needs_ack(a.pk),
        "the founder's Create is its own ack"
    );
    assert!(group.needs_ack(b.pk));
    group
        .insert(msg(&b, g, 1, &[(&a, 1)], 2, Body::Seen))
        .unwrap();
    assert!(!group.needs_ack(b.pk));
}

// ───────────────────────── times (K2) ─────────────────────────

/// A four-member group (a founds it at time 1) where a voted against d at
/// time 10, and c later posted a `Seen` at `seen_at`.
fn vote_then_seen(seen_at: u64) -> (Group, firl_protocol::records::GroupId, [Key; 4]) {
    let (a, b, c, d) = keys();
    let (g, create) = create(&a, &[&a, &b, &c, &d], "Pizza");
    let mut group = Group::new(g);
    group.insert(create).unwrap();
    let v = RemovalVote::sign(g, a.pk, d.pk, 10, a.signer()).unwrap();
    group.insert(msg(&a, g, 2, &[], 10, Body::Vote(v))).unwrap();
    group
        .insert(msg(&c, g, 1, &[(&a, 2)], seen_at, Body::Seen))
        .unwrap();
    (group, g, [a, b, c, d])
}

#[test]
fn a_message_dated_before_what_it_had_seen_is_void() {
    let (mut group, g, [a, b, c, _]) = vote_then_seen(500);
    // b had seen c's Seen at 500, but claims 499.
    let early = msg(&b, g, 1, &[(&a, 2), (&c, 1)], 499, Body::Seen);
    assert_eq!(group.insert(early), Err(Reject::Backdated));
    assert!(
        group.has(b.pk, 1),
        "kept in the log, like every void message"
    );
    // The same time as the latest thing seen is fine, and so is later.
    let same = msg(&b, g, 2, &[(&a, 2), (&c, 1)], 500, chat("hi"));
    assert_eq!(group.insert(same), Ok(()));
    let later = msg(&b, g, 3, &[(&a, 2), (&c, 1)], 501, chat("hi again"));
    assert_eq!(group.insert(later), Ok(()));
    // Its own earlier messages count too: b's #4 can't go back before #3.
    let own = msg(&b, g, 4, &[(&a, 2), (&c, 1)], 500, chat("back"));
    assert_eq!(group.insert(own), Err(Reject::Backdated));
}

#[test]
fn a_message_is_judged_by_everything_it_had_seen_not_only_its_deps() {
    // c's Seen at 500 depends on a's vote at 10; b then depends only on c's
    // Seen and must still be no earlier than 500 (and not earlier than a's
    // messages, which it saw through c).
    let (mut group, g, [_, b, c, _]) = vote_then_seen(500);
    let early = msg(&b, g, 1, &[(&c, 1)], 400, Body::Seen);
    assert_eq!(group.insert(early), Err(Reject::Backdated));
}

#[test]
fn a_backdated_vote_cannot_revive_an_expired_one() {
    use firl_protocol::records::VOTE_LIFETIME_SECS;
    // a's vote (10) expired before c's Seen.
    let late = 10 + VOTE_LIFETIME_SECS + 100;
    let (mut group, g, [a, b, c, d]) = vote_then_seen(late);
    // b completes the majority with a vote and a message both dated 20, as
    // if a's vote were still live: void, d stays.
    let v = RemovalVote::sign(g, b.pk, d.pk, 20, b.signer()).unwrap();
    let backdated = msg(&b, g, 1, &[(&a, 2), (&c, 1)], 20, Body::Vote(v));
    assert_eq!(group.insert(backdated), Err(Reject::Backdated));
    assert_eq!(group.status(d.pk), Some(Status::Active));
}

#[test]
fn vote_liveness_is_judged_at_the_posting_time() {
    use firl_protocol::records::VOTE_LIFETIME_SECS;
    let late = 10 + VOTE_LIFETIME_SECS + 100;
    let (mut group, g, [a, b, c, d]) = vote_then_seen(late);
    // An honest message time, but the vote record itself backdated to 20:
    // a's vote is judged at the message's time, when it had expired.
    let v = RemovalVote::sign(g, b.pk, d.pk, 20, b.signer()).unwrap();
    let post = msg(&b, g, 1, &[(&a, 2), (&c, 1)], late, Body::Vote(v));
    assert_eq!(group.insert(post), Ok(()));
    assert_eq!(group.status(d.pk), Some(Status::Active), "1 live vote of 3");
}

#[test]
fn a_vote_dated_after_its_message_is_void() {
    // Dating the vote later than its post would keep it live for longer.
    let (mut group, g, [a, b, c, d]) = vote_then_seen(500);
    let v = RemovalVote::sign(g, b.pk, d.pk, 900, b.signer()).unwrap();
    let post = msg(&b, g, 1, &[(&a, 2), (&c, 1)], 600, Body::Vote(v));
    assert_eq!(group.insert(post), Err(Reject::Backdated));
}

#[test]
fn honest_votes_at_the_posting_time_still_remove() {
    let (mut group, g, [a, b, c, d]) = vote_then_seen(500);
    let v = RemovalVote::sign(g, b.pk, d.pk, 600, b.signer()).unwrap();
    let post = msg(&b, g, 1, &[(&a, 2), (&c, 1)], 600, Body::Vote(v));
    assert_eq!(group.insert(post), Ok(()));
    assert_eq!(
        group.status(d.pk),
        Some(Status::Removed),
        "2 live votes of 3"
    );
}

/// Found by fuzzing (roadmap 1.11): a message numbered 0 made `would_wait`
/// (and `insert`) subtract 1 from 0, a panic wherever overflow is checked.
/// Number 0 never comes after anything, so it waits for good, as release
/// builds already decided.
#[test]
fn a_message_numbered_zero_waits_without_panicking() {
    let (a, b, _, _) = keys();
    let (g, env) = create(&a, &[&a, &b], "Pizza");
    let mut group = Group::new(g);
    group.insert(env).unwrap();
    let zero = msg(&b, g, 0, &[], 2, chat("zero"));
    assert!(group.would_wait(&zero));
    assert_eq!(group.insert(zero), Ok(()));
    assert!(!group.has(b.pk, 0));
    assert!(group.is_pending(b.pk, 0));
}

/// Found by fuzzing (roadmap 1.11): a sync `Fetch` from a member with
/// `from` after `to` made `range` panic (`BTreeMap::range`), so one member
/// could crash every phone it asked. An empty range holds nothing.
#[test]
fn a_backwards_range_is_empty() {
    let (a, b, _, _) = keys();
    let (g, env) = create(&a, &[&a, &b], "Pizza");
    let mut group = Group::new(g);
    group.insert(env).unwrap();
    assert_eq!(group.range(a.pk, 1, 1).len(), 1);
    assert!(group.range(a.pk, 2, 1).is_empty());
    assert!(group.range(a.pk, u64::MAX, 0).is_empty());
}

/// K7 (ADR 0053): racing removal votes whose cut-offs undo each other.
/// a, p and y vote q out; y's vote completes it. a and z vote y out; z's
/// vote, which hadn't seen y's, completes it only once q is gone. With y's
/// vote applied, q is out and z's vote removes y, which cuts off y's vote;
/// without it, q stays and z's vote removes nobody, so y's vote counts
/// again: no set of cut-offs is stable. Returns the group, or `None` when
/// the entry ids put z's vote first (then it simply removes nobody).
fn racing_votes(z_at: u64) -> Option<(Group, [Key; 5])> {
    let [a, y, z, q, p] = [1, 2, 3, 4, 5].map(Key::new);
    let (g, create) = create(&a, &[&a, &y, &z, &q, &p], "Pizza");
    let vote = |by: &Key, target: &Key, at: u64| {
        Body::Vote(RemovalVote::sign(g, by.pk, target.pk, at, by.signer()).unwrap())
    };
    let msgs = vec![
        create,
        msg(&a, g, 2, &[], 10, vote(&a, &q, 10)),
        msg(&a, g, 3, &[], 11, vote(&a, &y, 11)),
        msg(&p, g, 1, &[(&a, 1)], 12, vote(&p, &q, 12)),
        msg(&y, g, 1, &[(&a, 3), (&p, 1)], 13, vote(&y, &q, 13)),
        msg(&z, g, 1, &[(&a, 3)], z_at, vote(&z, &y, z_at)),
    ];
    let mut group = Group::new(g);
    for m in &msgs {
        let _ = group.insert(m.clone());
    }
    let order = group.order();
    let pos = |k| order.iter().position(|x| *x == k).unwrap();
    (pos((y.pk, 1)) < pos((z.pk, 1))).then_some((group, [a, y, z, q, p]))
}

#[test]
fn racing_removals_that_undo_each_other_stop_at_the_round_bound_k7() {
    let (group, [a, y, z, q, p]) = (20..60)
        .find_map(racing_votes)
        .expect("some date puts y's vote first");
    // There is no fixed point: the replay stops at the bound and keeps
    // every cut-off it found (ADR 0022, ADR 0053). Deterministic, so every
    // phone agrees; but y's vote is void although y stays a member: more
    // was cut off than a fixed point would need (K7).
    assert_eq!(group.most_replay_rounds(), firl_rules::REPLAY_ROUNDS + 1);
    assert!(matches!(
        group.outcome(y.pk, 1),
        Some(Outcome::Void(Reject::Removed { .. }))
    ));
    for k in [&a, &y, &z, &q, &p] {
        assert!(group.is_active(k.pk));
    }
    assert!(group.matches_full_replay());
    // The same messages in the opposite order give the same outcomes.
    let mut again = Group::new(group.id());
    let mut all: Vec<_> = group.envelopes().cloned().collect();
    all.reverse();
    for m in all {
        let _ = again.insert(m);
    }
    assert_eq!(again.outcomes_in_order(), group.outcomes_in_order());
    assert_eq!(again.active_members(), group.active_members());
}
