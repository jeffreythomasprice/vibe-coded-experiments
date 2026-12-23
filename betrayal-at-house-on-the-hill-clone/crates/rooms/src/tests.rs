//! Generates every room in `data.toml` many times and checks the rules all rooms keep.

use std::collections::HashSet;

use data::{GameData, Placement};

use super::*;

const SEEDS: u64 = 500;

fn check(data: &GameData, plan: &RoomPlan, context: &str) {
    let room = data.rooms.iter().find(|r| r.id == plan.room);
    let Some(room) = room else {
        panic!("{context}: unknown room");
    };
    assert_eq!(plan.doors.len(), room.doors.len(), "{context}: doors");

    let door_cells: HashSet<_> = plan.doors.iter().flat_map(|s| s.door_cells()).collect();
    for (col, row, cell) in plan.cells.iter() {
        let outer = col == 0 || row == 0 || col == ROOM_SIZE - 1 || row == ROOM_SIZE - 1;
        assert_eq!(
            cell == Cell::Door,
            door_cells.contains(&(col, row)),
            "{context}: {col},{row}"
        );
        assert_eq!(
            outer,
            matches!(cell, Cell::Wall | Cell::Door),
            "{context}: {col},{row}"
        );
    }

    let thresholds: HashSet<_> = plan
        .doors
        .iter()
        .flat_map(|s| s.threshold_cells())
        .collect();
    let mut blocked = Grid::filled(false);
    let mut hung = HashSet::new();
    for thing in &plan.things {
        let [width, height] = thing.footprint;
        for row in thing.row..thing.row + height {
            for col in thing.col..thing.col + width {
                let cell = plan.cells.get(col, row);
                match thing.placement {
                    Placement::Floor => {
                        assert_eq!(cell, Cell::Floor, "{context}: {}", thing.id);
                        assert!(!thresholds.contains(&(col, row)), "{context}: {}", thing.id);
                        assert!(!blocked.get(col, row), "{context}: {} overlaps", thing.id);
                        blocked.set(col, row, true);
                    }
                    Placement::FloorDecal | Placement::Ceiling => {
                        assert_eq!(cell, Cell::Floor, "{context}: {}", thing.id);
                    }
                    Placement::Wall | Placement::WallDecal => {
                        assert!(
                            matches!(cell, Cell::Wall | Cell::Fill),
                            "{context}: {} on {cell:?}",
                            thing.id
                        );
                        assert!(hung.insert((col, row)), "{context}: {} overlaps", thing.id);
                    }
                }
            }
        }
    }
    assert!(is_connected(&plan.cells, &blocked), "{context}: cut off");
    assert!(
        plan.things.iter().any(|t| t.id == room.signature),
        "{context}: no signature"
    );
}

/// The ids of the things that rooms say have stairs.
fn stair_things(data: &GameData) -> Vec<&str> {
    let mut things: Vec<&str> = data
        .rooms
        .iter()
        .filter_map(|room| room.stairs.as_ref())
        .map(|stairs| stairs.thing.as_str())
        .collect();
    things.sort_unstable();
    things.dedup();
    things
}

#[test]
fn every_room_keeps_the_rules() -> Result<(), Box<dyn std::error::Error>> {
    let data: GameData = include_str!("../../../data.toml").parse()?;
    for room in &data.rooms {
        for seed in 0..SEEDS {
            let context = format!("{} seed {seed}", room.id);
            let plan = generate(&data, &room.id, &mut fastrand::Rng::with_seed(seed))?;
            check(&data, &plan, &context);
        }
    }
    Ok(())
}

#[test]
fn an_unknown_room_is_an_error() -> Result<(), Box<dyn std::error::Error>> {
    let data: GameData = include_str!("../../../data.toml").parse()?;
    let result = generate(&data, "no_such_room", &mut fastrand::Rng::with_seed(1));
    assert!(matches!(result, Err(GenError::UnknownRoom(_))));
    Ok(())
}

#[test]
fn given_doors_are_kept_however_the_room_is_turned() -> Result<(), Box<dyn std::error::Error>> {
    let data: GameData = include_str!("../../../data.toml").parse()?;
    for room in &data.rooms {
        let mut rng = fastrand::Rng::with_seed(7);
        let doors = room_doors(&data, &room.id)?;
        for turns in 0..4 {
            let mut turned: Vec<Side> = doors.iter().map(|side| side.turned(turns)).collect();
            turned.sort_by_key(|&side| side as u8);
            let plan = generate_with_doors(&data, &room.id, &turned, &mut rng)?;
            assert_eq!(plan.doors, turned, "{}", room.id);
            check(&data, &plan, &format!("{} turned {turns}", room.id));
        }
    }
    Ok(())
}

#[test]
fn sides_turn_clockwise() {
    assert_eq!(Side::North.turned(1), Side::East);
    assert_eq!(Side::West.turned(1), Side::North);
    for side in Side::ALL {
        assert_eq!(side.opposite().opposite(), side);
        let (x, y) = side.offset();
        assert_eq!(side.opposite().offset(), (-x, -y));
    }
}

#[test]
fn stairs_are_walkable_with_clear_floor_below() -> Result<(), Box<dyn std::error::Error>> {
    let data: GameData = include_str!("../../../data.toml").parse()?;
    // The two staircases that can be in one room, the foyer.
    let stairs = ["grand_staircase", "spiral_stair"];
    assert!(
        stair_things(&data)
            .iter()
            .all(|id| *id == "coal_chute" || stairs.contains(id))
    );
    for seed in 0..SEEDS {
        let mut rng = fastrand::Rng::with_seed(seed);
        let doors = Side::ALL;
        let plan = generate_with_stairs(&data, "foyer", &doors, &stairs, &mut rng)?;
        check(&data, &plan, &format!("stairs seed {seed}"));
        for id in stairs {
            let mut found = plan.things.iter().filter(|t| t.id == id);
            let stair = found.next().ok_or("no stair")?;
            assert!(
                stair.walkable && found.next().is_none(),
                "seed {seed}: {id}"
            );
            let below = stair.row + stair.footprint[1];
            for col in stair.col..stair.col + stair.footprint[0] {
                assert_eq!(plan.cells.get(col, below), Cell::Floor, "seed {seed}");
                let covered = plan.things.iter().any(|t| {
                    t.placement == Placement::Floor
                        && (t.col..t.col + t.footprint[0]).contains(&col)
                        && (t.row..t.row + t.footprint[1]).contains(&below)
                });
                assert!(!covered, "seed {seed}: {id} approach");
            }
        }
    }
    Ok(())
}

#[test]
fn stairs_are_never_random_things() -> Result<(), Box<dyn std::error::Error>> {
    let data: GameData = include_str!("../../../data.toml").parse()?;
    let stairs = stair_things(&data);
    for id in &stairs {
        let thing = data.things.iter().find(|t| t.id == *id).ok_or("no stair")?;
        // A tag would let it be scattered about as furniture.
        assert!(thing.tags.is_empty(), "{id}");
        assert!(data.rooms.iter().all(|r| r.signature != *id), "{id}");
    }
    for room in &data.rooms {
        for seed in 0..50 {
            let plan = generate(&data, &room.id, &mut fastrand::Rng::with_seed(seed))?;
            let found = plan.things.iter().any(|t| stairs.contains(&t.id.as_str()));
            assert!(!found, "{} seed {seed}", room.id);
        }
    }
    Ok(())
}
