//! Writes each target's seeds into `<dir>/<target>/` (default `corpus`),
//! the layout cargo-fuzz reads: `cargo run --example write_seeds`.

use std::path::PathBuf;

fn main() -> std::io::Result<()> {
    let dir = PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "corpus".into()));
    for (name, _) in firl_fuzz::seeds::TARGETS {
        let target = dir.join(name);
        std::fs::create_dir_all(&target)?;
        let seeds = firl_fuzz::seeds::seeds(name);
        for (i, seed) in seeds.iter().enumerate() {
            std::fs::write(target.join(format!("seed-{i:03}")), seed)?;
        }
        println!("{name}: {} seeds", seeds.len());
    }
    Ok(())
}
