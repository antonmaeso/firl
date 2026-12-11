//! A story with simulated phones. Run: cargo run --example demo

use firl_prototype::sim::Sim;

fn main() {
    let mut sim = Sim::new(&["Alice", "Bob", "Carol", "Eve"]);

    println!("— Alice, Bob and Carol meet at a party and scan each other's QR codes.");
    sim.all_meet(&["Alice", "Bob", "Carol"]);

    let g = sim
        .create_group("Alice", "Pizza Friday", &["Bob", "Carol"])
        .unwrap();
    println!("— Alice creates \"Pizza Friday\" with Bob and Carol. ✅ everyone has met everyone.");

    println!("\n— Eve met Alice and Carol, but never Bob. Alice tries to add Eve…");
    sim.meet("Eve", "Alice");
    sim.meet("Eve", "Carol");
    match sim.add_member("Alice", "Eve", g) {
        Err(e) => println!("  ❌ refused: {e:?}  (Eve and Bob have never met)"),
        Ok(()) => println!("  added?!"),
    }

    println!("\n— Carol's phone dies. Meanwhile:");
    sim.phone("Carol").online = false;
    sim.send("Alice", g, "pizza?");
    sim.send("Bob", g, "yes!");
    sim.send("Alice", g, "ordering now");
    sim.sync("Bob", g); // Bob catches up from Alice, but Alice hasn't heard from Bob
    println!("  Alice's phone shows (no \"yes!\" yet, Bob's on a train):");
    for t in sim.texts("Alice", g) {
        println!("    {t}");
    }

    println!("\n— Carol's phone comes back and asks: \"here's what I have, what am I missing?\"");
    sim.phone("Carol").online = true;
    sim.phone("Bob").latency_ms = 40;
    sim.phone("Alice").latency_ms = 180;
    let report = sim.sync("Carol", g);
    println!("  replies (fastest first): {:?}", report.responders);
    for (peer, author, from, to) in &report.fetches {
        println!("  asked {peer} for {author}'s messages #{from}–#{to}");
    }
    println!("  Carol now sees:");
    for t in sim.texts("Carol", g) {
        println!("    {t}");
    }

    println!("\n— At the pizza place, Eve meets Bob. Now she can be added.");
    sim.meet("Eve", "Bob");
    sim.add_member("Carol", "Eve", g).unwrap();
    sim.send("Eve", g, "hi everyone 👋");
    sim.sync("Alice", g);
    println!(
        "  ✅ Alice sees: {:?}",
        sim.texts("Alice", g).last().unwrap()
    );
}
