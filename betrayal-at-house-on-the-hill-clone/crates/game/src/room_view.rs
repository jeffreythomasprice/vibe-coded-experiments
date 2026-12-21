//! Drawing a generated room.

use std::f32::consts::{FRAC_PI_2, PI};

use data::{Fill, Placement};
use glam::{Vec2, vec2};
use rooms::{Cell, ROOM_SIZE, RoomPlan, Side};

use crate::gfx::{Color, DrawList, Sprite, SpriteId, SpriteTable, TILE, WHITE};

const GROUND_LAYER: i32 = 0;
const DECAL_LAYER: i32 = 1;
const WALL_LAYER: i32 = 2;
const HUNG_LAYER: i32 = 3;
/// Floor things add their row to this, so nearer ones overlap farther ones.
pub(crate) const THING_LAYER: i32 = 10;
const CEILING_LAYER: i32 = THING_LAYER + ROOM_SIZE as i32;
/// Over everything in a room, for what must show through it.
pub(crate) const XRAY_LAYER: i32 = CEILING_LAYER + 1;
/// How much of a box a thing has to be over to count as hiding it.
const HIDING: f32 = 0.25;

// Dimmed, so the things stand out.
const FLOOR_TINT: Color = [160, 160, 160, 255];
/// The top of an inner wall, which shows no face.
const WALL_TOP_TINT: Color = [70, 70, 70, 255];

/// Turns something drawn for the north wall so that its foot is toward the room.
fn wall_rotation(side: Side) -> f32 {
    match side {
        Side::North => 0.0,
        Side::East => FRAC_PI_2,
        Side::South => PI,
        Side::West => -FRAC_PI_2,
    }
}

/// A room with its sprites looked up.
pub(crate) struct RoomView {
    plan: RoomPlan,
    floor: SpriteId,
    wall: SpriteId,
    fill: Option<SpriteId>,
    /// In the order of `plan.things`.
    things: Vec<SpriteId>,
}

/// A whole tile, turned by `rotation` around its middle.
fn tile(id: SpriteId, at: Vec2, rotation: f32, tint: Color, layer: i32) -> Sprite {
    let mut sprite = Sprite::new(id, at + Vec2::splat(TILE / 2.0));
    sprite.origin = Vec2::splat(0.5);
    sprite.rotation = rotation;
    sprite.tint = tint;
    sprite.layer = layer;
    sprite
}

impl RoomView {
    pub(crate) fn new(plan: RoomPlan, table: &mut SpriteTable) -> Self {
        let mut texture = |id: &str| table.resolve(&format!("textures/{id}"));
        let floor = texture(&plan.floor);
        let wall = texture(&plan.wall);
        let fill = plan.fill.as_ref().and_then(Fill::texture).map(&mut texture);
        let things = plan
            .things
            .iter()
            .map(|thing| table.resolve(&format!("things/{}", thing.id)))
            .collect();
        Self {
            plan,
            floor,
            wall,
            fill,
            things,
        }
    }

    /// Whether the outer wall at this cell backs onto an inner wall, not onto the room.
    fn is_buried(&self, col: u32, row: u32) -> bool {
        let inward = |i: u32| i.clamp(1, ROOM_SIZE - 2);
        self.fill.is_none() && self.plan.cells.get(inward(col), inward(row)) == Cell::Fill
    }

    fn draw_cell(&self, list: &mut DrawList, origin: Vec2, col: u32, row: u32, cell: Cell) {
        let at = origin + vec2(col as f32, row as f32) * TILE;
        let last = ROOM_SIZE - 1;
        match cell {
            Cell::Floor => list.sprite(tile(self.floor, at, 0.0, FLOOR_TINT, GROUND_LAYER)),
            Cell::Door => list.sprite(tile(self.floor, at, 0.0, FLOOR_TINT, GROUND_LAYER)),
            Cell::Fill => match self.fill {
                Some(id) => list.sprite(tile(id, at, 0.0, FLOOR_TINT, GROUND_LAYER)),
                // An inner wall shows its face where there is room in front of it.
                None => {
                    let faces_floor = self.plan.cells.get(col, row + 1) == Cell::Floor;
                    let tint = if faces_floor { WHITE } else { WALL_TOP_TINT };
                    list.sprite(tile(self.wall, at, 0.0, tint, WALL_LAYER));
                }
            },
            Cell::Wall => {
                let rotation = match (col, row) {
                    (c, r) if (c == 0 || c == last) && (r == 0 || r == last) => 0.0,
                    (_, 0) => wall_rotation(Side::North),
                    (0, _) => wall_rotation(Side::West),
                    (c, _) if c == last => wall_rotation(Side::East),
                    _ => wall_rotation(Side::South),
                };
                let tint = if self.is_buried(col, row) {
                    WALL_TOP_TINT
                } else {
                    WHITE
                };
                list.sprite(tile(self.wall, at, rotation, tint, WALL_LAYER));
            }
        }
    }

    /// `origin` is the room's top left. The doors on the `blocked` sides are drawn as
    /// wall, boarded up with `boards`.
    pub(crate) fn draw(
        &self,
        list: &mut DrawList,
        origin: Vec2,
        blocked: &[Side],
        boards: SpriteId,
    ) {
        let shut: Vec<(u32, u32)> = blocked.iter().flat_map(|side| side.door_cells()).collect();
        for (col, row, cell) in self.plan.cells.iter() {
            let cell = if shut.contains(&(col, row)) {
                Cell::Wall
            } else {
                cell
            };
            self.draw_cell(list, origin, col, row, cell);
        }
        for &side in blocked {
            let [a, b] = side
                .door_cells()
                .map(|(col, row)| vec2(col as f32, row as f32));
            let middle = origin + ((a + b) / 2.0 + Vec2::splat(0.5)) * TILE;
            let mut sprite = Sprite::new(boards, middle);
            sprite.origin = Vec2::splat(0.5);
            sprite.rotation = wall_rotation(side);
            sprite.layer = HUNG_LAYER;
            list.sprite(sprite);
        }
        for (_, sprite) in self.thing_sprites(origin) {
            list.sprite(sprite);
        }
    }

