//! Dev builds only (ADR 0066): with fewer vouches set on every phone, one or
//! two friends bring a lost phone back. One test in its own binary: the
//! number is process-wide, so it must not change under the other Three
//! Amigos tests (`amigos.rs`), which run with the rules' 3.

mod amigos_world;

use amigos_world::*;
use firl_node::dev_vouches;

#[test]
fn with_fewer_vouches_set_one_friend_brings_a_phone_back() {
    // Off by default: the rules' 3, and fewer than 3 friends can't be chosen.
    assert_eq!(dev_vouches::needed(), None);
    let mut sim = Sim::new();
    for _ in 0..3 {
        sim.phone(false);
    }
    sim.meet(0, 1);
    sim.meet(0, 2);
    assert!(block_on(sim.d(0).choose_recovery_friends(&[sim.id(1)], None)).is_err());

    // Every phone in the test: 1 friend must vouch.
    dev_vouches::set(1);
    assert_eq!(dev_vouches::needed(), Some(1));
    block_on(sim.d(0).choose_recovery_friends(&[sim.id(1)], None)).unwrap();
    sim.settle();
    sim.later(2 * DAY);
    sim.settle();
    sim.lose(0);

    // A new phone meets the one friend, who vouches: that's enough.
    let (n, _) = sim.phone(false);
    sim.meet(n, 1);
    block_on(sim.d(1).vouch_for(sim.id(n), sim.id(0))).unwrap();
    let lost = sim.d(n).node().lost_key().unwrap();
    assert_eq!(lost.needed, 1);
    block_on(sim.d(n).choose_vouchers(&[sim.id(1)])).unwrap();
    block_on(sim.d(n).ask_vouches());
    assert!(sim.d(n).node().lost_key().unwrap().done);

    // Contact 2 follows after 48 hours, as always.
    sim.later(3 * DAY);
    sim.look();
    sim.later(2 * DAY);
    sim.look();
    assert!(sim.knows(2, n) && !sim.knows(2, 0), "the contact follows");

    // Back to the rules: 3 or anything else.
    dev_vouches::set(3);
    assert_eq!(dev_vouches::needed(), None);
    dev_vouches::set(0);
    assert_eq!(dev_vouches::needed(), None);
}
