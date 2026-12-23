//! K220 probe (not for merge): does the late-cancel fault also reach the
//! friends move already on main (ADR 0063)?

mod common;

use common::{create_with_recovery, msg, recovery_cert, rotation, Key};
use firl_protocol::records::{
    Authority, Body, KeyChange, KeyChangeCancel, SOCIAL_RECOVERY_DELAY_SECS,
};
use firl_rules::{Group, Reject};

const DAY2: u64 = SOCIAL_RECOVERY_DELAY_SECS;

#[test]
fn k220_main_friends_move_late_cancel() {
    let (a, b, c, r) = (Key::new(1), Key::new(2), Key::new(3), Key::new(10));
    let f: Vec<Key> = (11..14).map(Key::new).collect();
    let fr: Vec<&Key> = f.iter().collect();
    let cert = recovery_cert(&a, Some(&r), &fr);
    let (g, create) = create_with_recovery(&a, &[&a, &b, &c], vec![cert]);
    let mut group = Group::new(g);
    group.insert(create).unwrap();
    let a2 = Key::new(20);
    let mut ks: Vec<&Key> = f.iter().collect();
    ks.sort_by_key(|k| k.pk);
    let auth = Authority::Friends(ks.iter().map(|k| k.pk).collect());
    let mv = rotation(&a, &a2, 100, auth, &ks, None);
    let r1 = group.insert(msg(&b, g, 1, &[(&a, 1)], 100, Body::KeyChange(mv)));
    eprintln!("K220 main: move {r1:?}");
    let due = 100 + DAY2;
    let mv_ok = group.insert(msg(&b, g, 2, &[(&a, 1)], due, Body::KeyChange(rotation(&a, &a2, 100, Authority::Friends(ks.iter().map(|k| k.pk).collect()), &ks, None))));
    eprintln!("K220 main: friends move re-posted at due {mv_ok:?}, active = {}", group.is_active(a2.pk));
    // Forged cancel by the old key, dated inside the friends' wait, inserted after completion.
    let cancel = KeyChangeCancel::sign(a.pk, 150, a.signer()).unwrap();
    let res = group.insert(msg(&a, g, 2, &[], 150, Body::KeyChange(KeyChange::Cancel(cancel))));
    eprintln!("K220 main: forged cancel dated 150 after completion {res:?}, new key active = {}", group.is_active(a2.pk));
    let _ = Reject::Cancelled;
}
