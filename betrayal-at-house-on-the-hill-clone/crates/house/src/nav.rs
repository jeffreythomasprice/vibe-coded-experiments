//! Moving about the house a cell at a time.
//!
//! Cells are entered from their cardinal neighbours, across rooms through doors. A portal
//! cell (the top of a staircase, or the front door) can be walked onto but not stood on:
//! it sends whoever does straight on to its other end.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

use data::{Area, Placement};
use rooms::{Cell, PlacedThing, ROOM_SIZE, Side};

use crate::{Board, House, Link, PlacedRoom, Pos};

/// A cell of a placed room.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub struct Location {
    pub area: Area,
    pub pos: Pos,
    pub col: u32,
    pub row: u32,
}

impl Location {
    /// The cell one step to `side`, which may be in the next room over.
    fn neighbor(self, side: Side) -> Self {
        let size = ROOM_SIZE as i32;
        let (dx, dy) = side.offset();
        let x = self.pos.x * size + self.col as i32 + dx;
        let y = self.pos.y * size + self.row as i32 + dy;
        Self {
            area: self.area,
            pos: Pos {
                x: x.div_euclid(size),
                y: y.div_euclid(size),
            },
            col: x.rem_euclid(size) as u32,
            row: y.rem_euclid(size) as u32,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Portal {
    pub from: Location,
    pub to: Location,
}

/// One part of a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub enum Step {
    /// To a neighbouring cell.
    Walk(Location),
    /// At once, from the portal just walked onto.
    Teleport(Location),
}

impl Step {
    pub fn to(self) -> Location {
        match self {
            Self::Walk(to) | Self::Teleport(to) => to,
        }
    }
}

/// How a search got to a cell.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Reached {
    /// How many rooms were entered on the way.
    rooms: u32,
    steps: u32,
    /// The cell before and the step from it; `None` where the search began.
    via: Option<(Location, Step)>,
}

fn covers(thing: &PlacedThing, col: u32, row: u32) -> bool {
    let [width, height] = thing.footprint;
    (thing.col..thing.col + width).contains(&col) && (thing.row..thing.row + height).contains(&row)
}

/// The staircase over a cell, if one is.
fn stair_at(room: &PlacedRoom, at: Location) -> Option<&PlacedThing> {
    let mut things = room.plan.things.iter();
    things.find(|thing| thing.walkable && covers(thing, at.col, at.row))
}

fn is_bottom_row(thing: &PlacedThing, row: u32) -> bool {
    row + 1 == thing.row + thing.footprint[1]
}

/// The steps a search took to get to `to`, if it did.
fn steps_to(reached: &HashMap<Location, Reached>, to: Location) -> Option<Vec<Step>> {
    let mut steps = Vec::new();
    let mut at = to;
    while let Some((previous, step)) = reached.get(&at)?.via {
        steps.push(step);
        at = previous;
    }
    steps.reverse();
    Some(steps)
}

impl House {
    fn room_at(&self, at: Location) -> Option<(&Board, &PlacedRoom)> {
        let board = self.board(at.area)?;
        Some((board, board.room(at.pos)?))
    }

