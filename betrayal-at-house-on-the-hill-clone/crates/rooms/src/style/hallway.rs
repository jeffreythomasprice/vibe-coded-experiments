//! Straight paths from the doors to the middle; the rest is filled.

use crate::{Cell, Grid, ROOM_SIZE, Side};

/// Two doors are always opposite each other.
pub(super) fn door_sides(count: u32, rng: &mut fastrand::Rng) -> Vec<Side> {
    if count <= 2 {
        if rng.bool() {
            vec![Side::North, Side::South]
        } else {
            vec![Side::East, Side::West]
        }
    } else {
        super::any_sides(count, rng)
    }
}

pub(super) fn carve(cells: &mut Grid<Cell>, doors: &[Side], width: u32) {
    let width = width.min(ROOM_SIZE - 2);
    let start = (ROOM_SIZE - width) / 2;
    let across = start..start + width;
    // Each arm reaches from its wall over the central square.
    let near = 1..across.end;
    let far = across.start..ROOM_SIZE - 1;
    for row in 1..ROOM_SIZE - 1 {
        for col in 1..ROOM_SIZE - 1 {
            let on_path = doors.iter().any(|side| {
                let (lane, along) = match side {
                    Side::North | Side::South => (col, row),
                    Side::East | Side::West => (row, col),
                };
                let reach = match side {
                    Side::North | Side::West => &near,
                    Side::South | Side::East => &far,
                };
                across.contains(&lane) && reach.contains(&along)
            });
            if !on_path {
                cells.set(col, row, Cell::Fill);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_doors_are_opposite() {
        let mut rng = fastrand::Rng::with_seed(1);
        for _ in 0..50 {
            let sides = door_sides(2, &mut rng);
            assert!(sides == [Side::North, Side::South] || sides == [Side::East, Side::West]);
        }
    }

    #[test]
    fn carves_a_straight_path() {
        let mut cells = Grid::filled(Cell::Floor);
        carve(&mut cells, &[Side::North, Side::South], 2);
        for (col, row, cell) in cells.iter() {
            let inside = (1..ROOM_SIZE - 1).contains(&col) && (1..ROOM_SIZE - 1).contains(&row);
            if inside {
                let on_path = (ROOM_SIZE / 2 - 1..=ROOM_SIZE / 2).contains(&col);
                assert_eq!(cell == Cell::Floor, on_path, "{col},{row}");
            }
        }
    }
}
