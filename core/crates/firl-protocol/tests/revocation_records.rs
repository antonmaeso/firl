//! Unfriend, approval revocation, guardianship end and removal votes
//! (roadmap 1.3): valid, forged and expired / out-of-date cases.

mod common;

use common::{met, Key};
use firl_protocol::records::*;
use firl_protocol::{from_frame, to_frame, ProtocolVersion, Record, VersionError};

fn round_trips<R: Record + PartialEq + std::fmt::Debug>(r: &R) {
    let back: R = from_frame(&to_frame(r)).unwrap();
    assert_eq!(&back, r);
}

const NEWER: ProtocolVersion = ProtocolVersion(ProtocolVersion::CURRENT.0 + 1);

// ───────────────────────── ContactRevocation (unfriend) ─────────────────────────

#[test]
fn unfriend_valid_and_round_trips() {
    let (alice, bob) = (Key::new(1), Key::new(2));
    let r = ContactRevocation::sign(alice.pk, bob.pk, 500, alice.signer()).unwrap();
    assert_eq!(r.verify(), Ok(()));
    round_trips(&r);
}

#[test]
fn unfriend_forged_by_someone_else_is_rejected() {
    // Mallory can't make Alice unfriend Bob (which would make Alice leave
    // their groups).
    let (alice, bob, mallory) = (Key::new(1), Key::new(2), Key::new(3));
    let r = ContactRevocation::sign(alice.pk, bob.pk, 500, mallory.signer()).unwrap();
    assert_eq!(r.verify(), Err(RecordError::BadSignature));
    let mut r = ContactRevocation::sign(alice.pk, bob.pk, 500, alice.signer()).unwrap();
    r.other = mallory.pk;
    assert_eq!(r.verify(), Err(RecordError::BadSignature));
}

#[test]
fn unfriending_yourself_is_malformed() {
    let alice = Key::new(1);
    let r = ContactRevocation::sign(alice.pk, alice.pk, 500, alice.signer()).unwrap();
    assert!(matches!(r.verify(), Err(RecordError::Malformed(_))));
}

#[test]
fn unfriend_cancels_earlier_meetings_only() {
    let (alice, bob, carol) = (Key::new(1), Key::new(2), Key::new(3));
    let r = ContactRevocation::sign(alice.pk, bob.pk, 500, alice.signer()).unwrap();
    assert!(r.revokes(&met(&alice, &bob, 100)));
    assert!(
        r.revokes(&met(&bob, &alice, 500)),
        "either order, same time"
    );
    assert!(
        !r.revokes(&met(&alice, &bob, 501)),
        "meeting again later counts"
    );
    assert!(
        !r.revokes(&met(&alice, &carol, 100)),
        "other contacts unaffected"
    );
}

#[test]
fn unfriend_from_a_newer_app_is_rejected() {
    let (alice, bob) = (Key::new(1), Key::new(2));
    let mut r = ContactRevocation::sign(alice.pk, bob.pk, 500, alice.signer()).unwrap();
    r.version = NEWER;
    r.sig = alice.sign(&r.signing_bytes()).unwrap();
    assert_eq!(
        r.verify(),
        Err(RecordError::Version(VersionError::TooNew(NEWER)))
    );
}

// ───────────────────────── ApprovalRevocation ─────────────────────────

#[test]
fn approval_revocation_valid_and_round_trips() {
    let (mum, kid, sam) = (Key::new(1), Key::new(2), Key::new(3));
    let r = ApprovalRevocation::sign(mum.pk, kid.pk, sam.pk, 500, mum.signer()).unwrap();
    assert_eq!(r.verify(), Ok(()));
    round_trips(&r);
}

#[test]
fn approval_revocation_forged_is_rejected() {
    // The kid can't sign a revocation in the parent's name.
    let (mum, kid, sam) = (Key::new(1), Key::new(2), Key::new(3));
    let r = ApprovalRevocation::sign(mum.pk, kid.pk, sam.pk, 500, kid.signer()).unwrap();
    assert_eq!(r.verify(), Err(RecordError::BadSignature));
    let mut r = ApprovalRevocation::sign(mum.pk, kid.pk, sam.pk, 500, mum.signer()).unwrap();
    r.created_at = 400; // backdated to cover fewer approvals
    assert_eq!(r.verify(), Err(RecordError::BadSignature));
}

#[test]
fn approval_revocation_of_the_child_itself_is_malformed() {
    let (mum, kid) = (Key::new(1), Key::new(2));
    let r = ApprovalRevocation::sign(mum.pk, kid.pk, kid.pk, 500, mum.signer()).unwrap();
    assert!(matches!(r.verify(), Err(RecordError::Malformed(_))));
}

#[test]
fn approval_revocation_cancels_earlier_approvals_from_any_parent() {
    let (mum, dad, kid, sam, eve) = (
        Key::new(1),
        Key::new(2),
        Key::new(3),
        Key::new(4),
        Key::new(5),
    );
    let r = ApprovalRevocation::sign(mum.pk, kid.pk, sam.pk, 500, mum.signer()).unwrap();
    let by_mum = Approval::sign(mum.pk, kid.pk, sam.pk, 100, mum.signer()).unwrap();
    let by_dad = Approval::sign(dad.pk, kid.pk, sam.pk, 200, dad.signer()).unwrap();
    let again = Approval::sign(mum.pk, kid.pk, sam.pk, 501, mum.signer()).unwrap();
    let other = Approval::sign(mum.pk, kid.pk, eve.pk, 100, mum.signer()).unwrap();
    assert!(r.revokes(&by_mum));
    assert!(r.revokes(&by_dad), "revocations win when parents disagree");
    assert!(!r.revokes(&again), "approving again later counts");
    assert!(!r.revokes(&other), "other contacts unaffected");
}

