//! Idle movement: a mob left standing drifts about the room it is in.
//!
//! It stays put for [`REST`] seconds, and from then on is ever more likely to set off.
//! It favours cells by things, and short walks over long ones.

use std::collections::HashSet;

use house::{House, Location};
use rooms::RoomPlan;

use crate::{Mob, Motion};

/// Seconds a mob stands before it may wander.
pub const REST: f32 = 3.0;
/// How slowly the urge builds after [`REST`]: `t` seconds past it, a mob sets off at a
/// rate of `t / RAMP²` a second.
const RAMP: f32 = 6.0;
/// How many times likelier a cell by a thing is than one out on the bare floor.
const NEAR: f32 = 4.0;
/// The steps over which a cell's likelihood halves.
const HALF: f32 = 3.0;

/// Whether a cell is on a thing's footprint or touches it, corners included.
fn near_thing(plan: &RoomPlan, col: u32, row: u32) -> bool {
    let by = |cell: u32, start: u32, length: u32| cell + 1 >= start && cell <= start + length;
    plan.things.iter().any(|thing| {
        let [width, height] = thing.footprint;
        by(col, thing.col, width) && by(row, thing.row, height)
    })
}

/// Picks where a mob on `from` wanders to: another cell of its room, not a doorway and
/// not one of those `taken`. `None` if there is no such cell.
fn choose_target(
    house: &House,
    from: Location,
    taken: &HashSet<Location>,
    rng: &mut fastrand::Rng,
) -> Option<Location> {
    let plan = &house.board(from.area)?.room(from.pos)?.plan;
    let mut cells: Vec<(Location, u32)> = house.room_distances(from).into_iter().collect();
    // So that a seeded generator always picks the same.
    cells.sort_unstable();
    // Asked once for the room: working it out for each cell is slow.
    let standable: HashSet<Location> = house.standable_cells(from.area, from.pos).collect();
    let weighted: Vec<(Location, f32)> = cells
        .into_iter()
        .filter(|&(at, _)| {
            at != from && !taken.contains(&at) && !house.is_door(at) && standable.contains(&at)
        })
        .map(|(at, steps)| {
            let near = if near_thing(plan, at.col, at.row) {
                NEAR
            } else {
                1.0
            };
            (at, near * 0.5_f32.powf(steps as f32 / HALF))
        })
        .collect();
    let total: f32 = weighted.iter().map(|&(_, weight)| weight).sum();
    let mut roll = rng.f32() * total;
    let found = weighted.iter().find(|&&(_, weight)| {
        roll -= weight;
        roll < 0.0
    });
    // Rounding can leave a sliver over at the end.
    found.or(weighted.last()).map(|&(at, _)| at)
}

impl Mob {
    /// Now and then sends a mob that has stood a while to another cell of its room,
    /// other than those `taken`; `dt` is the seconds since the last call. Returns
    /// whether it set off.
    pub fn wander(
        &mut self,
        house: &House,
        dt: f32,
        taken: &HashSet<Location>,
        rng: &mut fastrand::Rng,
    ) -> bool {
        let Motion::At(here) = self.motion else {
            return false;
        };
        let restless = self.idle_time - REST;
        if !self.is_idle() || restless <= 0.0 {
            return false;
        }
        let chance = 1.0 - (-restless / (RAMP * RAMP) * dt).exp();
        if rng.f32() >= chance {
            return false;
        }
        let path = choose_target(house, here, taken, rng).and_then(|to| house.room_path(here, to));
        let Some(path) = path else {
            return false;
        };
        self.queue = path.into();
        self.idle_time = 0.0;
        true
    }
}

#[cfg(test)]
mod tests {
    use data::{Area, GameData};
    use house::Pos;

    use super::*;
    use crate::{MobKind, SPEED};

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    const FRAME: f32 = 1.0 / 60.0;

    fn house(seed: u64) -> Result<(House, fastrand::Rng), Box<dyn std::error::Error>> {
        let data: GameData = include_str!("../../../data.toml").parse()?;
        let mut rng = fastrand::Rng::with_seed(seed);
        Ok((House::new(&data, &mut rng)?, rng))
    }

