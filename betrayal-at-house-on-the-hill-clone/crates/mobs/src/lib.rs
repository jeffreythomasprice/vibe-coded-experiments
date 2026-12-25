//! The creatures in the house: where each one is, and how it walks there.
//!
//! A mob takes up one cell. It is either wholly on a cell, or between two neighbouring
//! ones. It faces the way it last walked, and its pose animates: breathing while it
//! stands, and a foot forward on each step.

use std::collections::VecDeque;

use data::{Action, Facing, Frame, Pose};
use house::{House, Location, Pos, Step};

mod wander;

pub use wander::REST;

/// Cells walked a second.
pub const SPEED: f32 = 9.0;

/// Seconds each idle frame is held.
const BREATH: f32 = 0.6;
/// The part of a step, in its middle, that shows a foot off the ground.
const STRIDE: std::ops::Range<f32> = 0.2..0.8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub enum MobKind {
    Player,
    Monster,
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Deserialize, serde::Serialize)]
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

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct Mob {
    kind: MobKind,
    motion: Motion,
    /// The steps still to be taken after the present one.
    queue: VecDeque<Step>,
    facing: Facing,
    /// Steps begun, whose parity says which foot leads.
    strides: u32,
    /// Seconds spent standing with nowhere to go.
    idle_time: f32,
}

/// Which way a step between neighbouring cells goes.
fn facing(from: Location, to: Location) -> Facing {
    // Comparing the room first makes this work through doors too.
    let x = |at: Location| (at.pos.x, at.col);
    let y = |at: Location| (at.pos.y, at.row);
    if x(to) > x(from) {
        Facing::Right
    } else if x(to) < x(from) {
        Facing::Left
    } else if y(to) < y(from) {
        Facing::Up
    } else {
        Facing::Down
    }
}

impl Mob {
    /// `at` should be a cell that can be stood on.
    pub fn new(kind: MobKind, at: Location) -> Self {
        Self {
            kind,
            motion: Motion::At(at),
            queue: VecDeque::new(),
            facing: Facing::default(),
            strides: 0,
            idle_time: 0.0,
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

    /// How the mob looks just now.
    pub fn pose(&self) -> Pose {
        let pick = |count: u32| {
            if count.is_multiple_of(2) {
                Frame::A
            } else {
                Frame::B
            }
        };
        let (action, frame) = match self.motion {
            Motion::Moving { progress, .. } if STRIDE.contains(&progress) => {
                (Action::Walk, pick(self.strides))
            }
            // Passing, with both feet down.
            Motion::Moving { .. } => (Action::Idle, Frame::A),
            Motion::At(_) => (Action::Idle, pick((self.idle_time / BREATH) as u32)),
        };
        Pose {
            facing: self.facing,
            action,
            frame,
        }
    }

    /// The cell the mob is on, or else is stepping onto.
    fn heading(&self) -> Location {
        match self.motion {
            Motion::At(at) => at,
            Motion::Moving { to, .. } => to,
        }
    }

    /// Where the mob will be standing once it has nowhere left to go.
    pub fn destination(&self) -> Location {
        self.queue.back().map_or(self.heading(), |step| step.to())
    }

    /// Sets off for `target` by the shortest way, after finishing any step under way. If
    /// there is no way there, carries on as before and returns `false`.
    pub fn go(&mut self, house: &House, target: Location) -> bool {
        let Some(path) = house.path(self.heading(), target) else {
            return false;
        };
        self.queue = path.into();
        self.idle_time = 0.0;
        true
    }

    /// Stands on `at` at once, forgetting where it was going.
    pub fn teleport(&mut self, at: Location) {
        self.queue.clear();
        self.motion = Motion::At(at);
        self.idle_time = 0.0;
    }

    /// Walks on; `dt` is the seconds since the last call.
    pub fn update(&mut self, house: &House, dt: f32) {
        self.idle_time = if self.is_idle() {
            self.idle_time + dt
        } else {
            0.0
        };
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
                        self.facing = facing(here, to);
                        self.strides = self.strides.wrapping_add(1);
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
        let target = cell(Area::SecondFloor)?;
        let mut mob = Mob::new(MobKind::Player, cell(Area::GroundFloor)?);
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
    fn faces_the_way_it_steps_and_alternates_feet() -> TestResult {
        let (house, _) = house()?;
        let mut cells = house.standable_cells(Area::GroundFloor, Pos::ORIGIN);
        let start = cells.next().ok_or("no cell")?;
        let target = house
            .standable_cells(Area::SecondFloor, Pos::ORIGIN)
            .next()
            .ok_or("no cell")?;
        let mut mob = Mob::new(MobKind::Player, start);
        mob.go(&house, target);

        let mut feet = Vec::new();
        let mut last = None;
        for _ in 0..10_000 {
            // Half a step, then the other half.
            mob.update(&house, 0.5 / SPEED);
            if let Motion::Moving { from, to, progress } = mob.motion() {
                let pose = mob.pose();
                assert_eq!(pose.facing, facing(from, to));
                if STRIDE.contains(&progress) && last != Some(from) {
                    assert_eq!(pose.action, Action::Walk);
                    feet.push(pose.frame);
                    last = Some(from);
                }
            }
        }
        assert!(mob.is_idle());
        assert!(feet.len() > 2);
        assert!(feet.windows(2).all(|pair| pair[0] != pair[1]), "{feet:?}");
        Ok(())
    }

    #[test]
    fn breathes_while_it_stands() -> TestResult {
        let (house, mut rng) = house()?;
        let mut mob = Mob::place_random(MobKind::Player, &house, &mut rng)?;
        let mut frames = Vec::new();
        for _ in 0..4 {
            let pose = mob.pose();
            assert_eq!((pose.facing, pose.action), (Facing::Down, Action::Idle));
            frames.push(pose.frame);
            mob.update(&house, BREATH * 1.01);
        }
        assert_eq!(frames, [Frame::A, Frame::B, Frame::A, Frame::B]);
        Ok(())
    }

    #[test]
    fn knows_where_it_will_end_up() -> TestResult {
        let (house, mut rng) = house()?;
        let mut mob = Mob::place_random(MobKind::Player, &house, &mut rng)?;
        let start = mob.destination();
        let mut cells = house.standable_cells(start.area, start.pos);
        let target = cells.find(|&c| c != start).ok_or("no other cell")?;
        assert!(mob.go(&house, target));
        assert_eq!(mob.destination(), target);

        // Nowhere is off the board, so there is no way there.
        let nowhere = Location {
            pos: Pos { x: 40, y: 40 },
            ..start
        };
        assert!(!mob.go(&house, nowhere));
        assert_eq!(mob.destination(), target);

        mob.teleport(start);
        assert!(mob.is_idle());
        assert_eq!(mob.motion(), Motion::At(start));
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
