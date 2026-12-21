//! Paths one tile wide, winding between walls of fill.

use crate::{Cell, Grid, ROOM_SIZE, Side};

const INTERIOR: u32 = ROOM_SIZE - 2;

/// The interior columns (and rows) the paths run along: every other one from each edge,
/// so that the maze is symmetric and reaches all four walls.
fn lanes() -> Vec<u32> {
    let near = (0..INTERIOR / 2).step_by(2);
    let mut lanes: Vec<u32> = near.clone().chain(near.map(|i| INTERIOR - 1 - i)).collect();
    lanes.sort_unstable();
    lanes.iter().map(|lane| lane + 1).collect()
}

/// A wall between two neighboring crossings of the lanes, which are indices into them.
type Link = ((usize, usize), (usize, usize));

/// Fills the cells between the two ends of `link`.
fn open(cells: &mut Grid<Cell>, lanes: &[u32], (a, b): Link) {
    for col in lanes[a.0.min(b.0)]..=lanes[a.0.max(b.0)] {
        for row in lanes[a.1.min(b.1)]..=lanes[a.1.max(b.1)] {
            cells.set(col, row, Cell::Floor);
        }
    }
}

fn neighbors((x, y): (usize, usize), count: usize) -> impl Iterator<Item = (usize, usize)> {
    [
        (x.checked_sub(1), Some(y)),
        (Some(x + 1), Some(y)),
        (Some(x), y.checked_sub(1)),
        (Some(x), Some(y + 1)),
    ]
    .into_iter()
    .filter_map(|(x, y)| Some((x?, y?)))
    .filter(move |&(x, y)| x < count && y < count)
}

pub(super) fn carve(cells: &mut Grid<Cell>, doors: &[Side], loops: u32, rng: &mut fastrand::Rng) {
    for row in 1..ROOM_SIZE - 1 {
        for col in 1..ROOM_SIZE - 1 {
            cells.set(col, row, Cell::Fill);
        }
    }
    let lanes = lanes();
    let count = lanes.len();

    // A random depth-first walk reaches every crossing.
    let mut seen = vec![false; count * count];
    let mut links: Vec<Link> = Vec::new();
    let start = (rng.usize(..count), rng.usize(..count));
    seen[start.1 * count + start.0] = true;
    open(cells, &lanes, (start, start));
    let mut stack = vec![start];
    while let Some(&here) = stack.last() {
        let unseen: Vec<_> = neighbors(here, count)
            .filter(|&(x, y)| !seen[y * count + x])
            .collect();
        match rng.choice(&unseen) {
            Some(&next) => {
                seen[next.1 * count + next.0] = true;
                open(cells, &lanes, (here, next));
                links.push((here, next));
                stack.push(next);
            }
            None => {
                stack.pop();
            }
        }
    }

    let mut closed: Vec<Link> = (0..count)
        .flat_map(|y| (0..count).map(move |x| (x, y)))
        .flat_map(|a| {
            neighbors(a, count)
                .filter(move |&b| b > a)
                .map(move |b| (a, b))
        })
        .filter(|&(a, b)| !links.contains(&(a, b)) && !links.contains(&(b, a)))
        .collect();
    rng.shuffle(&mut closed);
    for link in closed.into_iter().take(loops as usize) {
        open(cells, &lanes, link);
    }

    // Doorways are on an outer lane; open their two cells into it.
    for (col, row) in doors.iter().flat_map(|side| side.threshold_cells()) {
        cells.set(col, row, Cell::Floor);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::is_connected;

    #[test]
    fn every_path_connects() {
        for seed in 0..200 {
            let mut cells = Grid::filled(Cell::Wall);
            carve(
                &mut cells,
                &Side::ALL,
                0,
                &mut fastrand::Rng::with_seed(seed),
            );
            assert!(is_connected(&cells, &Grid::filled(false)), "seed {seed}");
            assert!(cells.iter().any(|(_, _, cell)| cell == Cell::Fill));
        }
    }
}
