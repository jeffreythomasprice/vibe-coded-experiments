use std::collections::HashSet;

use rooms::ROOM_SIZE;

use super::*;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn data() -> Result<GameData, data::ParseError> {
    include_str!("../../../data.toml").parse()
}

fn rng() -> fastrand::Rng {
    fastrand::Rng::with_seed(3)
}

/// A real room with chosen doors and areas.
fn tile(room: &str, areas: &[Area], doors: &[Side]) -> Tile {
    Tile {
        room: room.into(),
        name: room.into(),
        areas: areas.to_vec(),
        doors: doors.to_vec(),
    }
}

/// A house whose ground floor holds one room with these doors, with nothing drawn yet.
fn house(data: &GameData, doors: &[Side]) -> Result<House, GenError> {
    let mut boards = AREAS.map(Board::new);
    let start = tile("foyer", &[Area::GroundFloor], doors);
    boards[1].insert(data, Pos::ORIGIN, start, &[], &mut rng())?;
    Ok(House {
        boards,
        deck: Vec::new(),
        discard: Vec::new(),
        current: None,
        ended: None,
    })
}

const EAST_OF_START: Pos = Pos { x: 1, y: 0 };

fn at(turns: u8) -> Placement {
    Placement {
        area: Area::GroundFloor,
        pos: EAST_OF_START,
        turns,
    }
}

#[test]
fn a_tile_turns() {
    let closet = tile("closet", &[], &[Side::North, Side::West]);
    assert_eq!(closet.turned(1).doors, [Side::North, Side::East]);
    assert_eq!(closet.turned(4), closet);
}

#[test]
fn a_placement_needs_facing_doors() -> TestResult {
    let data = data()?;
    let mut house = house(&data, &[Side::East])?;
    house.current = Some(tile("closet", &[Area::GroundFloor], &[Side::North]));
    // Only a turn that faces the door west meets the start room's.
    let legal: Vec<Placement> = house
        .current()
        .map_or_else(Vec::new, |tile| house.placements(tile).collect());
    assert_eq!(legal, [at(3)]);
    assert!(house.is_legal(at(3)));
    assert!(!house.is_legal(at(0)));
    Ok(())
}

#[test]
fn never_on_an_occupied_cell_or_outside_its_areas() -> TestResult {
    let data = data()?;
    let mut house = house(&data, &[Side::East])?;
    house.current = Some(tile("closet", &[Area::GroundFloor], &Side::ALL));
    let origin = Placement {
        pos: Pos::ORIGIN,
        ..at(0)
    };
    assert!(!house.is_legal(origin));
    house.current = Some(tile("crypt", &[Area::Basement], &Side::ALL));
    assert!(!house.is_legal(at(0)));
    let crypt = tile("crypt", &[Area::Basement], &Side::ALL);
    assert_eq!(house.placements(&crypt).count(), 0);
    Ok(())
}

#[test]
fn doors_into_walls_are_blocked_from_either_side() -> TestResult {
    let data = data()?;
    // The new room's north and south doors are open, its west one connects.
    let mut joined = house(&data, &[Side::East, Side::South])?;
    joined.current = Some(tile(
        "closet",
        &[Area::GroundFloor],
        &[Side::North, Side::West],
    ));
    joined.place(&data, at(0), &mut rng())?;
    let board = joined.board(Area::GroundFloor).ok_or("no board")?;
    assert_eq!(board.blocked_doors(Pos::ORIGIN), []);
    assert_eq!(board.blocked_doors(EAST_OF_START), []);

    // A room below the start, then one that walls in a door of each neighbour.
    let mut walls = joined.clone();
    let mut boards = walls.boards.clone();
    let below = Pos { x: 0, y: 1 };
    boards[1].insert(
        &data,
        below,
        tile("closet", &[Area::GroundFloor], &[Side::North, Side::East]),
        &[],
        &mut rng(),
    )?;
    let corner = Pos { x: 1, y: 1 };
    assert_eq!(boards[1].link(corner, Side::West), Link::Connects);
    assert_eq!(boards[1].link(corner, Side::North), Link::Blocked);
    assert_eq!(boards[1].link(corner, Side::South), Link::Open);
    boards[1].insert(
        &data,
        corner,
        tile("closet", &[Area::GroundFloor], &[Side::North]),
        &[],
        &mut rng(),
    )?;
    walls.boards = boards;
    let board = walls.board(Area::GroundFloor).ok_or("no board")?;
    // Its own door into the wall above, and the door that now meets its wall.
    assert_eq!(board.blocked_doors(corner), [Side::North]);
    assert_eq!(board.blocked_doors(below), [Side::East]);
    Ok(())
}