    /// Every portal in the house.
    pub fn portals(&self) -> Vec<Portal> {
        let mut portals = Vec::new();
        for link in self.links() {
            let (Some((from_area, from_pos)), Some((to_area, to_pos))) =
                (self.find(&link.from), self.find(&link.to))
            else {
                continue;
            };
            let stair = |area, pos| {
                let room = self.board(area)?.room(pos)?;
                room.plan
                    .things
                    .iter()
                    .find(|t| t.walkable && t.id == link.thing)
            };
            let Some(near) = stair(from_area, from_pos) else {
                continue;
            };
            let at = |area, pos, col, row| Location {
                area,
                pos,
                col,
                row,
            };
            let far = stair(to_area, to_pos).filter(|_| !link.one_way);
            match far {
                Some(far) => {
                    let landing = far.row + far.footprint[1] - 1;
                    let ways = near.footprint[0].min(far.footprint[0]);
                    for dx in 0..ways {
                        let up = at(from_area, from_pos, near.col + dx, near.row);
                        let down = at(to_area, to_pos, far.col + dx, landing);
                        portals.push(Portal { from: up, to: down });
                        // And back from the other end, to the foot of this one.
                        let back = at(to_area, to_pos, far.col + dx, far.row);
                        let foot = near.row + near.footprint[1] - 1;
                        let foot = at(from_area, from_pos, near.col + dx, foot);
                        portals.push(Portal {
                            from: back,
                            to: foot,
                        });
                    }
                }
                None => {
                    let Some((col, row)) = self.landing(to_area, to_pos) else {
                        continue;
                    };
                    for dx in 0..near.footprint[0] {
                        portals.push(Portal {
                            from: at(from_area, from_pos, near.col + dx, near.row),
                            to: at(to_area, to_pos, col, row),
                        });
                    }
                }
            }
        }
        portals
    }

    /// The cell a one-way stair puts you on in a room: the one nearest its middle that
    /// the room leaves free to stand on.
    fn landing(&self, area: Area, pos: Pos) -> Option<(u32, u32)> {
        let room = self.board(area)?.room(pos)?;
        let middle = (ROOM_SIZE as f32 - 1.0) / 2.0;
        let free = |col: u32, row: u32| {
            let at = Location {
                area,
                pos,
                col,
                row,
            };
            self.is_open(at)
                && !room
                    .plan
                    .things
                    .iter()
                    .any(|thing| thing.walkable && covers(thing, col, row))
        };
        let mut cells: Vec<(u32, u32)> = (0..ROOM_SIZE)
            .flat_map(|row| (0..ROOM_SIZE).map(move |col| (col, row)))
            .filter(|&(col, row)| free(col, row))
            .collect();
        let distance = |&(col, row): &(u32, u32)| {
            let (dx, dy) = (col as f32 - middle, row as f32 - middle);
            dx * dx + dy * dy
        };
        cells.sort_by(|a, b| distance(a).total_cmp(&distance(b)));
        cells.first().copied()
    }

    fn portal_map(&self) -> HashMap<Location, Location> {
        self.portals().iter().map(|p| (p.from, p.to)).collect()
    }

    /// Whether the room itself leaves this cell free to be on, portals aside.
    fn is_open(&self, at: Location) -> bool {
        let Some((board, room)) = self.room_at(at) else {
            return false;
        };
        match room.plan.cells.get(at.col, at.row) {
            Cell::Floor => !room.plan.things.iter().any(|thing| {
                thing.placement == Placement::Floor
                    && !thing.walkable
                    && covers(thing, at.col, at.row)
            }),
            Cell::Door => Side::ALL
                .into_iter()
                .find(|side| side.door_cells().contains(&(at.col, at.row)))
                .is_some_and(|side| {
                    matches!(board.link(at.pos, side), Link::Connects | Link::Open)
                }),
            Cell::Wall | Cell::Fill => false,
        }
    }

    /// Whether a mob can stop on this cell.
    pub fn is_standable(&self, at: Location) -> bool {
        self.stands(at, &self.portal_map())
    }

    fn stands(&self, at: Location, portals: &HashMap<Location, Location>) -> bool {
        let on_stair_top = self
            .room_at(at)
            .and_then(|(_, room)| stair_at(room, at))
            .is_some_and(|stair| !is_bottom_row(stair, at.row));
        !on_stair_top && !portals.contains_key(&at) && self.is_open(at)
    }

