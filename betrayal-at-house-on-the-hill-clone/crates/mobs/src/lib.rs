//! The creatures in the house: where each one is, and how it walks there.
//!
//! A mob takes up one cell. It is either wholly on a cell, or between two neighbouring
//! ones.

use std::collections::VecDeque;

use house::{House, Location, Pos, Step};

/// Cells walked a second.
pub const SPEED: f32 = 6.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MobKind {
    Player,
    Monster,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Motion {
    At(Location),
    Moving {
        from: Location,
        /// A cardinal neighbour of `from`.
        to: Location,
        /// The part of the way covered, below 1.
        progress: f32,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum MobError {
    #[error("there is nowhere to stand")]
    NowhereToStand,
}

#[derive(Debug, Clone)]
pub struct Mob {
    kind: MobKind,
    motion: Motion,
    /// The steps still to be taken after the present one.
    queue: VecDeque<Step>,
}

impl Mob {
    /// `at` should be a cell that can be stood on.
    pub fn new(kind: MobKind, at: Location) -> Self {
        Self {
            kind,
            motion: Motion::At(at),
            queue: VecDeque::new(),
        }
    }

    /// A mob on a random free cell of one of the rooms the house started with.
    pub fn place_random(
        kind: MobKind,
        house: &House,
        rng: &mut fastrand::Rng,
    ) -> Result<Self, MobError> {
        let cells: Vec<Location> = house
            .boards()
            .iter()
            .flat_map(|board| house.standable_cells(board.area(), Pos::ORIGIN))
            .collect();
        let at = rng.choice(cells).ok_or(MobError::NowhereToStand)?;
        Ok(Self::new(kind, at))
    }

    pub fn kind(&self) -> MobKind {
        self.kind
    }

    pub fn motion(&self) -> Motion {
        self.motion
    }

    /// Whether the mob is standing with nowhere left to go.
    pub fn is_idle(&self) -> bool {
        matches!(self.motion, Motion::At(_)) && self.queue.is_empty()
    }

    /// The cell the mob is on, or else is stepping onto.
    fn heading(&self) -> Location {
        match self.motion {
            Motion::At(at) => at,
            Motion::Moving { to, .. } => to,
        }
    }

    /// Sets off for `target` by the shortest way, after finishing any step under way. If
    /// there is no way there, carries on as before.
    pub fn go(&mut self, house: &House, target: Location) {
        match house.path(self.heading(), target) {
            Some(path) => self.queue = path.into(),
            None => tracing::debug!(?target, "no way there"),
        }
    }

    /// Walks on; `dt` is the seconds since the last call.
    pub fn update(&mut self, house: &House, dt: f32) {
        let mut distance = dt * SPEED;
        loop {
            match self.motion {
                Motion::At(here) => match self.queue.pop_front() {
                    None => return,
                    Some(Step::Teleport(to)) => self.motion = Motion::At(to),
                    Some(Step::Walk(to)) => {
                        // Rooms placed since the path was found may have closed it.
                        if !house.can_walk(here, to) {
                            self.queue.clear();
                            return;
                        }
                        self.motion = Motion::Moving {
                            from: here,
                            to,
                            progress: 0.0,
                        };
                    }
                },
                Motion::Moving { from, to, progress } => {
                    let progress = progress + distance;
                    if progress < 1.0 {
                        self.motion = Motion::Moving { from, to, progress };
                        return;
                    }
                    distance = progress - 1.0;
                    self.motion = Motion::At(to);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use data::{Area, GameData};

    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn house() -> Result<(House, fastrand::Rng), Box<dyn std::error::Error>> {
        let data: GameData = include_str!("../../../data.toml").parse()?;
        let mut rng = fastrand::Rng::with_seed(4);
        Ok((House::new(&data, &mut rng)?, rng))
    }

    #[test]
    fn walks_a_cell_at_a_time_to_another_floor() -> TestResult {
        let (house, _) = house()?;
        let cell = |area| {
            let mut cells = house.standable_cells(area, Pos::ORIGIN);
            cells.next().ok_or("no cell")
        };
        let target = cell(Area::Basement)?;
        let mut mob = Mob::new(MobKind::Player, cell(Area::Grounds)?);
        mob.go(&house, target);
        assert!(!mob.is_idle());

        // Half a step on, it is between two cells.
        mob.update(&house, 0.5 / SPEED);
        assert!(matches!(mob.motion(), Motion::Moving { progress, .. } if progress == 0.5));
        for _ in 0..10_000 {
            mob.update(&house, 0.3 / SPEED);
        }
        assert!(mob.is_idle());
        assert_eq!(mob.motion(), Motion::At(target));
        Ok(())
    }

    #[test]
    fn a_new_target_waits_for_the_step_under_way() -> TestResult {
        let (house, mut rng) = house()?;
        let mut mob = Mob::place_random(MobKind::Player, &house, &mut rng)?;
        let Motion::At(start) = mob.motion() else {
            return Err("not on a cell".into());
        };
        let mut cells = house.standable_cells(start.area, start.pos);
        let target = cells.find(|&c| c != start).ok_or("no other cell")?;
        mob.go(&house, target);
        mob.update(&house, 0.5 / SPEED);
        let Motion::Moving { to, .. } = mob.motion() else {
            return Err("not moving".into());
        };
        mob.go(&house, start);
        assert!(matches!(mob.motion(), Motion::Moving { to: next, .. } if next == to));
        mob.update(&house, 100.0);
        assert_eq!(mob.motion(), Motion::At(start));
        Ok(())
    }
}