#[test]
fn a_tile_with_nowhere_to_go_is_discarded() -> TestResult {
    let data = data()?;
    let mut house = house(&data, &[Side::East])?;
    house.deck = vec![
        tile("closet", &[Area::GroundFloor], &[Side::North]),
        tile("crypt", &[Area::Basement], &[Side::North]),
    ];
    house.draw(&mut rng());
    assert_eq!(house.current().map(|t| t.room.as_str()), Some("closet"));
    assert_eq!(house.discard_len(), 1);
    Ok(())
}

#[test]
fn an_empty_deck_takes_the_discard_pile_back() -> TestResult {
    let data = data()?;
    let mut house = house(&data, &[Side::East])?;
    house.discard = vec![tile("closet", &[Area::GroundFloor], &[Side::North])];
    house.draw(&mut rng());
    assert_eq!(house.current().map(|t| t.room.as_str()), Some("closet"));
    assert_eq!(house.discard_len(), 0);
    assert_eq!(house.ended(), None);
    Ok(())
}

#[test]
fn the_game_ends_when_the_deck_is_empty() -> TestResult {
    let data = data()?;
    let mut house = house(&data, &[Side::East])?;
    house.draw(&mut rng());
    assert_eq!(house.ended(), Some(EndReason::DeckEmpty));
    Ok(())
}

#[test]
fn the_game_ends_when_nothing_fits() -> TestResult {
    let data = data()?;
    let mut house = house(&data, &[Side::East])?;
    house.deck = vec![tile("crypt", &[Area::Basement], &[Side::North])];
    house.draw(&mut rng());
    assert_eq!(house.ended(), Some(EndReason::NoPlacements));
    assert_eq!(house.current(), None);
    Ok(())
}

#[test]
fn starts_with_one_room_on_each_board() -> TestResult {
    let data = data()?;
    for seed in 0..50 {
        let house = House::new(&data, &mut fastrand::Rng::with_seed(seed))?;
        let mut used = HashSet::new();
        for board in house.boards() {
            let rooms: Vec<_> = board.rooms().collect();
            assert_eq!(rooms.len(), 1);
            let (pos, room) = rooms[0];
            assert_eq!(pos, Pos::ORIGIN);
            assert!(room.tile.areas.contains(&board.area()));
            assert!(used.insert(room.tile.room.clone()));
        }
        assert!(house.current().is_none_or(|t| !used.contains(&t.room)));
    }
    Ok(())
}

#[test]
fn whole_games_end_and_keep_the_rules() -> TestResult {
    let data = data()?;
    for seed in 0..30 {
        let mut rng = fastrand::Rng::with_seed(seed);
        let mut house = House::new(&data, &mut rng)?;
        while let Some(tile) = house.current().cloned() {
            let choices: Vec<Placement> = house.placements(&tile).collect();
            let &choice = choices
                .get(rng.usize(..choices.len()))
                .ok_or("a drawn tile must fit")?;
            house.place(&data, choice, &mut rng)?;
        }
        assert!(house.ended().is_some(), "seed {seed}");
        let mut used = HashSet::new();
        for board in house.boards() {
            for (_, room) in board.rooms() {
                assert_eq!(room.plan.doors, room.tile.doors);
                assert!(room.tile.areas.contains(&board.area()));
                assert!(used.insert(room.tile.room.clone()), "seed {seed}");
            }
        }
        let left = house.deck_len() + house.discard_len();
        assert_eq!(used.len() + left, data.rooms.len(), "seed {seed}");
    }
    Ok(())
}

/// Places tiles at random until the game ends.
fn play(data: &GameData, seed: u64) -> Result<House, Box<dyn std::error::Error>> {
    let mut rng = fastrand::Rng::with_seed(seed);
    let mut house = House::new(data, &mut rng)?;
    while let Some(tile) = house.current().cloned() {
        let choices: Vec<Placement> = house.placements(&tile).collect();
        let &choice = choices
            .get(rng.usize(..choices.len()))
            .ok_or("a drawn tile must fit")?;
        house.place(data, choice, &mut rng)?;
    }
    Ok(house)
}

fn standable(house: &House) -> Vec<Location> {
    let mut cells = Vec::new();
    for board in house.boards() {
        let area = board.area();
        for (pos, _) in board.rooms() {
            for row in 0..ROOM_SIZE {
                for col in 0..ROOM_SIZE {
                    let at = Location {
                        area,
                        pos,
                        col,
                        row,
                    };
                    if house.is_standable(at) {
                        cells.push(at);
                    }
                }
            }
        }
    }
    cells
}