    /// Stairs are got on and off only by the floor below their bottom row.
    fn crosses_stair_edge_properly(&self, from: Location, side: Side) -> bool {
        let to = from.neighbor(side);
        let stair = |at| {
            self.room_at(at)
                .and_then(|(_, room)| stair_at(room, at))
                .map(|stair| (at.pos, stair))
        };
        match (stair(from), stair(to)) {
            (None, None) => true,
            (Some(a), Some(b)) => a == b,
            (None, Some((_, on))) => side == Side::North && is_bottom_row(on, to.row),
            (Some((_, on)), None) => side == Side::South && is_bottom_row(on, from.row),
        }
    }

    fn walk(
        &self,
        from: Location,
        side: Side,
        portals: &HashMap<Location, Location>,
    ) -> Option<Location> {
        let to = from.neighbor(side);
        let enterable = portals.contains_key(&to) || self.stands(to, portals);
        (enterable && self.crosses_stair_edge_properly(from, side)).then_some(to)
    }

    /// Whether a mob on `from` can walk straight to `to`.
    pub fn can_walk(&self, from: Location, to: Location) -> bool {
        let portals = self.portal_map();
        Side::ALL
            .into_iter()
            .any(|side| self.walk(from, side, &portals) == Some(to))
    }

    /// Every cell that can be got to from `from`, by way of as few rooms as can be, and
    /// then as few steps. Stops early at `goal`, and never leaves the room `within`, if
    /// one is given.
    pub(crate) fn search(
        &self,
        from: Location,
        goal: Option<Location>,
        within: Option<(Area, Pos)>,
        extra: &dyn Fn(Area, Pos) -> u32,
    ) -> HashMap<Location, Reached> {
        self.search_leaving(from, goal, within, extra, &|_, _| 0)
    }

    /// As [`Self::search`], where leaving some rooms costs `leave` more rooms as well.
    pub(crate) fn search_leaving(
        &self,
        from: Location,
        goal: Option<Location>,
        within: Option<(Area, Pos)>,
        extra: &dyn Fn(Area, Pos) -> u32,
        leave: &dyn Fn(Area, Pos) -> u32,
    ) -> HashMap<Location, Reached> {
        let portals = self.portal_map();
        let start = Reached {
            rooms: 0,
            steps: 0,
            via: None,
        };
        let mut reached = HashMap::from([(from, start)]);
        // Cheapest first, and among equals the first found.
        let mut queue = BinaryHeap::from([Reverse((0, 0, 0, from))]);
        let mut found = 0;
        while let Some(Reverse((rooms, steps, _, here))) = queue.pop() {
            if Some(here) == goal {
                break;
            }
            // A cheaper way here has turned up since this was queued.
            if reached
                .get(&here)
                .is_some_and(|best| (best.rooms, best.steps) < (rooms, steps))
            {
                continue;
            }
            let ways: Vec<Step> = match portals.get(&here) {
                // There is no standing on a portal, so the only way is through.
                Some(&to) => vec![Step::Teleport(to)],
                None => Side::ALL
                    .into_iter()
                    .filter_map(|side| self.walk(here, side, &portals))
                    .map(Step::Walk)
                    .collect(),
            };
            let inside = |step: &Step| {
                let to = step.to();
                within.is_none_or(|room| matches!(step, Step::Walk(_)) && (to.area, to.pos) == room)
            };
            for step in ways.into_iter().filter(inside) {
                let to = step.to();
                let entered = if (to.area, to.pos) == (here.area, here.pos) {
                    0
                } else {
                    1 + extra(to.area, to.pos) + leave(here.area, here.pos)
                };
                let cost = (rooms + entered, steps + 1);
                let better = reached
                    .get(&to)
                    .is_none_or(|best| cost < (best.rooms, best.steps));
                if better {
                    let via = Some((here, step));
                    reached.insert(
                        to,
                        Reached {
                            rooms: cost.0,
                            steps: cost.1,
                            via,
                        },
                    );
                    found += 1;
                    queue.push(Reverse((cost.0, cost.1, found, to)));
                }
            }
        }
        reached
    }

