//! A newer recovery cert posted into a group (ADR 0063 part 6, protocol
//! version 2): it counts 48 hours after it is posted, unless the key
//! cancels in between, so whoever holds an unlocked phone can't swap in
//! their own friends at once.

mod common;

use common::{create, create_with_recovery, msg, recovery_cert, rotation, Key};
use firl_protocol::records::{
    Authority, Body, Envelope, GroupId, KeyChange, KeyChangeCancel, RecoveryBody, RecoveryCert,
    SOCIAL_RECOVERY_DELAY_SECS as WAIT,
};
use firl_protocol::ProtocolVersion;
use firl_rules::{Group, Outcome, Reject};
use proptest::prelude::*;

/// a, b, c in a group; a has no recovery cert yet (no words at install).
struct World {
    a: Key,
    b: Key,
    g: GroupId,
    group: Group,
}

fn world() -> World {
    let (a, b, c) = (Key::new(1), Key::new(2), Key::new(3));
    let (g, create) = create(&a, &[&a, &b, &c], "Pizza");
    let mut group = Group::new(g);
    group.insert(create).unwrap();
    World { a, b, g, group }
}

/// `key`'s cert naming `friends`, made at `at`.
fn cert_at(key: &Key, friends: &[&Key], at: u64) -> RecoveryCert {
    let mut f: Vec<_> = friends.iter().map(|k| k.pk).collect();
    f.sort();
    let body = RecoveryBody {
        version: ProtocolVersion::CURRENT,
        key: key.pk,
        recovery: None,
        friends: f,
        created_at: at,
    };
    RecoveryCert::sign(body, key.signer(), |_| unreachable!()).unwrap()
}

fn keys(range: std::ops::Range<u8>) -> Vec<Key> {
    range.map(Key::new).collect()
}

/// a's friends `fr` move a to key 20, signing at `created_at`.
fn friends_move(a: &Key, fr: &[Key], created_at: u64) -> KeyChange {
    let mut ks: Vec<&Key> = fr.iter().collect();
    ks.sort_by_key(|k| k.pk);
    let auth = Authority::Friends(ks.iter().map(|k| k.pk).collect());
    rotation(a, &Key::new(20), created_at, auth, &ks, None)
}

fn post(
    w: &mut World,
    by: &Key,
    seq: u64,
    deps: &[(&Key, u64)],
    at: u64,
    c: KeyChange,
) -> Result<(), Reject> {
    let r = w
        .group
        .insert(msg(by, w.g, seq, deps, at, Body::KeyChange(c)));
    assert!(
        w.group.matches_full_replay(),
        "incremental state != full replay"
    );
    r
}

#[test]
fn a_cert_posted_later_counts_48_hours_after_it_is_posted() {
    let mut w = world();
    let fr = keys(11..14);
    let a1 = Key::new(1);
    let update = KeyChange::RecoveryUpdate(cert_at(&w.a, &fr.iter().collect::<Vec<_>>(), 100));
    post(&mut w, &a1, 2, &[], 100, update).unwrap();
    // Signed before the cert counted: no authority, even once its own wait is over.
    let early = friends_move(&w.a, &fr, 100 + WAIT - 1);
    let b = Key::new(2);
    assert_eq!(
        post(&mut w, &b, 1, &[(&a1, 2)], 100 + 2 * WAIT, early),
        Err(Reject::NoAuthority)
    );
    let on_time = friends_move(&w.a, &fr, 100 + WAIT);
    post(&mut w, &b, 2, &[(&a1, 2)], 100 + 2 * WAIT, on_time).unwrap();
    assert!(w.group.is_active(Key::new(20).pk));
    assert!(!w.group.is_active(w.a.pk));
}