#[test]
fn starting_rooms_have_doors_stairs_and_a_front_door() -> TestResult {
    let data = data()?;
    for seed in 0..50 {
        let house = House::new(&data, &mut fastrand::Rng::with_seed(seed))?;
        for board in house.boards() {
            let area = board.area();
            let room = board.room(Pos::ORIGIN).ok_or("no start")?;
            assert!(room.tile.doors.len() >= 2, "seed {seed} {area:?}");
            let stairs = room.plan.things.iter().filter(|t| t.walkable).count();
            let expected = match area {
                Area::GroundFloor => 2,
                Area::Grounds => 0,
                _ => 1,
            };
            assert_eq!(stairs, expected, "seed {seed} {area:?}");
            assert_eq!(board.exit().is_some(), FRONT_DOOR.contains(&area));
            if let Some(side) = board.exit() {
                let beyond = Pos::ORIGIN.neighbor(side);
                assert_eq!(board.link(Pos::ORIGIN, side), Link::Exit);
                assert!(!board.is_empty_at(beyond));
                assert!(!board.openings().contains(&beyond));
            }
        }
        // Two stairs, both ways, and the front door, both ways, two cells each.
        assert_eq!(house.portals().len(), 12, "seed {seed}");
    }
    Ok(())
}

#[test]
fn every_standable_cell_can_be_reached() -> TestResult {
    let data = data()?;
    for seed in 0..20 {
        let house = play(&data, seed)?;
        let cells = standable(&house);
        // From one end, and back from the other.
        for start in [cells.first(), cells.last()] {
            let &start = start.ok_or("nowhere to stand")?;
            let reached = house.search(start, None, None);
            let lost: Vec<_> = cells.iter().filter(|c| !reached.contains_key(c)).collect();
            assert!(lost.is_empty(), "seed {seed}: from {start:?}: {lost:?}");
        }
    }
    Ok(())
}

#[test]
fn a_path_goes_a_cell_at_a_time_and_through_portals() -> TestResult {
    let data = data()?;
    let house = play(&data, 1)?;
    let cells = standable(&house);
    let in_area = |area| cells.iter().copied().find(|c| c.area == area);
    let from = in_area(Area::Basement).ok_or("no basement")?;
    for area in [Area::SecondFloor, Area::Grounds] {
        let to = in_area(area).ok_or("no cell")?;
        let path = house.path(from, to).ok_or("no path")?;
        let mut at = from;
        for step in &path {
            match *step {
                Step::Walk(next) => assert!(house.can_walk(at, next), "{at:?} {next:?}"),
                Step::Teleport(next) => {
                    assert!(house.portals().contains(&Portal { from: at, to: next }));
                }
            }
            at = step.to();
        }
        assert_eq!(at, to);
        assert!(path.iter().any(|s| matches!(s, Step::Teleport(_))));
    }
    assert_eq!(house.path(from, from), Some(Vec::new()));
    Ok(())
}

#[test]
fn paths_within_a_room_never_leave_it() -> TestResult {
    let data = data()?;
    let house = House::new(&data, &mut rng())?;
    for board in house.boards() {
        let mut cells = house.standable_cells(board.area(), Pos::ORIGIN);
        let from = cells.next().ok_or("no cell")?;
        let distances = house.room_distances(from);
        assert_eq!(distances.get(&from), Some(&0));
        assert!(distances.len() > 1);
        for (&to, &distance) in &distances {
            assert_eq!((to.area, to.pos), (from.area, from.pos));
            let path = house.room_path(from, to).ok_or("no way")?;
            assert_eq!(path.len() as u32, distance);
            assert!(path.iter().all(|step| matches!(step, Step::Walk(at)
                if (at.area, at.pos) == (from.area, from.pos))));
        }
        let elsewhere = Location {
            pos: Pos { x: 40, y: 40 },
            ..from
        };
        assert_eq!(house.room_path(from, elsewhere), None);
    }
    Ok(())
}

#[test]
fn rooms_are_counted_on_the_way_and_paths_take_the_fewest() -> TestResult {
    let data = data()?;
    let house = play(&data, 1)?;
    let cells = standable(&house);
    for &from in cells.iter().step_by(97) {
        let hops = house.room_hops(from);
        assert_eq!(hops.get(&(from.area, from.pos)), Some(&0));
        for &to in cells.iter().step_by(13) {
            let path = house.path(from, to).ok_or("no path")?;
            let mut at = (from.area, from.pos);
            let mut entered = 0;
            for step in path {
                let next = (step.to().area, step.to().pos);
                entered += u32::from(next != at);
                at = next;
            }
            assert_eq!(hops.get(&at), Some(&entered), "{from:?} {to:?}");
        }
    }
    Ok(())
}

#[test]
fn stairs_and_the_front_door_are_one_room_away() -> TestResult {
    let data = data()?;
    let house = House::new(&data, &mut rng())?;
    let from = house
        .standable_cells(Area::GroundFloor, Pos::ORIGIN)
        .next()
        .ok_or("no cell")?;
    let hops = house.room_hops(from);
    for (area, rooms) in [
        (Area::GroundFloor, 0),
        (Area::Grounds, 1),
        (Area::SecondFloor, 1),
    ] {
        assert_eq!(hops.get(&(area, Pos::ORIGIN)), Some(&rooms), "{area:?}");
    }
    Ok(())
}
