use std::collections::HashSet;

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
    boards[1].insert(data, Pos::ORIGIN, start, &mut rng())?;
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
