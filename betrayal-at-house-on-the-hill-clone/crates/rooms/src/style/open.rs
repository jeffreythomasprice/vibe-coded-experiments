//! The signature thing, then others scattered wherever they fit.

use data::{GameData, Placement, Room, Thing};

use crate::furnish::Canvas;
use crate::select;

/// Returns whether the signature was placed.
pub(super) fn furnish(
    canvas: &mut Canvas,
    data: &GameData,
    room: &Room,
    signature: &Thing,
    things: [u32; 2],
    rng: &mut fastrand::Rng,
) -> bool {
    if !canvas.scatter(signature, rng) {
        return false;
    }
    let pool = select::pool(data, room, Placement::Floor);
    canvas.loose(&pool, things, rng);
    true
}
