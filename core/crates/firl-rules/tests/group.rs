//! `firl_rules::Group`: what gets stored, what waits, and what is void.

mod common;

use common::{create, guardian, met, msg, Key};
use firl_protocol::records::{
    Approval, ApprovalRevocation, Body, ContactRevocation, GroupRevocation, RemovalVote,
};
use firl_protocol::ProtocolVersion;
use firl_rules::{Group, Outcome, Reject, Status};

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
    let one = msg(&a, g, 2, &[], 2, Body::Text("one".into()));
    let two = msg(&a, g, 2, &[], 2, Body::Text("two".into()));
    group.insert(one.clone()).unwrap();
    group.insert(one).unwrap(); // a duplicate is fine
    assert_eq!(
        group.insert(two),
        Err(Reject::Equivocation {
            author: a.pk,
            seq: 2
        })
    );
    assert_eq!(group.texts()[0].2, "one");
}

#[test]
fn depending_on_yourself_is_refused() {
    let (a, b, _, _) = keys();
    let (g, create) = create(&a, &[&a, &b], "Pizza");
    let mut group = Group::new(g);
    group.insert(create).unwrap();
    let bad = msg(&a, g, 2, &[(&a, 1)], 2, Body::Text("x".into()));
    assert_eq!(group.insert(bad), Err(Reject::BadDeps));
}

#[test]
fn messages_wait_for_what_they_depend_on() {
    let (a, b, _, _) = keys();
    let (g, create) = create(&a, &[&a, &b], "Pizza");
    let a2 = msg(&a, g, 2, &[], 2, Body::Text("a2".into()));
    let b1 = msg(&b, g, 1, &[(&a, 2)], 3, Body::Text("b1".into()));
    let mut group = Group::new(g);
    group.insert(b1).unwrap();
    group.insert(a2).unwrap();
    assert_eq!(group.pending_count(), 2, "nothing without the Create");
    group.insert(create).unwrap();
    assert_eq!(group.pending_count(), 0);
    assert_eq!(group.texts().len(), 2);
}

#[test]
fn strangers_messages_never_enter_the_log() {
    let (a, b, _, eve) = keys();
    let (g, create) = create(&a, &[&a, &b], "Pizza");
    let mut group = Group::new(g);
    group.insert(create).unwrap();
    let spam = msg(&eve, g, 1, &[], 2, Body::Text("buy now".into()));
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
    let early = msg(&b, g, 1, &[], 0, Body::Text("early".into()));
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
