//! Where the boards sit in the world: in a row, one room apart, with their rows level.
//!
//! Each board has a ring of one empty position around its rooms, where new rooms can go.

use camera::Rect;
use data::Area;
use glam::{Vec2, vec2};
use house::{Board, House, Pos};
use rooms::ROOM_SIZE;

use crate::gfx::TILE;

/// The side of a room in world pixels.
pub(crate) const ROOM: f32 = ROOM_SIZE as f32 * TILE;
const GAP: f32 = ROOM;
/// Room above the boards for their labels.
const LABEL: f32 = ROOM / 2.0;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Column {
    pub area: Area,
    /// The world x of position 0.
    pub zero: f32,
    /// The world extent of the board and its ring.
    pub left: f32,
    pub right: f32,
}

impl Column {
    /// The top left of the room at `pos`.
    pub fn origin(&self, pos: Pos) -> Vec2 {
        vec2(self.zero + pos.x as f32 * ROOM, pos.y as f32 * ROOM)
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Layout {
    pub columns: Vec<Column>,
    /// The world y of the top of the highest ring.
    pub top: f32,
    bottom: f32,
}

impl Layout {
    pub fn new(house: &House) -> Self {
        let mut columns = Vec::new();
        let (mut left, mut top, mut bottom) = (0.0, 0.0f32, ROOM);
        for board in house.boards().iter().map(Board::bounds).zip(house.boards()) {
            let ((min, max), board) = board;
            let width = (max.x - min.x + 3) as f32 * ROOM;
            columns.push(Column {
                area: board.area(),
                zero: left - (min.x - 1) as f32 * ROOM,
                left,
                right: left + width,
            });
            left += width + GAP;
            top = top.min((min.y - 1) as f32 * ROOM);
            bottom = bottom.max((max.y + 2) as f32 * ROOM);
        }
        Self {
            columns,
            top,
            bottom,
        }
    }

    /// Everything there is to look at.
    pub fn content(&self) -> Rect {
        let right = self.columns.last().map_or(ROOM, |column| column.right);
        // Padded, so that the bars over the window's edges need not cover anything.
        let pad = Vec2::splat(ROOM / 2.0);
        Rect {
            min: vec2(0.0, self.top - LABEL) - pad,
            max: vec2(right, self.bottom) + pad,
        }
    }

    pub fn column(&self, area: Area) -> Option<&Column> {
        self.columns.iter().find(|column| column.area == area)
    }

    /// The board position under a world point.
    pub fn pick(&self, world: Vec2) -> Option<(Area, Pos)> {
        let column = self
            .columns
            .iter()
            .find(|column| (column.left..column.right).contains(&world.x))?;
        let pos = Pos {
            x: ((world.x - column.zero) / ROOM).floor() as i32,
            y: (world.y / ROOM).floor() as i32,
        };
        Some((column.area, pos))
    }
}
