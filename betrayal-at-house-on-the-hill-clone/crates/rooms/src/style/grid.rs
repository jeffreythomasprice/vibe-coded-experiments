//! A motif repeated on a lattice, such as rows of graves or a table with its chairs.

use data::{GameData, MotifEntry, Room, Thing};

use crate::furnish::Canvas;
use crate::{GenError, ROOM_SIZE, select};

/// Floor cells left free around the lattice.
const MARGIN: u32 = 1;

/// The first cell and number of motifs of `length` along one axis, `pitch` apart and
/// centered.
fn axis(length: u32, pitch: u32) -> (u32, u32) {
    let usable = ROOM_SIZE - 2 - 2 * MARGIN;
    let Some(spare) = usable.checked_sub(length) else {
        return (0, 0);
    };
    let count = spare / pitch.max(1) + 1;
    let span = (count - 1) * pitch.max(1) + length;
    (1 + MARGIN + (usable - span) / 2, count)
}

pub(super) fn lattice(
    canvas: &mut Canvas,
    data: &GameData,
    room: &Room,
    pitch: [u32; 2],
    motif: &[MotifEntry],
    rng: &mut fastrand::Rng,
) -> Result<(), GenError> {
    let entries = motif
        .iter()
        .map(|entry| {
            let things = entry
                .things
                .iter()
                .map(|id| select::thing(data, room, id))
                .collect::<Result<Vec<&Thing>, _>>()?;
            Ok((entry.at, things))
        })
        .collect::<Result<Vec<_>, GenError>>()?;
    let extent = |i: usize| {
        entries
            .iter()
            .flat_map(|(at, things)| things.iter().map(move |t| at[i] + t.footprint[i]))
            .max()
            .unwrap_or(0)
    };
    let (left, cols) = axis(extent(0), pitch[0]);
    let (top, rows) = axis(extent(1), pitch[1]);
    for row in 0..rows {
        for col in 0..cols {
            let (x, y) = (left + col * pitch[0], top + row * pitch[1]);
            let group: Vec<(&Thing, u32, u32)> = entries
                .iter()
                .filter_map(|(at, things)| {
                    let &thing = rng.choice(things)?;
                    Some((thing, x + at[0], y + at[1]))
                })
                .collect();
            if !canvas.place_floor(&group) {
                tracing::debug!(room = %room.id, x, y, "motif skipped");
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn centers_the_lattice() {
        // Three single tiles, two apart, in the 6 cells inside the margin.
        assert_eq!(axis(1, 2), (2, 3));
        // One motif filling them.
        assert_eq!(axis(6, 4), (2, 1));
        assert_eq!(axis(7, 4).1, 0);
    }
}
