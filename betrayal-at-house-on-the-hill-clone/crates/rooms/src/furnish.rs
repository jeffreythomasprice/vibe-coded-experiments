//! Putting things in a room. Shared by all layout styles.

use data::{Fill, GameData, Placement, Room, Thing};

use crate::{
    Cell, GRAND_STAIRCASE, Grid, PlacedThing, ROOM_SIZE, SPIRAL_STAIR, Side, path, select,
};

// How many of each kind of thing a room gets, as `[min, max]`.
const FLOOR_DECALS: [u32; 2] = [0, 3];
const WALL_THINGS: [u32; 2] = [1, 3];
const WALL_DECALS: [u32; 2] = [0, 2];
const CEILING_THINGS: [u32; 2] = [0, 1];

fn count([min, max]: [u32; 2], rng: &mut fastrand::Rng) -> u32 {
    rng.u32(min..=max.max(min))
}

/// The cells of a `width` by `height` rectangle.
fn rect(col: u32, row: u32, [width, height]: [u32; 2]) -> impl Iterator<Item = (u32, u32)> {
    (row..row + height).flat_map(move |r| (col..col + width).map(move |c| (c, r)))
}

/// Every top left corner at which a `footprint` stays inside the room, shuffled.
fn places([width, height]: [u32; 2], rng: &mut fastrand::Rng) -> Vec<(u32, u32)> {
    let mut places: Vec<(u32, u32)> = (0..=ROOM_SIZE.saturating_sub(height))
        .flat_map(|row| (0..=ROOM_SIZE.saturating_sub(width)).map(move |col| (col, row)))
        .collect();
    rng.shuffle(&mut places);
    places
}

/// A room being furnished.
pub(crate) struct Canvas {
    pub(crate) cells: Grid<Cell>,
    pub(crate) things: Vec<PlacedThing>,
    inner_walls: bool,
    /// Cells with a floor thing on them.
    blocked: Grid<bool>,
    decals: Grid<bool>,
    hung: Grid<bool>,
    /// The cells in front of doors, which stay clear.
    thresholds: Grid<bool>,
}

impl Canvas {
    pub(crate) fn new(cells: Grid<Cell>, doors: &[Side], fill: Option<&Fill>) -> Self {
        let mut thresholds = Grid::filled(false);
        for (col, row) in doors.iter().flat_map(|side| side.threshold_cells()) {
            thresholds.set(col, row, true);
        }
        Self {
            cells,
            things: Vec::new(),
            inner_walls: fill.is_some_and(|fill| fill.texture().is_none()),
            blocked: Grid::filled(false),
            decals: Grid::filled(false),
            hung: Grid::filled(false),
            thresholds,
        }
    }

    fn record(&mut self, thing: &Thing, col: u32, row: u32) {
        let [width, height] = thing.footprint;
        let footprint = match thing.placement {
            Placement::Wall | Placement::WallDecal => [width, 1],
            _ => [width, height],
        };
        self.things.push(PlacedThing {
            id: thing.id.clone(),
            placement: thing.placement,
            col,
            row,
            footprint,
            walkable: false,
        });
    }

    /// Places a walkable staircase with clear floor below it to get on from.
    pub(crate) fn place_stair(&mut self, stair: &Thing, rng: &mut fastrand::Rng) -> bool {
        let [width, height] = stair.footprint;
        for (col, row) in places(stair.footprint, rng) {
            let approach: Vec<(u32, u32)> = rect(col, row + height, [width, 1]).collect();
            let clear = approach.iter().all(|&(c, r)| {
                c < ROOM_SIZE
                    && r < ROOM_SIZE
                    && self.cells.get(c, r) == Cell::Floor
                    && !self.blocked.get(c, r)
            });
            if clear && self.place_floor(&[(stair, col, row)]) {
                if let Some(placed) = self.things.last_mut() {
                    placed.walkable = true;
                }
                for (c, r) in approach {
                    self.thresholds.set(c, r, true);
                }
                return true;
            }
        }
        false
    }

    /// Places several floor things at once, or none of them.
    pub(crate) fn place_floor(&mut self, group: &[(&Thing, u32, u32)]) -> bool {
        let targets: Vec<(u32, u32)> = group
            .iter()
            .flat_map(|&(thing, col, row)| rect(col, row, thing.footprint))
            .collect();
        let clear = targets.iter().enumerate().all(|(i, &(c, r))| {
            c < ROOM_SIZE
                && r < ROOM_SIZE
                && !self.thresholds.get(c, r)
                && !self.decals.get(c, r)
                && !targets[..i].contains(&(c, r))
        });
        if !clear || !path::try_block(&self.cells, &mut self.blocked, &targets) {
            return false;
        }
        for &(thing, col, row) in group {
            self.record(thing, col, row);
        }
        true
    }

