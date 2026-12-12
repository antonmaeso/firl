//! Roadmap 1.9: a simulator run replays from one seed number.

use firl_prototype::seed;
use firl_prototype::sim::Sim;

/// Everything about a small run that comes from randomness, except
/// ciphertexts (vodozemac draws its own randomness; K19).
fn fingerprint(seed: u64) -> Vec<String> {
    let mut sim = Sim::seeded(seed, &["Alice", "Bob", "Carol"]);
    sim.all_meet(&["Alice", "Bob", "Carol"]);
    let g = sim
        .create_group("Alice", "Hikers", &["Bob", "Carol"])
        .unwrap();
    let mut out = Vec::new();
    for name in ["Alice", "Bob", "Carol"] {
        out.push(format!("{:?}", sim.id(name)));
        out.push(sim.recovery_words(name));
        out.push(format!("{:?}", sim.phone(name).pickle_key));
        out.push(format!("{:?}", sim.phone(name).contacts[0].body));
    }
    out.push(format!("{g:?}"));
    out.push(format!("{}", sim.world.next_u64()));
    out
}

#[test]
fn the_same_seed_gives_the_same_world() {
    assert_eq!(fingerprint(7), fingerprint(7));
}

#[test]
fn different_seeds_give_different_worlds() {
    let (a, b) = (fingerprint(7), fingerprint(8));
    assert!(a.iter().zip(&b).all(|(x, y)| x != y), "{a:?}\n{b:?}");
}

#[test]
fn a_seeded_world_remembers_its_seed_and_an_unseeded_one_is_random() {
    let sim = Sim::seeded(99, &["Alice"]);
    assert_eq!(sim.seed, Some(99));
    seed::unseed();
    let (a, b) = (Sim::new(&["Alice"]), Sim::new(&["Alice"]));
    assert_eq!(a.seed, None);
    assert_ne!(a.phones[0].identity.id(), b.phones[0].identity.id());
}
