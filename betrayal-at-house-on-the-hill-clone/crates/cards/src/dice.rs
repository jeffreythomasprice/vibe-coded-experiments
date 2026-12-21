//! The game's dice, whose faces are 0, 0, 1, 1, 2 and 2.

/// The most a die can show.
pub const MOST: u8 = 2;

/// Rolls `count` dice.
pub fn roll(count: u32, rng: &mut fastrand::Rng) -> Vec<u8> {
    (0..count).map(|_| rng.u8(0..=MOST)).collect()
}

pub fn total(faces: &[u8]) -> u32 {
    faces.iter().map(|&face| u32::from(face)).sum()
}
