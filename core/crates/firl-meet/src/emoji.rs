//! The emoji both screens show (ADR 0045): 4 out of 64, so 24 bits.
//!
//! They come from both touches and both one-time Noise keys. Each key was
//! committed to before the other was seen, so someone in the middle gets a
//! single 1-in-16.7-million guess per meeting, however much they compute.
//! The list is the 64 emoji of Matrix's SAS verification: chosen to look
//! different and be easy to name.

/// How many emoji a meeting shows.
pub const COUNT: usize = 4;

/// The 64 emoji and their names, by index.
pub const TABLE: [(&str, &str); 64] = [
    ("🐶", "Dog"),
    ("🐱", "Cat"),
    ("🦁", "Lion"),
    ("🐎", "Horse"),
    ("🦄", "Unicorn"),
    ("🐷", "Pig"),
    ("🐘", "Elephant"),
    ("🐰", "Rabbit"),
    ("🐼", "Panda"),
    ("🐓", "Rooster"),
    ("🐧", "Penguin"),
    ("🐢", "Turtle"),
    ("🐟", "Fish"),
    ("🐙", "Octopus"),
    ("🦋", "Butterfly"),
    ("🌷", "Flower"),
    ("🌳", "Tree"),
    ("🌵", "Cactus"),
    ("🍄", "Mushroom"),
    ("🌏", "Globe"),
    ("🌙", "Moon"),
    ("☁️", "Cloud"),
    ("🔥", "Fire"),
    ("🍌", "Banana"),
    ("🍎", "Apple"),
    ("🍓", "Strawberry"),
    ("🌽", "Corn"),
    ("🍕", "Pizza"),
    ("🎂", "Cake"),
    ("❤️", "Heart"),
    ("😀", "Smiley"),
    ("🤖", "Robot"),
    ("🎩", "Hat"),
    ("👓", "Glasses"),
    ("🔧", "Spanner"),
    ("🎅", "Santa"),
    ("👍", "Thumbs up"),
    ("☂️", "Umbrella"),
    ("⌛", "Hourglass"),
    ("⏰", "Clock"),
    ("🎁", "Gift"),
    ("💡", "Light bulb"),
    ("📕", "Book"),
    ("✏️", "Pencil"),
    ("📎", "Paperclip"),
    ("✂️", "Scissors"),
    ("🔒", "Lock"),
    ("🔑", "Key"),
    ("🔨", "Hammer"),
    ("☎️", "Telephone"),
    ("🏁", "Flag"),
    ("🚂", "Train"),
    ("🚲", "Bicycle"),
    ("✈️", "Aeroplane"),
    ("🚀", "Rocket"),
    ("🏆", "Trophy"),
    ("⚽", "Ball"),
    ("🎸", "Guitar"),
    ("🎺", "Trumpet"),
    ("🔔", "Bell"),
    ("⚓", "Anchor"),
    ("🎧", "Headphones"),
    ("📁", "Folder"),
    ("📌", "Pin"),
];

/// The emoji indices for a meeting: from the hash of both touches
/// (`touches`, the initiator's first) and both one-time keys.
pub(crate) fn derive(
    touches: &[u8; 32],
    e_initiator: &[u8; 32],
    e_responder: &[u8; 32],
) -> [u8; COUNT] {
    let h = firl_crypto::hash(&[b"firl/meet/emoji/1", touches, e_initiator, e_responder]);
    let bits = u32::from_be_bytes([0, h[0], h[1], h[2]]);
    let mut out = [0u8; COUNT];
    for (i, o) in out.iter_mut().enumerate() {
        *o = ((bits >> (18 - 6 * i)) & 63) as u8;
    }
    out
}

/// The emoji and names to show for `indices`.
pub fn show(indices: &[u8; COUNT]) -> [(&'static str, &'static str); COUNT] {
    indices.map(|i| TABLE[usize::from(i & 63)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn the_table_has_64_different_emoji_and_names() {
        let emoji: BTreeSet<_> = TABLE.iter().map(|(e, _)| e).collect();
        let names: BTreeSet<_> = TABLE.iter().map(|(_, n)| n).collect();
        assert_eq!((emoji.len(), names.len()), (64, 64));
    }

    #[test]
    fn every_input_bit_counts_and_indices_spread() {
        let base = derive(&[0; 32], &[1; 32], &[2; 32]);
        assert_ne!(base, derive(&[1; 32], &[1; 32], &[2; 32]));
        assert_ne!(base, derive(&[0; 32], &[2; 32], &[2; 32]));
        assert_ne!(base, derive(&[0; 32], &[1; 32], &[3; 32]));
        // The two keys' places matter.
        assert_ne!(base, derive(&[0; 32], &[2; 32], &[1; 32]));
        let mut seen = BTreeSet::new();
        for n in 0..=255u8 {
            seen.extend(derive(&[n; 32], &[1; 32], &[2; 32]));
        }
        assert!(seen.len() > 60, "{}", seen.len());
        assert_eq!(show(&[0, 63, 1, 2])[1], ("📌", "Pin"));
    }
}