/// 🔒 The old phone's cancel stops a cert someone else posted with it.
#[test]
fn the_key_can_cancel_a_cert_during_its_wait() {
    let mut w = world();
    let thieves = keys(60..63);
    let a1 = Key::new(1);
    let update = KeyChange::RecoveryUpdate(cert_at(&w.a, &thieves.iter().collect::<Vec<_>>(), 100));
    post(&mut w, &a1, 2, &[], 100, update).unwrap();
    let cancel = KeyChangeCancel::sign(w.a.pk, 150, w.a.signer()).unwrap();
    post(&mut w, &a1, 3, &[], 150, KeyChange::Cancel(cancel)).unwrap();
    let mv = friends_move(&w.a, &thieves, 100 + WAIT);
    let b = Key::new(2);
    assert_eq!(
        post(&mut w, &b, 1, &[(&a1, 3)], 100 + 2 * WAIT, mv),
        Err(Reject::NoAuthority)
    );
    assert!(w.group.is_active(w.a.pk));
}

/// 🔒 While a new cert waits, the friends of the cert in force keep their
/// power, and the new friends have none.
#[test]
fn until_it_counts_the_old_friends_decide() {
    let (a, b, c) = (Key::new(1), Key::new(2), Key::new(3));
    let old = keys(11..14);
    let new = keys(60..63);
    let cert = recovery_cert(&a, None, &old.iter().collect::<Vec<_>>());
    let (g, create) = create_with_recovery(&a, &[&a, &b, &c], vec![cert]);
    let mut group = Group::new(g);
    group.insert(create).unwrap();
    let mut w = World { a, b, g, group };
    let a1 = Key::new(1);
    let update = KeyChange::RecoveryUpdate(cert_at(&w.a, &new.iter().collect::<Vec<_>>(), 100));
    post(&mut w, &a1, 2, &[], 100, update).unwrap();
    let b2 = Key::new(2);
    let by_new = friends_move(&w.a, &new, 200);
    assert_eq!(
        post(&mut w, &b2, 1, &[(&a1, 2)], 200 + WAIT, by_new),
        Err(Reject::NoAuthority)
    );
    let by_old = friends_move(&w.a, &old, 200);
    post(&mut w, &b2, 2, &[(&a1, 2)], 200 + WAIT, by_old).unwrap();
    assert!(w.group.is_active(Key::new(20).pk));
}

#[test]
fn only_the_key_itself_posts_its_cert() {
    let mut w = world();
    let fr = keys(11..14);
    let b = Key::new(2);
    let update = KeyChange::RecoveryUpdate(cert_at(&w.a, &fr.iter().collect::<Vec<_>>(), 100));
    assert_eq!(
        post(&mut w, &b, 1, &[(&Key::new(1), 1)], 100, update),
        Err(Reject::WrongRecord)
    );
}

#[test]
fn an_older_cert_cant_replace_a_newer_one() {
    let mut w = world();
    let a1 = Key::new(1);
    let fr = keys(11..14);
    let fr: Vec<&Key> = fr.iter().collect();
    let first = KeyChange::RecoveryUpdate(cert_at(&w.a, &fr, 100));
    post(&mut w, &a1, 2, &[], 100, first).unwrap();
    let older = KeyChange::RecoveryUpdate(cert_at(&w.a, &fr, 100));
    assert_eq!(
        post(&mut w, &a1, 3, &[], 101, older),
        Err(Reject::StaleRecoveryCert)
    );
}

#[test]
fn a_cert_dated_after_its_message_is_refused() {
    let mut w = world();
    let a1 = Key::new(1);
    let fr = keys(11..14);
    let late = KeyChange::RecoveryUpdate(cert_at(&w.a, &fr.iter().collect::<Vec<_>>(), 500));
    assert_eq!(post(&mut w, &a1, 2, &[], 100, late), Err(Reject::Backdated));
}

/// 🔒 A forged cert (not signed by the key) is refused.
#[test]
fn a_forged_cert_is_refused() {
    let mut w = world();
    let a1 = Key::new(1);
    let fr = keys(11..14);
    let mut forged = cert_at(&w.a, &fr.iter().collect::<Vec<_>>(), 100);
    forged.sig_key = cert_at(&Key::new(9), &fr.iter().collect::<Vec<_>>(), 100).sig_key;
    let r = post(&mut w, &a1, 2, &[], 100, KeyChange::RecoveryUpdate(forged));
    assert!(matches!(r, Err(Reject::BadRecord(_))), "{r:?}");
}