    /// Whether something drawn over `layer` in this room hides a fair part of the box
    /// from `min` to `max`.
    pub(crate) fn covers(
        &self,
        list: &DrawList,
        origin: Vec2,
        min: Vec2,
        max: Vec2,
        layer: i32,
    ) -> bool {
        let area = (max - min).element_product();
        self.thing_sprites(origin)
            .filter(|&(placement, sprite)| match placement {
                Placement::Floor => sprite.layer > layer,
                Placement::Ceiling => true,
                Placement::FloorDecal | Placement::Wall | Placement::WallDecal => false,
            })
            .filter_map(|(_, sprite)| Some((sprite, list.sprite_size(sprite.id)?)))
            .any(|(sprite, size)| {
                let top_left = sprite.pos - sprite.origin * size;
                let overlap = (max.min(top_left + size) - min.max(top_left)).max(Vec2::ZERO);
                overlap.element_product() >= HIDING * area
            })
    }

    /// The things of the room at `origin`, placed.
    fn thing_sprites(&self, origin: Vec2) -> impl Iterator<Item = (Placement, Sprite)> {
        self.plan
            .things
            .iter()
            .zip(&self.things)
            .map(move |(thing, &id)| {
                let [width, height] = thing.footprint.map(|side| side as f32);
                let top_left = origin + vec2(thing.col as f32, thing.row as f32) * TILE;
                let bottom = top_left + vec2(width / 2.0, height) * TILE;
                // The sprite can be larger than the footprint, so anchor it by one edge.
                let (pos, anchor, layer) = match thing.placement {
                    Placement::Floor => {
                        let row = (thing.row + thing.footprint[1]) as i32 - 1;
                        (bottom, vec2(0.5, 1.0), THING_LAYER + row)
                    }
                    Placement::FloorDecal => (top_left, Vec2::ZERO, DECAL_LAYER),
                    Placement::Wall | Placement::WallDecal => (
                        top_left + vec2(width / 2.0 * TILE, 0.0),
                        vec2(0.5, 0.0),
                        HUNG_LAYER,
                    ),
                    Placement::Ceiling => (bottom, vec2(0.5, 1.0), CEILING_LAYER),
                };
                let mut sprite = Sprite::new(id, pos);
                sprite.origin = anchor;
                sprite.layer = layer;
                (thing.placement, sprite)
            })
    }
}

#[cfg(test)]
mod tests {
    use rooms::Grid;

    use super::*;
    use crate::gfx::test_bundle;

    #[test]
    fn draws_every_cell_and_thing() -> Result<(), Box<dyn std::error::Error>> {
        let data: data::GameData = include_str!("../../../data.toml").parse()?;
        let plan = rooms::generate(&data, "foyer", &mut fastrand::Rng::with_seed(1))?;
        let expected = (ROOM_SIZE * ROOM_SIZE) as usize + plan.things.len();
        let cells: &Grid<Cell> = &plan.cells;
        assert!(cells.iter().any(|(_, _, c)| c == Cell::Door));

        let doors = plan.doors.clone();
        let mut table = SpriteTable::default();
        // Unknown names draw as `missing`, so these two are all that is needed.
        table.install(&test_bundle(&["white", "missing"]));
        let view = RoomView::new(plan, &mut table);
        let boards = table.resolve("things/blocked_door");
        let mut list = DrawList::new(&table);
        view.draw(&mut list, Vec2::ZERO, &[], boards);
        assert_eq!(list.finish().len(), expected);

        // Each blocked door adds the boards, and its two cells are still drawn once.
        let mut list = DrawList::new(&table);
        view.draw(&mut list, Vec2::ZERO, &doors, boards);
        assert_eq!(list.finish().len(), expected + doors.len());
        Ok(())
    }

    #[test]
    fn things_hide_what_is_behind_them() -> Result<(), Box<dyn std::error::Error>> {
        let data: data::GameData = include_str!("../../../data.toml").parse()?;
        let mut table = SpriteTable::default();
        // Every thing draws as `missing`, a tile or so in size.
        table.install(&test_bundle(&["white", "missing"]));
        let plan = rooms::generate(&data, "foyer", &mut fastrand::Rng::with_seed(1))?;
        let view = RoomView::new(plan, &mut table);
        let list = DrawList::new(&table);
        let (_, thing) = view
            .thing_sprites(Vec2::ZERO)
            .find(|&(placement, _)| placement == Placement::Floor)
            .ok_or("no floor thing")?;
        let size = list.sprite_size(thing.id).ok_or("not loaded")?;
        let min = thing.pos - thing.origin * size;
        let max = min + size;

        assert!(view.covers(&list, Vec2::ZERO, min, max, thing.layer - 1));
        // Level with it or in front of it, nothing is hidden by it.
        assert!(!view.covers(&list, Vec2::ZERO, min, max, XRAY_LAYER));
        let away = Vec2::splat(TILE * ROOM_SIZE as f32 * 2.0);
        assert!(!view.covers(&list, Vec2::ZERO, min + away, max + away, 0));
        Ok(())
    }
}
