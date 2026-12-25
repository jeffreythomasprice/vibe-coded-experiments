use crate::ROOM_SIZE;

/// One value per room cell, addressed by column and row from the top left.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct Grid<T> {
    cells: Vec<T>,
}

impl<T: Copy> Grid<T> {
    pub(crate) fn filled(value: T) -> Self {
        Self {
            cells: vec![value; (ROOM_SIZE * ROOM_SIZE) as usize],
        }
    }

    /// `col` and `row` must be below [`ROOM_SIZE`].
    pub fn get(&self, col: u32, row: u32) -> T {
        self.cells[index(col, row)]
    }

    pub(crate) fn set(&mut self, col: u32, row: u32, value: T) {
        self.cells[index(col, row)] = value;
    }

    /// Every position with its value, row by row.
    pub fn iter(&self) -> impl Iterator<Item = (u32, u32, T)> {
        positions().zip(&self.cells).map(|((c, r), &v)| (c, r, v))
    }
}

fn index(col: u32, row: u32) -> usize {
    assert!(col < ROOM_SIZE && row < ROOM_SIZE, "outside the room");
    (row * ROOM_SIZE + col) as usize
}

fn positions() -> impl Iterator<Item = (u32, u32)> {
    (0..ROOM_SIZE).flat_map(|row| (0..ROOM_SIZE).map(move |col| (col, row)))
}

/// A side of the room; north is the top.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Side {
    North,
    East,
    South,
    West,
}

impl From<data::DoorSide> for Side {
    fn from(side: data::DoorSide) -> Self {
        match side {
            data::DoorSide::North => Self::North,
            data::DoorSide::East => Self::East,
            data::DoorSide::South => Self::South,
            data::DoorSide::West => Self::West,
        }
    }
}

impl Side {
    pub const ALL: [Self; 4] = [Self::North, Self::East, Self::South, Self::West];

    pub fn opposite(self) -> Self {
        self.turned(2)
    }

    /// This side after turning its room clockwise by quarter turns.
    pub fn turned(self, quarter_turns: u8) -> Self {
        Self::ALL[(self as usize + usize::from(quarter_turns % 4)) % 4]
    }

    /// The `(x, y)` step to the neighbour on this side, with y pointing down.
    pub fn offset(self) -> (i32, i32) {
        match self {
            Self::North => (0, -1),
            Self::East => (1, 0),
            Self::South => (0, 1),
            Self::West => (-1, 0),
        }
    }

    /// The `(col, row)` cells of the door in this side's wall.
    pub fn door_cells(self) -> [(u32, u32); 2] {
        self.middle(0, ROOM_SIZE - 1)
    }

    /// The floor cells right in front of the door.
    pub fn threshold_cells(self) -> [(u32, u32); 2] {
        self.middle(1, ROOM_SIZE - 2)
    }

    /// The two middle cells of the line near this side.
    fn middle(self, near: u32, far: u32) -> [(u32, u32); 2] {
        [ROOM_SIZE / 2 - 1, ROOM_SIZE / 2].map(|i| match self {
            Self::North => (i, near),
            Self::South => (i, far),
            Self::West => (near, i),
            Self::East => (far, i),
        })
    }
}
