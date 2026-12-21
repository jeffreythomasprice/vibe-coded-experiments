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

/// Draws and places rooms wherever there is a way in, at random, until nothing more can
/// be placed: every spot is tried until the deck runs dry or the spots are boarded up.
fn fill(
    house: &mut House,
    data: &GameData,
    rng: &mut fastrand::Rng,
) -> Result<(), Box<dyn std::error::Error>> {
    loop {
        let mut spots = Vec::new();
        for board in house.boards() {
            for pos in board.openings() {
                for (from, side) in board.entrances(pos) {
                    spots.push((board.area(), pos, from, side));
                }
            }
        }
        if house.ended() || spots.is_empty() {
            return Ok(());
        }
        let &(area, pos, _, side) = spots
            .get(rng.usize(..spots.len()))
            .ok_or("no spot to pick")?;
        let entry = side.opposite();
        match house.draw_for(area, pos, entry, rng) {
            Ok(tile) => {
                let turns = house.turns_for(&tile, area, pos, entry);
                let &turns = turns
                    .get(rng.usize(..turns.len()))
                    .ok_or("a drawn tile must fit")?;
                house.place(data, &tile, Placement { area, pos, turns }, entry, rng)?;
            }
            Err(HouseError::NeverFits) => house.board_up(area, pos),
            Err(error) => return Err(error.into()),
        }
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
    let house = house(&data, &[Side::East])?;
    let closet = tile("closet", &[Area::GroundFloor], &[Side::North]);
    // Entered from the start room, through its west side: only one turn faces it.
    let turns = house.turns_for(&closet, Area::GroundFloor, EAST_OF_START, Side::West);
    assert_eq!(turns, [3]);
    Ok(())
}

#[test]
fn never_on_an_occupied_cell_or_outside_its_areas() -> TestResult {
    let data = data()?;
    let house = house(&data, &[Side::East])?;
    let closet = tile("closet", &[Area::GroundFloor], &Side::ALL);
    let origin = house.turns_for(&closet, Area::GroundFloor, Pos::ORIGIN, Side::West);
    assert_eq!(origin, []);
    let crypt = tile("crypt", &[Area::Basement], &Side::ALL);
    let wrong = house.turns_for(&crypt, Area::GroundFloor, EAST_OF_START, Side::West);
    assert_eq!(wrong, []);
    Ok(())
}

#[test]
fn a_room_is_placed_only_as_drawn_and_turned_to_fit() -> TestResult {
    let data = data()?;
    let mut house = house(&data, &[Side::East])?;
    let closet = tile("closet", &[Area::GroundFloor], &[Side::North]);
    let refused = house.place(&data, &closet, at(0), Side::West, &mut rng());
    assert!(matches!(refused, Err(HouseError::Illegal(_))));
    house.place(&data, &closet, at(3), Side::West, &mut rng())?;
    let board = house.board(Area::GroundFloor).ok_or("no board")?;
    let placed = board.room(EAST_OF_START).ok_or("not placed")?;
    assert_eq!(placed.tile.doors, [Side::West]);
    Ok(())
}

#[test]
fn doors_into_walls_are_blocked_from_either_side() -> TestResult {
    let data = data()?;
    // The new room's north and south doors are open, its west one connects.
    let mut joined = house(&data, &[Side::East, Side::South])?;
    let closet = tile("closet", &[Area::GroundFloor], &[Side::North, Side::West]);
    joined.place(&data, &closet, at(0), Side::West, &mut rng())?;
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

/// Draws for the spot east of the start room, entered from the west.
fn draw_east(house: &mut House) -> Result<Tile, HouseError> {
    house.draw_for(Area::GroundFloor, EAST_OF_START, Side::West, &mut rng())
}

#[test]
fn a_tile_that_does_not_fit_is_discarded() -> TestResult {
    let data = data()?;
    let mut house = house(&data, &[Side::East])?;
    // Drawn from the end.
    house.deck = vec![
        tile("closet", &[Area::GroundFloor], &[Side::North]),
        tile("crypt", &[Area::Basement], &[Side::North]),
    ];
    let drawn = draw_east(&mut house)?;
    assert_eq!(drawn.room, "closet");
    assert_eq!(house.discard_len(), 1);
    assert!(!house.ended());
    Ok(())
}

#[test]
fn an_empty_deck_takes_the_discard_pile_back() -> TestResult {
    let data = data()?;
    let mut house = house(&data, &[Side::East])?;
    house.discard = vec![tile("closet", &[Area::GroundFloor], &[Side::North])];
    let drawn = draw_east(&mut house)?;
    assert_eq!(drawn.room, "closet");
    assert_eq!(house.discard_len(), 0);
    Ok(())
}

#[test]
fn nothing_can_be_drawn_for_a_spot_nothing_fits() -> TestResult {
    let data = data()?;
    let mut house = house(&data, &[Side::East])?;
    house.deck = vec![tile("crypt", &[Area::Basement], &[Side::North])];
    assert!(matches!(draw_east(&mut house), Err(HouseError::NeverFits)));
    // What did not fit is kept for other spots.
    assert_eq!(house.deck_len() + house.discard_len(), 1);
    assert!(!house.ended());
    Ok(())
}

#[test]
fn the_game_ends_when_no_rooms_are_left() -> TestResult {
    let data = data()?;
    let mut house = house(&data, &[Side::East])?;
    assert!(house.ended());
    assert!(matches!(draw_east(&mut house), Err(HouseError::NeverFits)));
    Ok(())
}

#[test]
fn a_boarded_up_spot_is_walled_off_for_good() -> TestResult {
    let data = data()?;
    let mut house = house(&data, &[Side::East])?;
    house.board_up(Area::GroundFloor, EAST_OF_START);
    let board = house.board(Area::GroundFloor).ok_or("no board")?;
    assert!(board.is_dead(EAST_OF_START));
    assert!(!board.is_empty_at(EAST_OF_START));
    assert_eq!(board.link(Pos::ORIGIN, Side::East), Link::Blocked);
    assert_eq!(board.blocked_doors(Pos::ORIGIN), [Side::East]);
    assert!(!board.openings().contains(&EAST_OF_START));
    assert_eq!(board.entrances(EAST_OF_START), []);
    // Even a door cannot be opened onto it.
    assert_eq!(house.openable_doors(Area::GroundFloor, Pos::ORIGIN), []);
    Ok(())
}

#[test]
fn an_open_door_is_an_entrance_to_the_spot_it_leads_to() -> TestResult {
    let data = data()?;
    let house = house(&data, &[Side::East, Side::South])?;
    let board = house.board(Area::GroundFloor).ok_or("no board")?;
    assert_eq!(board.entrances(EAST_OF_START), [(Pos::ORIGIN, Side::East)]);
    let north = Pos { x: 0, y: -1 };
    assert_eq!(board.entrances(north), []);
    Ok(())
}

#[test]
fn a_doorway_can_be_stood_in() -> TestResult {
    let data = data()?;
    let house = house(&data, &[Side::East])?;
    let doorway = house
        .doorway(Area::GroundFloor, Pos::ORIGIN, Side::East)
        .ok_or("no doorway")?;
    assert!(house.is_door(doorway));
    assert!(house.is_standable(doorway));
    assert_eq!(
        house.doorway(Area::GroundFloor, Pos::ORIGIN, Side::West),
        None
    );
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
        assert_eq!(house.deck_len() + used.len(), data.rooms.len());
    }
    Ok(())
}

#[test]
fn whole_games_end_and_keep_the_rules() -> TestResult {
    let data = data()?;
    for seed in 0..30 {
        let mut rng = fastrand::Rng::with_seed(seed);
        let mut house = House::new(&data, &mut rng)?;
        fill(&mut house, &data, &mut rng)?;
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
    fill(&mut house, data, &mut rng)?;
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
            let reached = house.search(start, None, None, &|_, _| 0);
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

#[test]
fn a_blocked_door_can_be_opened_from_this_side() -> TestResult {
    let data = data()?;
    let mut rng = rng();
    let mut house = house(&data, &[Side::East, Side::West])?;
    // Its only door faces away from the start room.
    let closet = tile("closet", &[Area::GroundFloor], &[Side::East]);
    let board = &mut house.boards[1];
    board.insert(&data, EAST_OF_START, closet, &[], &mut rng)?;
    assert_eq!(board.link(Pos::ORIGIN, Side::East), Link::Blocked);
    assert_eq!(
        house.openable_doors(Area::GroundFloor, Pos::ORIGIN),
        [Side::East]
    );
    // The door west leads to empty space, so there is nothing to open.
    let refused = house.open_door(&data, Area::GroundFloor, Pos::ORIGIN, Side::West, &mut rng);
    assert!(matches!(refused, Err(HouseError::NotBlocked)));

    let opened = house.open_door(&data, Area::GroundFloor, Pos::ORIGIN, Side::East, &mut rng)?;
    assert_eq!(opened, EAST_OF_START);
    let board = house.board(Area::GroundFloor).ok_or("no board")?;
    assert_eq!(board.link(Pos::ORIGIN, Side::East), Link::Connects);

    let from = house
        .standable_cells(Area::GroundFloor, Pos::ORIGIN)
        .next()
        .ok_or("nowhere to stand")?;
    let beyond = (Area::GroundFloor, EAST_OF_START);
    assert_eq!(house.room_hops(from).get(&beyond), Some(&1));
    let dear = house.room_costs(from, |area, pos| u32::from((area, pos) == beyond));
    assert_eq!(dear.get(&beyond), Some(&2));
    Ok(())
}

#[test]
fn a_starting_room_keeps_its_stairs_when_a_door_is_opened() -> TestResult {
    let data = data()?;
    let area = Area::GroundFloor;
    let mut opened = 0;
    for seed in 0..40 {
        let mut rng = fastrand::Rng::with_seed(seed);
        let mut house = House::new(&data, &mut rng)?;
        let stairs = house.portals().len();
        let board = house.board(area).ok_or("no board")?;
        let start = board.room(Pos::ORIGIN).ok_or("no start")?;
        let Some(side) = Side::ALL.into_iter().find(|side| {
            !start.tile.doors.contains(side) && board.is_empty_at(Pos::ORIGIN.neighbor(*side))
        }) else {
            continue;
        };
        // A room beside the start, its door facing the start's wall.
        let neighbor = Pos::ORIGIN.neighbor(side);
        let closet = tile("closet", &[area], &[side.opposite()]);
        house.boards[1].insert(&data, neighbor, closet, &[], &mut rng)?;
        match house.open_door(&data, area, neighbor, side.opposite(), &mut rng) {
            Ok(at) => assert_eq!(at, Pos::ORIGIN),
            // The room may have no wall left for both the stairs and another door.
            Err(HouseError::Generate(_)) => continue,
            Err(error) => return Err(error.into()),
        }
        opened += 1;
        assert_eq!(house.portals().len(), stairs, "seed {seed}");
    }
    assert!(opened > 20, "{opened}");
    Ok(())
}