    /// Whether a thing can hang on this cell. Walls are seen from the front, so it must
    /// have floor below it, or with `sideways` beside it.
    pub(crate) fn is_wall_face(&self, col: u32, row: u32, sideways: bool) -> bool {
        let wall = match self.cells.get(col, row) {
            Cell::Wall => !sideways,
            Cell::Fill => self.inner_walls,
            Cell::Floor | Cell::Door => false,
        };
        let floor =
            |c: u32, r: u32| c < ROOM_SIZE && r < ROOM_SIZE && self.cells.get(c, r) == Cell::Floor;
        wall && if sideways {
            floor(col + 1, row) || floor(col.wrapping_sub(1), row)
        } else {
            floor(col, row + 1)
        }
    }

    /// Places `thing` somewhere it fits, if anywhere does.
    pub(crate) fn scatter(&mut self, thing: &Thing, rng: &mut fastrand::Rng) -> bool {
        match thing.placement {
            Placement::Floor => places(thing.footprint, rng)
                .into_iter()
                .any(|(col, row)| self.place_floor(&[(thing, col, row)])),
            Placement::FloorDecal | Placement::Ceiling => {
                let decal = thing.placement == Placement::FloorDecal;
                let place = places(thing.footprint, rng)
                    .into_iter()
                    .find(|&(col, row)| {
                        rect(col, row, thing.footprint).all(|(c, r)| {
                            self.cells.get(c, r) == Cell::Floor
                                && !(decal && (self.decals.get(c, r) || self.blocked.get(c, r)))
                        })
                    });
                let Some((col, row)) = place else {
                    return false;
                };
                if decal {
                    for (c, r) in rect(col, row, thing.footprint) {
                        self.decals.set(c, r, true);
                    }
                }
                self.record(thing, col, row);
                true
            }
            Placement::Wall | Placement::WallDecal => {
                let footprint = [thing.footprint[0], 1];
                // Side faces are a last resort, for rooms whose walls all run downwards.
                let sideways = !self
                    .cells
                    .iter()
                    .any(|(c, r, _)| self.is_wall_face(c, r, false));
                let place = places(footprint, rng).into_iter().find(|&(col, row)| {
                    rect(col, row, footprint)
                        .all(|(c, r)| self.is_wall_face(c, r, sideways) && !self.hung.get(c, r))
                });
                let Some((col, row)) = place else {
                    return false;
                };
                for (c, r) in rect(col, row, footprint) {
                    self.hung.set(c, r, true);
                }
                self.record(thing, col, row);
                true
            }
        }
    }

    /// Scatters between `range` floor things picked from `pool`, repeats allowed.
    pub(crate) fn loose(&mut self, pool: &[&Thing], range: [u32; 2], rng: &mut fastrand::Rng) {
        // Beside real stairs, ones that lead nowhere would mislead.
        let has_stairs = self.things.iter().any(|t| t.walkable);
        let pool: Vec<&Thing> = pool
            .iter()
            .copied()
            .filter(|t| !(has_stairs && [GRAND_STAIRCASE, SPIRAL_STAIR].contains(&t.id.as_str())))
            .collect();
        for _ in 0..count(range, rng) {
            let Some(&thing) = rng.choice(&pool) else {
                return;
            };
            if !self.scatter(thing, rng) {
                tracing::debug!(id = %thing.id, "no space");
            }
        }
    }

    /// Adds the things that do not block: floor decals, wall things and ceiling things.
    pub(crate) fn decorate(&mut self, data: &GameData, room: &Room, rng: &mut fastrand::Rng) {
        for (placement, range) in [
            (Placement::FloorDecal, FLOOR_DECALS),
            (Placement::Wall, WALL_THINGS),
            (Placement::WallDecal, WALL_DECALS),
            (Placement::Ceiling, CEILING_THINGS),
        ] {
            let mut pool = select::pool(data, room, placement);
            rng.shuffle(&mut pool);
            // No repeats: two of the same painting look like a mistake.
            for thing in pool.into_iter().take(count(range, rng) as usize) {
                if !self.scatter(thing, rng) {
                    tracing::debug!(id = %thing.id, "no space");
                }
            }
        }
    }
}
