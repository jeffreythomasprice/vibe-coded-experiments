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
        windows: Vec::new(),
        outside: false,
    }
}

/// A house whose ground floor holds one room with these doors, with nothing drawn yet.
fn house(data: &GameData, doors: &[Side]) -> Result<House, GenError> {
    let mut boards = AREAS.map(Board::new);
    let start = tile("foyer", &[Area::GroundFloor], doors);
    boards[1].insert(data, Pos::ORIGIN, start, &[], &mut rng())?;
    Ok(House {
        boards,
        links: Vec::new(),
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
    let closet = tile("abandoned_room", &[], &[Side::North, Side::West]);
    assert_eq!(closet.turned(1).doors, [Side::North, Side::East]);
    assert_eq!(closet.turned(4), closet);
}

#[test]
fn a_placement_needs_facing_doors() -> TestResult {
    let data = data()?;
    let house = house(&data, &[Side::East, Side::North])?;
    let closet = tile("abandoned_room", &[Area::GroundFloor], &[Side::North]);
    // Entered from the start room, through its west side: only one turn faces it.
    let turns = house.turns_for(&closet, Area::GroundFloor, EAST_OF_START, Side::West);
    assert_eq!(turns, [3]);
    Ok(())
}

#[test]
fn never_on_an_occupied_cell_or_outside_its_areas() -> TestResult {
    let data = data()?;
    let house = house(&data, &[Side::East])?;
    let closet = tile("abandoned_room", &[Area::GroundFloor], &Side::ALL);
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
    let mut house = house(&data, &[Side::East, Side::North])?;
    let closet = tile("abandoned_room", &[Area::GroundFloor], &[Side::North]);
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
    let closet = tile(
        "abandoned_room",
        &[Area::GroundFloor],
        &[Side::North, Side::West],
    );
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
        tile(
            "abandoned_room",
            &[Area::GroundFloor],
            &[Side::North, Side::East],
        ),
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
        tile("abandoned_room", &[Area::GroundFloor], &[Side::North]),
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
    let mut house = house(&data, &[Side::East, Side::North])?;
    // Drawn from the end.
    house.deck = vec![
        tile("abandoned_room", &[Area::GroundFloor], &[Side::North]),
        tile("crypt", &[Area::Basement], &[Side::North]),
    ];
    let drawn = draw_east(&mut house)?;
    assert_eq!(drawn.room, "abandoned_room");
    assert_eq!(house.discard_len(), 1);
    assert!(!house.ended());
    Ok(())
}

#[test]
fn an_empty_deck_takes_the_discard_pile_back() -> TestResult {
    let data = data()?;
    let mut house = house(&data, &[Side::East, Side::North])?;
    house.discard = vec![tile("abandoned_room", &[Area::GroundFloor], &[Side::North])];
    let drawn = draw_east(&mut house)?;
    assert_eq!(drawn.room, "abandoned_room");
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
fn a_room_drawn_to_be_put_anywhere_fits_somewhere_and_goes_where_told() -> TestResult {
    let data = data()?;
    let mut rng = rng();
    let mut house = house(&data, &[Side::East])?;
    // Drawn from the end: the room for the basement is passed over.
    house.deck = vec![
        tile(
            "abandoned_room",
            &[Area::GroundFloor],
            &[Side::West, Side::North],
        ),
        tile("crypt", &[Area::Basement], &[Side::North]),
    ];
    let drawn = house
        .draw_anywhere(Area::GroundFloor, &mut rng)
        .ok_or("nothing drawn")?;
    assert_eq!(drawn.room, "abandoned_room");
    assert_eq!(house.discard_len(), 1);
    let spots = house.spots_in(&drawn, Area::GroundFloor);
    assert_eq!(spots.len(), 1);
    let (pos, turns) = spots[0];
    assert_eq!(pos, EAST_OF_START);
    assert!(
        house
            .fitting_turns(&drawn, Area::GroundFloor, pos)
            .contains(&turns)
    );
    // Nowhere else, and not turned so that no door meets.
    let nowhere = Pos { x: 5, y: 5 };
    assert!(
        house
            .fitting_turns(&drawn, Area::GroundFloor, nowhere)
            .is_empty()
    );
    let bad = (0..4).find(|turns| {
        !house
            .fitting_turns(&drawn, Area::GroundFloor, pos)
            .contains(turns)
    });
    let bad = bad.ok_or("every turn fits")?;
    let refused = house.place_in(
        &data,
        &drawn,
        Placement {
            area: Area::GroundFloor,
            pos,
            turns: bad,
        },
        &mut rng,
    );
    assert!(matches!(refused, Err(HouseError::Illegal(_))));
    house.place_in(
        &data,
        &drawn,
        Placement {
            area: Area::GroundFloor,
            pos,
            turns,
        },
        &mut rng,
    )?;
    assert_eq!(house.find("abandoned_room"), Some((Area::GroundFloor, pos)));
    Ok(())
}

#[test]
fn nothing_is_drawn_to_be_put_anywhere_when_nothing_fits() -> TestResult {
    let data = data()?;
    let mut house = house(&data, &[Side::East])?;
    house.deck = vec![tile("crypt", &[Area::Basement], &[Side::North])];
    assert!(house.draw_anywhere(Area::GroundFloor, &mut rng()).is_none());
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
fn starts_with_the_rooms_the_data_puts_down() -> TestResult {
    let data = data()?;
    for seed in 0..20 {
        let house = House::new(&data, &mut fastrand::Rng::with_seed(seed))?;
        let mut used = HashSet::new();
        for room in data.rooms.iter().filter(|room| room.start.is_some()) {
            let [x, y] = room.start.ok_or("no start")?;
            let (area, pos) = house.find(&room.id).ok_or("not placed")?;
            assert_eq!(
                (pos, Some(area)),
                (Pos { x, y }, room.areas.first().copied())
            );
            used.insert(room.id.clone());
        }
        // The entrance hall, foyer and grand staircase, and one landing on each other floor.
        assert_eq!(used.len(), 5);
        assert_eq!(house.deck_len() + used.len(), data.rooms.len());
        for area in AREAS {
            let board = house.board(area).ok_or("no board")?;
            assert!(board.room(Pos::ORIGIN).is_some(), "{area:?}");
        }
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
fn the_entrance_has_a_front_door_that_leads_nowhere_and_stairs_to_the_landing() -> TestResult {
    let data = data()?;
    for seed in 0..30 {
        let house = House::new(&data, &mut fastrand::Rng::with_seed(seed))?;
        let ground = house.board(Area::GroundFloor).ok_or("no board")?;
        assert_eq!(ground.exit(), Some(Side::South));
        assert_eq!(ground.link(Pos::ORIGIN, Side::South), Link::Exit);
        let beyond = Pos::ORIGIN.neighbor(Side::South);
        assert!(!ground.is_empty_at(beyond));
        assert!(!ground.openings().contains(&beyond));
        for area in [Area::Basement, Area::SecondFloor] {
            let board = house.board(area).ok_or("no board")?;
            assert_eq!(board.exit(), None);
        }
        // Up the grand staircase and back down, two cells wide.
        assert_eq!(house.portals().len(), 4, "seed {seed}");
        let stair = |area, pos, id: &str| {
            let room = house.board(area)?.room(pos)?;
            Some(
                room.plan
                    .things
                    .iter()
                    .filter(|t| t.walkable && t.id == id)
                    .count(),
            )
        };
        let (area, pos) = house.find("grand_staircase").ok_or("no staircase room")?;
        assert_eq!(stair(area, pos, "grand_staircase"), Some(1));
        assert_eq!(
            stair(Area::SecondFloor, Pos::ORIGIN, "grand_staircase"),
            Some(1)
        );
        // Nothing yet joins the basement to the rest.
        assert!(house.find("stairs_from_basement").is_none());
        assert_eq!(
            stair(Area::GroundFloor, Pos { x: 0, y: -1 }, "spiral_stair"),
            Some(0)
        );
    }
    Ok(())
}
#[test]
fn every_standable_cell_can_be_reached() -> TestResult {
    let data = data()?;
    for seed in 0..20 {
        let house = play(&data, seed)?;
        let cells = standable(&house);
        let start = house
            .standable_cells(Area::GroundFloor, Pos::ORIGIN)
            .next()
            .ok_or("nowhere to stand")?;
        let reached = house.search(start, None, None, &|_, _| 0);
        let stairs_down = house.find("stairs_from_basement").is_some();
        for cell in &cells {
            // The basement is only joined to the rest by its stairs, or a way down.
            let cut_off = cell.area == Area::Basement && !stairs_down;
            let chute = house.find("coal_chute").is_some();
            if !cut_off && !(cell.area == Area::Basement && chute) {
                assert!(reached.contains_key(cell), "seed {seed}: {cell:?}");
            }
        }
        if stairs_down {
            // And back, from the foot of the stairs.
            let (area, pos) = house.find("stairs_from_basement").ok_or("no stairs")?;
            let foot = house.standable_cells(area, pos).next().ok_or("no cell")?;
            let reached = house.search(foot, None, None, &|_, _| 0);
            for cell in cells.iter().filter(|c| c.area != Area::Basement) {
                assert!(reached.contains_key(cell), "seed {seed}: {cell:?}");
            }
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
    let from = in_area(Area::GroundFloor).ok_or("no ground floor")?;
    let to = in_area(Area::SecondFloor).ok_or("no cell")?;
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
fn the_upper_landing_is_three_rooms_up_and_the_basement_is_cut_off() -> TestResult {
    let data = data()?;
    let house = House::new(&data, &mut rng())?;
    let from = house
        .standable_cells(Area::GroundFloor, Pos::ORIGIN)
        .next()
        .ok_or("no cell")?;
    let hops = house.room_hops(from);
    // Through the foyer and the grand staircase, then up.
    assert_eq!(hops.get(&(Area::GroundFloor, Pos::ORIGIN)), Some(&0));
    assert_eq!(
        hops.get(&(Area::GroundFloor, Pos { x: 0, y: -1 })),
        Some(&1)
    );
    assert_eq!(hops.get(&(Area::SecondFloor, Pos::ORIGIN)), Some(&3));
    assert_eq!(hops.get(&(Area::Basement, Pos::ORIGIN)), None);
    Ok(())
}

#[test]
fn the_stairs_from_the_basement_join_it_to_the_foyer() -> TestResult {
    let data = data()?;
    let mut rng = rng();
    let mut house = House::new(&data, &mut rng)?;
    let stairs = Tile {
        room: "stairs_from_basement".into(),
        name: "Stairs From Basement".into(),
        areas: vec![Area::Basement],
        doors: rooms::room_doors(&data, "stairs_from_basement")?,
        windows: Vec::new(),
        outside: false,
    };
    let spot = Pos { x: 0, y: -1 };
    // Entered from the landing below it, which is to its south.
    let placement = Placement {
        area: Area::Basement,
        pos: spot,
        turns: 0,
    };
    let changed = house.place(&data, &stairs, placement, Side::South, &mut rng)?;
    // The foyer was made again, with the stairs.
    assert_eq!(changed, [(Area::GroundFloor, Pos { x: 0, y: -1 })]);
    assert_eq!(house.portals().len(), 8);
    let from = house
        .standable_cells(Area::GroundFloor, Pos::ORIGIN)
        .next()
        .ok_or("no cell")?;
    let hops = house.room_hops(from);
    assert_eq!(hops.get(&(Area::Basement, spot)), Some(&2));
    assert_eq!(hops.get(&(Area::Basement, Pos::ORIGIN)), Some(&3));
    Ok(())
}

#[test]
fn the_coal_chute_only_goes_down() -> TestResult {
    let data = data()?;
    let mut rng = rng();
    let mut house = House::new(&data, &mut rng)?;
    let chute = Tile {
        room: "coal_chute".into(),
        name: "Coal Chute".into(),
        areas: vec![Area::GroundFloor],
        doors: rooms::room_doors(&data, "coal_chute")?,
        windows: Vec::new(),
        outside: false,
    };
    // Beside the entrance hall, entered through the door it shares.
    let placed = [Side::East, Side::West].into_iter().find_map(|side| {
        let entry = side.opposite();
        let pos = Pos::ORIGIN.neighbor(side);
        let turns = *house
            .turns_for(&chute, Area::GroundFloor, pos, entry)
            .first()?;
        Some(Placement {
            area: Area::GroundFloor,
            pos,
            turns,
        })
    });
    let placement = placed.ok_or("nowhere to put the chute")?;
    let entry = [Side::East, Side::West]
        .into_iter()
        .find(|side| Pos::ORIGIN.neighbor(*side) == placement.pos)
        .ok_or("no side")?
        .opposite();
    house.place(&data, &chute, placement, entry, &mut rng)?;
    let portals = house.portals();
    assert_eq!(portals.len(), 4 + 2);
    let down: Vec<_> = portals
        .iter()
        .filter(|p| p.to.area == Area::Basement)
        .collect();
    assert_eq!(down.len(), 2);
    assert!(portals.iter().all(|p| p.from.area != Area::Basement));
    // They land on a cell that can be stood on.
    assert!(down.iter().all(|p| house.is_standable(p.to)));
    Ok(())
}

#[test]
fn a_room_can_be_moved_to_another_board_where_its_door_meets_another() -> TestResult {
    let data = data()?;
    let mut rng = rng();
    let mut house = House::new(&data, &mut rng)?;
    let elevator = Tile {
        room: "mystic_elevator".into(),
        name: "Mystic Elevator".into(),
        areas: vec![Area::GroundFloor, Area::SecondFloor, Area::Basement],
        doors: rooms::room_doors(&data, "mystic_elevator")?,
        windows: Vec::new(),
        outside: false,
    };
    let entry = Side::West;
    let pos = Pos::ORIGIN.neighbor(Side::East);
    let turns = *house
        .turns_for(&elevator, Area::GroundFloor, pos, entry)
        .first()
        .ok_or("does not fit")?;
    house.place(
        &data,
        &elevator,
        Placement {
            area: Area::GroundFloor,
            pos,
            turns,
        },
        entry,
        &mut rng,
    )?;
    let from = (Area::GroundFloor, pos);
    let spots = house.spots_for(from, &[Area::SecondFloor]);
    assert!(!spots.is_empty());
    for &(area, at, turns) in &spots {
        assert_eq!(area, Area::SecondFloor);
        assert_ne!(at, Pos::ORIGIN);
        let tile = house
            .board(from.0)
            .and_then(|b| b.room(from.1))
            .ok_or("gone")?
            .tile
            .clone();
        let board = house.board(area).ok_or("no board")?;
        assert!(board.accepts(at, &tile.turned(turns)));
    }
    let to = spots[0];
    house.move_room(&data, from, to, &mut rng)?;
    assert_eq!(house.find("mystic_elevator"), Some((to.0, to.1)));
    let ground = house.board(Area::GroundFloor).ok_or("no board")?;
    assert!(ground.room(pos).is_none());
    let upper = house.board(Area::SecondFloor).ok_or("no board")?;
    let moved = upper.room(to.1).ok_or("not there")?;
    assert_eq!(upper.link(to.1, moved.tile.doors[0]), Link::Connects);
    // Somewhere it does not fit is refused.
    let refused = house.move_room(
        &data,
        (to.0, to.1),
        (Area::Basement, Pos { x: 9, y: 9 }, 0),
        &mut rng,
    );
    assert!(refused.is_err());
    Ok(())
}
#[test]
fn a_blocked_door_can_be_opened_from_this_side() -> TestResult {
    let data = data()?;
    let mut rng = rng();
    let mut house = house(&data, &[Side::East, Side::West])?;
    // Its only door faces away from the start room.
    let closet = tile("abandoned_room", &[Area::GroundFloor], &[Side::East]);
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
fn a_room_with_stairs_keeps_them_when_a_door_is_opened() -> TestResult {
    let data = data()?;
    let area = Area::GroundFloor;
    let mut rng = rng();
    let mut house = House::new(&data, &mut rng)?;
    let portals = house.portals().len();
    // The grand staircase has one door, to the south; put a room beside it, facing it.
    let stair_room = Pos { x: 0, y: -2 };
    let neighbor = stair_room.neighbor(Side::West);
    let room = tile("abandoned_room", &[area], &[Side::East]);
    house.boards[1].insert(&data, neighbor, room, &[], &mut rng)?;
    let opened = house.open_door(&data, area, neighbor, Side::East, &mut rng)?;
    assert_eq!(opened, stair_room);
    let board = house.board(area).ok_or("no board")?;
    assert_eq!(board.link(neighbor, Side::East), Link::Connects);
    let room = board.room(stair_room).ok_or("no room")?;
    assert!(
        room.plan
            .things
            .iter()
            .any(|t| t.walkable && t.id == "grand_staircase")
    );
    assert_eq!(house.portals().len(), portals);
    Ok(())
}

/// A closet with one door onto the start room's east side.
fn closet() -> Tile {
    tile("abandoned_room", &[Area::GroundFloor], &[Side::North])
}

#[test]
fn a_tile_cannot_seal_a_floor_off() -> TestResult {
    let data = data()?;
    // The start room has one door, so the spot east of it is the only way to add rooms.
    let house = house(&data, &[Side::East])?;
    let board = house.board(Area::GroundFloor).ok_or("no board")?;
    // A closet with only the door back would leave no free doorway: not allowed.
    assert!(board.seals(EAST_OF_START, &closet().turned(3)));
    let turns = house.turns_for(&closet(), Area::GroundFloor, EAST_OF_START, Side::West);
    assert_eq!(turns, [], "the closet would seal the floor");
    // A room with another door onto an empty place leaves a way on.
    let corridor = tile(
        "dusty_hallway",
        &[Area::GroundFloor],
        &[Side::West, Side::East],
    );
    assert!(!board.seals(EAST_OF_START, &corridor));
    let turns = house.turns_for(&corridor, Area::GroundFloor, EAST_OF_START, Side::West);
    assert_eq!(turns, [0, 2]);
    Ok(())
}

#[test]
fn a_floor_with_another_free_doorway_can_take_a_dead_end() -> TestResult {
    let data = data()?;
    let house = house(&data, &[Side::East, Side::South])?;
    let board = house.board(Area::GroundFloor).ok_or("no board")?;
    assert!(!board.seals(EAST_OF_START, &closet().turned(3)));
    let turns = house.turns_for(&closet(), Area::GroundFloor, EAST_OF_START, Side::West);
    assert_eq!(turns, [3]);
    Ok(())
}

#[test]
fn adjacent_rooms_are_those_with_a_door_between_them_or_else_any_that_share_a_side() -> TestResult {
    let data = data()?;
    let mut house = house(&data, &[Side::East, Side::South])?;
    // A room east of the start room whose door onto it faces back, and another south of
    // it whose wall faces north.
    let hall = tile(
        "dusty_hallway",
        &[Area::GroundFloor],
        &[Side::West, Side::East],
    );
    house.place(&data, &hall, at(0), Side::West, &mut rng())?;
    let south = Placement {
        area: Area::GroundFloor,
        pos: Pos { x: 0, y: 1 },
        turns: 0,
    };
    let wall = tile(
        "storeroom",
        &[Area::GroundFloor],
        &[Side::South, Side::East],
    );
    house
        .place(&data, &wall, south, Side::North, &mut rng())
        .ok();
    let board = house.board(Area::GroundFloor).ok_or("no board")?;
    assert_eq!(board.adjacent(Pos::ORIGIN, true), [EAST_OF_START]);
    let any = board.adjacent(Pos::ORIGIN, false);
    assert!(any.contains(&EAST_OF_START));
    Ok(())
}

#[test]
fn line_of_sight_runs_straight_through_uninterrupted_doors() -> TestResult {
    let data = data()?;
    let mut house = house(&data, &[Side::East, Side::South])?;
    let hall = tile(
        "dusty_hallway",
        &[Area::GroundFloor],
        &[Side::West, Side::East],
    );
    house.place(&data, &hall, at(0), Side::West, &mut rng())?;
    let second = Placement {
        area: Area::GroundFloor,
        pos: Pos { x: 2, y: 0 },
        turns: 0,
    };
    house.place(&data, &hall, second, Side::West, &mut rng())?;
    let bend = Placement {
        area: Area::GroundFloor,
        pos: Pos { x: 3, y: 0 },
        turns: 0,
    };
    let corner = tile("kitchen", &[Area::GroundFloor], &[Side::West, Side::South]);
    house.place(&data, &corner, bend, Side::West, &mut rng())?;
    let board = house.board(Area::GroundFloor).ok_or("no board")?;
    let seen = board.line_of_sight(Pos::ORIGIN, |_| false);
    // Straight east through three doors; the line does not turn the corner.
    assert_eq!(
        seen,
        [EAST_OF_START, Pos { x: 2, y: 0 }, Pos { x: 3, y: 0 }]
    );
    // Smoke in the middle room hides it and what is behind it.
    let blocked = board.line_of_sight(Pos::ORIGIN, |pos| pos == Pos { x: 2, y: 0 });
    assert_eq!(blocked, [EAST_OF_START]);
    // From the room at the end, the line runs back the other way.
    assert!(
        board
            .line_of_sight(Pos { x: 3, y: 0 }, |_| false)
            .contains(&Pos::ORIGIN)
    );
    Ok(())
}

#[test]
fn places_are_a_number_of_rooms_apart() {
    assert_eq!(Pos::ORIGIN.distance(Pos { x: 3, y: -2 }), 5);
    assert_eq!(Pos::ORIGIN.distance(Pos::ORIGIN), 0);
}

/// A board with a room at the origin and, if given, one beside it on `neighbor`.
fn board_with_windows(
    data: &GameData,
    windows: &[Side],
    outside: bool,
) -> Result<Board, Box<dyn std::error::Error>> {
    let mut board = Board::new(Area::GroundFloor);
    let mut start = tile("bedroom", &[Area::GroundFloor], &[Side::North]);
    start.windows = windows.to_vec();
    start.outside = outside;
    board.insert(data, Pos::ORIGIN, start, &[], &mut rng())?;
    Ok(board)
}

#[test]
fn a_window_looks_outside_only_where_no_room_is() -> TestResult {
    let data = data()?;
    let mut board = board_with_windows(&data, &[Side::South], false)?;
    assert!(board.has_outside_window(Pos::ORIGIN));
    assert!(board.is_exposed(Pos::ORIGIN));
    // A room beyond the window means the window faces it, and it does not count.
    let beyond = Pos::ORIGIN.neighbor(Side::South);
    board.insert(
        &data,
        beyond,
        tile("foyer", &[Area::GroundFloor], &[Side::North]),
        &[],
        &mut rng(),
    )?;
    assert!(!board.has_outside_window(Pos::ORIGIN));
    assert!(!board.is_exposed(Pos::ORIGIN));
    Ok(())
}

#[test]
fn a_window_onto_a_boarded_up_place_is_a_false_window() -> TestResult {
    let data = data()?;
    let mut board = board_with_windows(&data, &[Side::South], false)?;
    board.kill(Pos::ORIGIN.neighbor(Side::South));
    assert!(!board.has_outside_window(Pos::ORIGIN));
    Ok(())
}

#[test]
fn a_window_on_another_side_does_not_see_a_room_there() -> TestResult {
    let data = data()?;
    let mut board = board_with_windows(&data, &[Side::South], false)?;
    // A room to the north, where the window is not.
    board.insert(
        &data,
        Pos::ORIGIN.neighbor(Side::North),
        tile("foyer", &[Area::GroundFloor], &[Side::South]),
        &[],
        &mut rng(),
    )?;
    assert!(board.has_outside_window(Pos::ORIGIN));
    Ok(())
}

#[test]
fn an_outside_room_is_exposed_without_windows_and_windows_turn_with_the_tile() -> TestResult {
    let data = data()?;
    let board = board_with_windows(&data, &[], true)?;
    assert!(!board.has_outside_window(Pos::ORIGIN));
    assert!(board.is_exposed(Pos::ORIGIN));

    let mut turned = tile("bedroom", &[Area::GroundFloor], &[Side::North]);
    turned.windows = vec![Side::South];
    let once = turned.turned(1);
    assert_eq!(once.windows, [Side::South.turned(1)]);
    assert_ne!(once.windows, turned.windows);
    Ok(())
}

#[test]
fn the_real_windows_and_outside_rooms_come_with_their_tiles() -> TestResult {
    let data = data()?;
    let house = House::new(&data, &mut rng())?;
    let hall = house
        .board(Area::GroundFloor)
        .and_then(|board| board.room(Pos::ORIGIN))
        .ok_or("no hall")?;
    assert_eq!(hall.tile.room, "entrance_hall");
    assert!(hall.tile.outside);
    let windowed: Vec<&str> = data
        .rooms
        .iter()
        .filter(|room| !room.windows.is_empty())
        .map(|room| room.id.as_str())
        .collect();
    for room in [
        "bedroom",
        "master_bedroom",
        "chapel",
        "dining_room",
        "grand_staircase",
    ] {
        assert!(windowed.contains(&room), "{room}");
    }
    assert_eq!(windowed.len(), 5);
    let outside: Vec<&str> = data
        .rooms
        .iter()
        .filter(|room| room.outside)
        .map(|room| room.id.as_str())
        .collect();
    assert_eq!(outside.len(), 7, "{outside:?}");
    Ok(())
}
