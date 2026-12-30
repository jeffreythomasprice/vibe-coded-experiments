//! The game's dice, whose faces are 0, 0, 1, 1, 2 and 2.

/// The most a die can show.
pub const MOST: u8 = 2;

/// Rolls `count` dice.
pub fn roll(count: u32, rng: &mut fastrand::Rng) -> Vec<u8> {
    (0..count).map(|_| rng.u8(0..=MOST)).collect()
}

/// `count` dice that add up to `total`, or to the most they can make if that is less: as
/// many 2s as fit, then a 1 if there is one over, then 0s.
pub fn forced(count: u32, total: u32) -> Vec<u8> {
    let mut left = total.min(u32::from(MOST) * count);
    (0..count)
        .map(|_| {
            let face = left.min(u32::from(MOST));
            left -= face;
            face as u8
        })
        .collect()
}

pub fn total(faces: &[u8]) -> u32 {
    faces.iter().map(|&face| u32::from(face)).sum()
}

/// "(maximum of 8 dice)", printed on every card that adds dice.
pub const MAX_DICE: u32 = 8;

/// How many dice to roll.
///
/// More dice can never go over [`MAX_DICE`], unless the base already does. Fewer dice
/// never go below one ("minimum of 1"), unless the base already does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pool {
    pub base: u32,
    /// The sum of all the additions and subtractions.
    pub change: i32,
}

impl Pool {
    pub fn new(base: u32) -> Self {
        Self { base, change: 0 }
    }

    pub fn with(mut self, change: i32) -> Self {
        self.change += change;
        self
    }

    pub fn dice(self) -> u32 {
        let wanted = i64::from(self.base) + i64::from(self.change);
        let wanted = u32::try_from(wanted.max(0)).unwrap_or(u32::MAX);
        if self.change < 0 {
            wanted.max(self.base.min(1))
        } else {
            wanted.min(self.base.max(MAX_DICE))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_base_over_eight_is_not_cut_down() {
        assert_eq!(Pool::new(12).dice(), 12);
    }

    #[test]
    fn dice_added_to_a_base_over_eight_add_nothing() {
        assert_eq!(Pool::new(12).with(2).dice(), 12);
    }

    #[test]
    fn dice_added_stop_at_eight() {
        assert_eq!(Pool::new(6).with(5).dice(), 8);
    }

    #[test]
    fn dice_taken_away_leave_one() {
        assert_eq!(Pool::new(3).with(-9).dice(), 1);
    }
}