// ───────────────────────── GuardianshipEnd ─────────────────────────

fn link(parent: &Key, child: &Key, at: u64, ends_at: Option<u64>) -> GuardianCert {
    let body = GuardianBody {
        version: ProtocolVersion::CURRENT,
        parent: parent.pk,
        child: child.pk,
        created_at: at,
        ends_at,
    };
    GuardianCert::sign(body, parent.signer(), child.signer()).unwrap()
}

#[test]
fn guardianship_end_valid_and_round_trips() {
    let (mum, kid) = (Key::new(1), Key::new(2));
    let r = GuardianshipEnd::sign(mum.pk, kid.pk, 500, mum.signer()).unwrap();
    assert_eq!(r.verify(), Ok(()));
    round_trips(&r);
}

#[test]
fn guardianship_end_forged_by_the_child_is_rejected() {
    let (mum, kid) = (Key::new(1), Key::new(2));
    let r = GuardianshipEnd::sign(mum.pk, kid.pk, 500, kid.signer()).unwrap();
    assert_eq!(r.verify(), Err(RecordError::BadSignature));
    let r = GuardianshipEnd::sign(kid.pk, kid.pk, 500, kid.signer()).unwrap();
    assert!(matches!(r.verify(), Err(RecordError::Malformed(_))));
}

#[test]
fn guardianship_end_ends_only_that_parents_earlier_link() {
    let (mum, dad, kid) = (Key::new(1), Key::new(2), Key::new(3));
    let r = GuardianshipEnd::sign(mum.pk, kid.pk, 500, mum.signer()).unwrap();
    assert!(r.ends(&link(&mum, &kid, 100, None)));
    assert!(
        !r.ends(&link(&dad, &kid, 100, None)),
        "Dad still supervises"
    );
    assert!(
        !r.ends(&link(&mum, &kid, 600, None)),
        "linking again later counts"
    );
}

#[test]
fn guardian_link_expires_at_its_end_date() {
    let (mum, kid) = (Key::new(1), Key::new(2));
    let until_16 = link(&mum, &kid, 100, Some(1_000));
    assert!(until_16.verify());
    assert!(until_16.is_active_at(999));
    assert!(!until_16.is_active_at(1_000));
    assert!(link(&mum, &kid, 100, None).is_active_at(u64::MAX));
    // An end date before the start can never be valid.
    assert!(!link(&mum, &kid, 100, Some(100)).verify());
    // The end date is signed: the child can't push it earlier on their own.
    let mut early = until_16.clone();
    early.body.ends_at = Some(200);
    assert!(!early.verify());
}

// ───────────────────────── RemovalVote ─────────────────────────

fn vote(voter: &Key, target: &Key, at: u64) -> RemovalVote {
    let g = GroupId::derive(voter.pk, &[0; 16], "Pizza");
    RemovalVote::sign(g, voter.pk, target.pk, at, voter.signer()).unwrap()
}

#[test]
fn removal_vote_valid_and_round_trips() {
    let (alice, bob) = (Key::new(1), Key::new(2));
    let v = vote(&alice, &bob, 1_000);
    assert_eq!(v.verify(), Ok(()));
    round_trips(&v);
}

#[test]
fn removal_vote_forged_is_rejected() {
    let (alice, bob, mallory) = (Key::new(1), Key::new(2), Key::new(3));
    // Mallory casts a vote in Alice's name.
    let mut v = vote(&alice, &bob, 1_000);
    v.sig = mallory.sign(&v.signing_bytes()).unwrap();
    assert_eq!(v.verify(), Err(RecordError::BadSignature));
    // Or re-targets Alice's vote at someone else.
    let mut v = vote(&alice, &bob, 1_000);
    v.target = mallory.pk;
    assert_eq!(v.verify(), Err(RecordError::BadSignature));
    // Or moves it to another group.
    let mut v = vote(&alice, &bob, 1_000);
    v.group = GroupId([9; 32]);
    assert_eq!(v.verify(), Err(RecordError::BadSignature));
}

#[test]
fn voting_against_yourself_is_malformed() {
    let alice = Key::new(1);
    assert!(matches!(
        vote(&alice, &alice, 1_000).verify(),
        Err(RecordError::Malformed(_))
    ));
}

#[test]
fn removal_vote_expires_after_7_days() {
    let (alice, bob) = (Key::new(1), Key::new(2));
    let v = vote(&alice, &bob, 1_000);
    assert_eq!(v.expires_at(), 1_000 + VOTE_LIFETIME_SECS);
    assert!(!v.is_live_at(999), "doesn't count before it was cast");
    assert!(v.is_live_at(1_000));
    assert!(v.is_live_at(1_000 + VOTE_LIFETIME_SECS - 1));
    assert!(!v.is_live_at(1_000 + VOTE_LIFETIME_SECS));
    // No overflow near the end of time.
    let late = vote(&alice, &bob, u64::MAX - 1);
    assert_eq!(late.expires_at(), u64::MAX);
}

#[test]
fn removal_vote_from_an_older_app_is_rejected() {
    let (alice, bob) = (Key::new(1), Key::new(2));
    let mut v = vote(&alice, &bob, 1_000);
    let old = ProtocolVersion(ProtocolVersion::OLDEST_SUPPORTED.0 - 1);
    v.version = old;
    v.sig = alice.sign(&v.signing_bytes()).unwrap();
    assert_eq!(
        v.verify(),
        Err(RecordError::Version(VersionError::TooOld(old)))
    );
}