#[test]
fn the_group_says_which_cert_counts_when() {
    let mut w = world();
    let a1 = Key::new(1);
    let fr = keys(11..14);
    let cert = cert_at(&w.a, &fr.iter().collect::<Vec<_>>(), 100);
    post(
        &mut w,
        &a1,
        2,
        &[],
        100,
        KeyChange::RecoveryUpdate(cert.clone()),
    )
    .unwrap();
    assert_eq!(w.group.recovery_cert_at(w.a.pk, 100 + WAIT - 1), None);
    assert_eq!(w.group.recovery_cert_at(w.a.pk, 100 + WAIT), Some(&cert));
    let _ = &w.b;
}

// ---------- property: any order, same result ----------

/// Random histories of a's cert updates, a's cancels and friends' moves by
/// the first or second list of friends, at random times.
fn history(steps: &[(u8, u8)]) -> Vec<Envelope> {
    let (a, b, c) = (Key::new(1), Key::new(2), Key::new(3));
    let first = keys(11..14);
    let second = keys(60..63);
    let (g, create) = create(&a, &[&a, &b, &c], "P");
    let mut out = vec![create];
    let (mut sa, mut sb) = (1u64, 0u64);
    for (i, &(what, t)) in steps.iter().enumerate() {
        let at = 100 + u64::from(t) * 3_600;
        let env = match what % 4 {
            0 | 1 => {
                let fr = if what % 4 == 0 { &first } else { &second };
                sa += 1;
                let cert = cert_at(&a, &fr.iter().collect::<Vec<_>>(), at - (i as u64 % 2));
                msg(
                    &a,
                    g,
                    sa,
                    &[],
                    at,
                    Body::KeyChange(KeyChange::RecoveryUpdate(cert)),
                )
            }
            2 => {
                sa += 1;
                let cancel = KeyChangeCancel::sign(a.pk, at, a.signer()).unwrap();
                msg(
                    &a,
                    g,
                    sa,
                    &[],
                    at,
                    Body::KeyChange(KeyChange::Cancel(cancel)),
                )
            }
            _ => {
                let fr = if t % 2 == 0 { &first } else { &second };
                sb += 1;
                let mv = friends_move(&a, fr, at);
                msg(&b, g, sb, &[(&a, sa)], at + WAIT, Body::KeyChange(mv))
            }
        };
        out.push(env);
    }
    out
}

fn run(msgs: &[Envelope]) -> Group {
    let mut g = Group::new(msgs[0].group);
    for m in msgs {
        let _ = g.insert(m.clone());
        assert!(g.matches_full_replay(), "incremental state != full replay");
    }
    g
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// 🔒 Same messages, same outcome in any order; and a friends' move
    /// applies only if its friends are in a cert that counted when it was
    /// signed.
    #[test]
    fn cert_updates_agree_in_any_order(
        steps in proptest::collection::vec((any::<u8>(), 0u8..120), 1..10),
        seed in any::<u64>(),
    ) {
        let msgs = history(&steps);
        let mut shuffled = msgs.clone();
        let mut s = seed;
        for i in (1..shuffled.len()).rev() {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            shuffled.swap(i, (s >> 33) as usize % (i + 1));
        }
        let mut reversed = msgs.clone();
        reversed.reverse();
        let (x, y, z) = (run(&msgs), run(&shuffled), run(&reversed));
        prop_assert_eq!(x.outcomes_in_order(), y.outcomes_in_order());
        prop_assert_eq!(x.outcomes_in_order(), z.outcomes_in_order());
        prop_assert_eq!(x.active_members(), y.active_members());
        let a = Key::new(1).pk;
        for m in &msgs {
            if let Body::KeyChange(KeyChange::Rotation { rotation, .. }) = &m.body {
                if x.outcome(m.author, m.seq) == Some(&Outcome::Applied) {
                    let Authority::Friends(fr) = &rotation.body.authority else { continue };
                    let cert = x.recovery_cert_at(a, rotation.body.created_at);
                    prop_assert!(cert.is_some_and(|c| fr.iter().all(|f| c.body.friends.contains(f))));
                }
            }
        }
    }
}
