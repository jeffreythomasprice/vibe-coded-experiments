//! The layout styles. Each one chooses the sides for the doors, carves the floor and
//! places the floor things. To add one, add a [`Layout`] variant, a module here and its
//! arms in [`build`].

mod grid;
mod hallway;
mod maze;
mod open;

use data::{GameData, Layout, Room, Surface, ThingRange};

use crate::furnish::Canvas;
use crate::{Cell, GenError, Grid, ROOM_SIZE, RoomPlan, Side, select};

/// The floor things scattered where a layout does not say how many.
const OPEN_THINGS: ThingRange = ThingRange([4, 7]);
const GRID_THINGS: ThingRange = ThingRange([0, 2]);
const HALLWAY_THINGS: ThingRange = ThingRange([0, 2]);
const MAZE_THINGS: ThingRange = ThingRange([2, 4]);

/// Makes one attempt at the room; `None` if the signature thing did not fit.
pub(crate) fn build(
    data: &GameData,
    room: &Room,
    doors: &[Side],
    stairs: &[&str],
    rng: &mut fastrand::Rng,
) -> Result<Option<RoomPlan>, GenError> {
    let floor = select::texture(data, room, Surface::Floor, rng)?;
    let wall = select::texture(data, room, Surface::Wall, rng)?;
    let fill = select::fill(data, room)?;
    let signature = select::thing(data, room, &room.signature)?;

    let mut cells = walls(doors);
    match &room.layout {
        Layout::Open { .. } | Layout::Grid { .. } => {}
        Layout::Hallway { widths, .. } => {
            let width = rng.choice(widths).map_or(2, |&width| width.into());
            hallway::carve(&mut cells, doors, width);
        }
        Layout::Maze { loops, .. } => maze::carve(&mut cells, doors, *loops, rng),
    }

    let mut canvas = Canvas::new(cells, doors, fill.as_ref());
    // First, while there is the most space.
    for id in stairs {
        let stair = select::thing(data, room, id)?;
        if !canvas.place_stair(stair, rng) {
            return Ok(None);
        }
    }
    let placed = match &room.layout {
        Layout::Open { things } => open::furnish(
            &mut canvas,
            data,
            room,
            signature,
            things.unwrap_or(OPEN_THINGS).into(),
            rng,
        ),
        Layout::Grid {
            pitch,
            motif,
            things,
        } => {
            grid::lattice(&mut canvas, data, room, *pitch, motif, rng)?;
            // The motif usually includes the signature.
            let present = canvas.things.iter().any(|t| t.id == signature.id);
            let placed = present || canvas.scatter(signature, rng);
            let pool = select::pool(data, room, data::Placement::Floor);
            canvas.loose(&pool, things.unwrap_or(GRID_THINGS).into(), rng);
            placed
        }
        Layout::Hallway { things, .. } => open::furnish(
            &mut canvas,
            data,
            room,
            signature,
            things.unwrap_or(HALLWAY_THINGS).into(),
            rng,
        ),
        // Only dead ends and loops can take a thing without cutting a path.
        Layout::Maze { things, .. } => open::furnish(
            &mut canvas,
            data,
            room,
            signature,
            things.unwrap_or(MAZE_THINGS).into(),
            rng,
        ),
    };
    if !placed {
        return Ok(None);
    }
    canvas.decorate(data, room, rng);

    Ok(Some(RoomPlan {
        room: room.id.clone(),
        name: room.name.clone(),
        style: room.layout.style(),
        floor,
        wall,
        fill,
        doors: doors.to_vec(),
        cells: canvas.cells,
        things: canvas.things,
    }))
}

/// Which sides of a new room have doors, sorted.
pub(crate) fn door_sides(room: &Room, rng: &mut fastrand::Rng) -> Vec<Side> {
    let count = rng.u32(room.doors.range());
    let mut doors = match room.layout {
        Layout::Hallway { .. } => hallway::door_sides(count, rng),
        _ => any_sides(count, rng),
    };
    doors.sort_by_key(|&side| side as u8);
    doors
}

fn any_sides(count: u32, rng: &mut fastrand::Rng) -> Vec<Side> {
    let mut sides = Side::ALL.to_vec();
    rng.shuffle(&mut sides);
    sides.truncate(count as usize);
    sides
}

/// The outer wall with its doors, around an empty floor.
fn walls(doors: &[Side]) -> Grid<Cell> {
    let mut cells = Grid::filled(Cell::Wall);
    for row in 1..ROOM_SIZE - 1 {
        for col in 1..ROOM_SIZE - 1 {
            cells.set(col, row, Cell::Floor);
        }
    }
    for (col, row) in doors.iter().flat_map(|side| side.door_cells()) {
        cells.set(col, row, Cell::Door);
    }
    cells
}
