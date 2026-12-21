//! Keeping every walkable cell reachable.

use crate::{Cell, Grid, ROOM_SIZE};

/// Whether all walkable cells without something `blocked` on them connect to each other.
pub fn is_connected(cells: &Grid<Cell>, blocked: &Grid<bool>) -> bool {
    let open = |col: u32, row: u32| cells.get(col, row).is_walkable() && !blocked.get(col, row);
    let total = cells.iter().filter(|&(c, r, _)| open(c, r)).count();
    let Some((col, row, _)) = cells.iter().find(|&(c, r, _)| open(c, r)) else {
        return true;
    };
    let mut seen = Grid::filled(false);
    seen.set(col, row, true);
    let mut stack = vec![(col, row)];
    let mut reached = 1;
    while let Some((col, row)) = stack.pop() {
        let neighbors = [
            (col.wrapping_sub(1), row),
            (col + 1, row),
            (col, row.wrapping_sub(1)),
            (col, row + 1),
        ];
        for (c, r) in neighbors {
            if c < ROOM_SIZE && r < ROOM_SIZE && open(c, r) && !seen.get(c, r) {
                seen.set(c, r, true);
                stack.push((c, r));
                reached += 1;
            }
        }
    }
    reached == total
}

/// Blocks the cells of `targets` unless that would cut some walkable cell off. They must
/// all be unblocked floor.
pub(crate) fn try_block(
    cells: &Grid<Cell>,
    blocked: &mut Grid<bool>,
    targets: &[(u32, u32)],
) -> bool {
    let free = |&(c, r): &(u32, u32)| cells.get(c, r) == Cell::Floor && !blocked.get(c, r);
    if !targets.iter().all(free) {
        return false;
    }
    for &(c, r) in targets {
        blocked.set(c, r, true);
    }
    let connected = is_connected(cells, blocked);
    if !connected {
        for &(c, r) in targets {
            blocked.set(c, r, false);
        }
    }
    connected
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_to_cut_the_floor_in_two() {
        let mut cells = Grid::filled(Cell::Fill);
        for col in 1..5 {
            cells.set(col, 1, Cell::Floor);
        }
        let mut blocked = Grid::filled(false);
        assert!(!try_block(&cells, &mut blocked, &[(2, 1)]));
        assert!(!blocked.get(2, 1));
        assert!(try_block(&cells, &mut blocked, &[(4, 1)]));
        assert!(blocked.get(4, 1));
        // Already taken, and not floor.
        assert!(!try_block(&cells, &mut blocked, &[(4, 1)]));
        assert!(!try_block(&cells, &mut blocked, &[(5, 1)]));
    }
}