    /// The way from `from` to `to` through the fewest rooms, and then the fewest steps,
    /// or `None` if there is no way.
    pub fn path(&self, from: Location, to: Location) -> Option<Vec<Step>> {
        steps_to(&self.search(from, Some(to), None, &|_, _| 0), to)
    }

    /// The fewest rooms that have to be entered to get from `from` to each room that can
    /// be got to. Going through a portal enters a room.
    pub fn room_hops(&self, from: Location) -> HashMap<(Area, Pos), u32> {
        self.room_costs(from, |_, _| 0)
    }

    /// Like [`Self::room_hops`], where entering some rooms costs `extra` more.
    pub fn room_costs(
        &self,
        from: Location,
        extra: impl Fn(Area, Pos) -> u32,
    ) -> HashMap<(Area, Pos), u32> {
        self.room_costs_leaving(from, extra, |_, _| 0)
    }

    /// Like [`Self::room_costs`], where leaving some rooms costs `leave` extra as well, as
    /// it does when opponents are in them.
    pub fn room_costs_leaving(
        &self,
        from: Location,
        extra: impl Fn(Area, Pos) -> u32,
        leave: impl Fn(Area, Pos) -> u32,
    ) -> HashMap<(Area, Pos), u32> {
        let mut hops = HashMap::new();
        for (at, reached) in self.search_leaving(from, None, None, &extra, &leave) {
            hops.entry((at.area, at.pos))
                .and_modify(|fewest: &mut u32| *fewest = (*fewest).min(reached.rooms))
                .or_insert(reached.rooms);
        }
        hops
    }

    /// Like [`Self::path`], by a way that stays in the room `from` is in.
    pub fn room_path(&self, from: Location, to: Location) -> Option<Vec<Step>> {
        steps_to(
            &self.search(from, Some(to), Some((from.area, from.pos)), &|_, _| 0),
            to,
        )
    }

    /// The fewest steps to each cell of the room `from` is in that can be got to
    /// without leaving it.
    pub fn room_distances(&self, from: Location) -> HashMap<Location, u32> {
        let reached = self.search(from, None, Some((from.area, from.pos)), &|_, _| 0);
        reached
            .keys()
            .filter_map(|&to| Some((to, steps_to(&reached, to)?.len() as u32)))
            .collect()
    }

    /// Whether this cell is part of a doorway.
    pub fn is_door(&self, at: Location) -> bool {
        self.room_at(at)
            .is_some_and(|(_, room)| room.plan.cells.get(at.col, at.row) == Cell::Door)
    }

    /// The cell of the doorway on `side` of a room that can be stood on, if any.
    pub fn doorway(&self, area: Area, pos: Pos, side: Side) -> Option<Location> {
        side.door_cells()
            .into_iter()
            .map(|(col, row)| Location {
                area,
                pos,
                col,
                row,
            })
            .find(|&at| self.is_standable(at))
    }

    /// The cells of a room that can be stood on, row by row.
    pub fn standable_cells(&self, area: Area, pos: Pos) -> impl Iterator<Item = Location> + '_ {
        let portals = self.portal_map();
        (0..ROOM_SIZE)
            .flat_map(move |row| {
                (0..ROOM_SIZE).map(move |col| Location {
                    area,
                    pos,
                    col,
                    row,
                })
            })
            .filter(move |&at| self.stands(at, &portals))
    }

    /// The standable cell of a room closest to the point `(col, row)`, in cells from its
    /// top left.
    pub fn nearest_standable(
        &self,
        area: Area,
        pos: Pos,
        (col, row): (f32, f32),
    ) -> Option<Location> {
        let distance = |at: &Location| {
            let (dx, dy) = (at.col as f32 + 0.5 - col, at.row as f32 + 0.5 - row);
            dx * dx + dy * dy
        };
        self.standable_cells(area, pos)
            .min_by(|a, b| distance(a).total_cmp(&distance(b)))
    }
}