    fn start(house: &House) -> Result<Location, &'static str> {
        let mut cells = house.standable_cells(Area::GroundFloor, Pos::ORIGIN);
        cells.next().ok_or("no cell")
    }

    /// Stands until the mob sets off, returning how long that took.
    fn wait(
        mob: &mut Mob,
        house: &House,
        taken: &HashSet<Location>,
        rng: &mut fastrand::Rng,
    ) -> Result<f32, &'static str> {
        for frame in 1..100_000 {
            mob.update(house, FRAME);
            if mob.wander(house, FRAME, taken, rng) {
                return Ok(frame as f32 * FRAME);
            }
        }
        Err("never wandered")
    }

    #[test]
    fn rests_before_wandering_and_after_every_walk() -> TestResult {
        let (house, mut rng) = house(4)?;
        let from = start(&house)?;
        let mut mob = Mob::new(MobKind::Player, from);
        let nobody = HashSet::new();
        for _ in 0..20 {
            assert!(wait(&mut mob, &house, &nobody, &mut rng)? > REST);
            // Walk it out.
            mob.update(&house, 100.0 / SPEED);
            assert!(mob.is_idle());
        }

        // A walk it was sent on starts the clock again too.
        mob.update(&house, 100.0);
        let back = mob.destination();
        let target = house
            .standable_cells(back.area, back.pos)
            .find(|&c| c != back)
            .ok_or("no other cell")?;
        assert!(mob.go(&house, target));
        mob.update(&house, 100.0);
        assert!(!mob.wander(&house, 100.0, &nobody, &mut rng));
        Ok(())
    }

    #[test]
    fn wanders_within_the_room_to_a_free_cell_out_of_the_doorways() -> TestResult {
        let (house, mut rng) = house(4)?;
        let from = start(&house)?;
        let open: Vec<Location> = house
            .standable_cells(from.area, from.pos)
            .filter(|&c| c != from && !house.is_door(c))
            .collect();
        let taken: HashSet<Location> = open.iter().copied().step_by(2).collect();
        for _ in 0..50 {
            let mut mob = Mob::new(MobKind::Player, from);
            wait(&mut mob, &house, &taken, &mut rng)?;
            let to = mob.destination();
            assert!(open.contains(&to) && !taken.contains(&to), "{to:?}");
        }

        // With every cell taken, it stays where it is.
        let all: HashSet<Location> = open.into_iter().collect();
        assert_eq!(choose_target(&house, from, &all, &mut rng), None);
        Ok(())
    }

    #[test]
    fn favours_things_and_short_walks() -> TestResult {
        let (house, mut rng) = house(4)?;
        let from = start(&house)?;
        let plan = &house
            .board(from.area)
            .and_then(|board| board.room(from.pos))
            .ok_or("no room")?
            .plan;
        let distances = house.room_distances(from);
        let open: Vec<Location> = distances
            .keys()
            .copied()
            .filter(|&c| c != from && !house.is_door(c) && house.is_standable(c))
            .collect();

        let nobody = HashSet::new();
        let picks = (0..2000)
            .map(|_| choose_target(&house, from, &nobody, &mut rng).ok_or("no target"))
            .collect::<Result<Vec<_>, _>>()?;

        let near = |cells: &[Location]| {
            let near = cells.iter().filter(|c| near_thing(plan, c.col, c.row));
            near.count() as f32 / cells.len() as f32
        };
        let mean = |cells: &[Location]| {
            let steps: u32 = cells.iter().filter_map(|c| distances.get(c)).sum();
            steps as f32 / cells.len() as f32
        };
        assert!(
            near(&picks) > near(&open),
            "{} {}",
            near(&picks),
            near(&open)
        );
        assert!(
            mean(&picks) < mean(&open),
            "{} {}",
            mean(&picks),
            mean(&open)
        );
        Ok(())
    }
}
