//! Where to put the big arrow that points at a character: turned to whatever angle keeps
//! the most of its body off the rooms. Pure geometry, in UI units.

use camera::Rect;
use glam::{Vec2, vec2};

/// How many directions are tried.
const DIRECTIONS: usize = 72;
/// Points tested along the shaft.
const ALONG: usize = 16;
/// How far the arrow stays from the screen's edge.
const MARGIN: f32 = 6.0;
/// How far from the shaft's line the points across it are.
const HALF_WIDTH: f32 = 5.0;
/// The cost of each radian away from straight up, which settles ties the same way each time.
const TILT: f32 = 0.01;
/// The cost of a point that is off the screen, which is far more than any room's.
const OFF_SCREEN: f32 = 100.0;

/// An arrow: the point it touches and the end of its tail.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Arrow {
    pub(crate) tip: Vec2,
    pub(crate) tail: Vec2,
}

fn inside(rect: Rect, at: Vec2) -> bool {
    at.cmpge(rect.min).all() && at.cmplt(rect.max).all()
}

/// What an arrow from `tip` to `tail` costs: the points of its body over a blocker, and
/// the ones off the screen.
fn cost(tip: Vec2, tail: Vec2, screen: Rect, blockers: &[Rect]) -> f32 {
    let along = (tail - tip).normalize_or_zero();
    let across = vec2(-along.y, along.x) * HALF_WIDTH;
    let shown = Rect {
        min: screen.min + Vec2::splat(MARGIN),
        max: screen.max - Vec2::splat(MARGIN),
    };
    let mut total = 0.0;
    for step in 0..=ALONG {
        let middle = tip.lerp(tail, step as f32 / ALONG as f32);
        for point in [middle - across, middle, middle + across] {
            if !inside(shown, point) {
                total += OFF_SCREEN;
            } else if blockers.iter().any(|&blocker| inside(blocker, point)) {
                total += 1.0;
            }
        }
    }
    total
}

/// An arrow that points at `target`, its tip `gap` away from it and its tail `length`
/// further. `screen` is what can be seen and `blockers` the places the body should keep
/// off. A target off the screen is pointed at from its edge.
pub(crate) fn place(target: Vec2, gap: f32, length: f32, screen: Rect, blockers: &[Rect]) -> Arrow {
    let shown = Rect {
        min: screen.min + Vec2::splat(MARGIN),
        max: screen.max - Vec2::splat(MARGIN),
    };
    if !inside(shown, target) {
        let middle = (screen.min + screen.max) / 2.0;
        let toward = (target - middle).normalize_or_zero();
        let toward = if toward == Vec2::ZERO {
            Vec2::Y
        } else {
            toward
        };
        // The edge is where the line from the middle leaves the shrunk screen.
        let half = (shown.max - shown.min) / 2.0;
        let scale = (half.x / toward.x.abs().max(f32::EPSILON))
            .min(half.y / toward.y.abs().max(f32::EPSILON));
        let tip = middle + toward * scale;
        return Arrow {
            tip,
            tail: tip - toward * length,
        };
    }
    let mut best: Option<(f32, Arrow)> = None;
    for step in 0..DIRECTIONS {
        // Starting straight up (the tail above the tip, pointing down) and going round.
        let angle = std::f32::consts::TAU * step as f32 / DIRECTIONS as f32;
        // The direction from the target to the tail.
        let away = vec2(angle.sin(), -angle.cos());
        let tip = target + away * gap;
        let arrow = Arrow {
            tip,
            tail: tip + away * length,
        };
        let tilt = angle.min(std::f32::consts::TAU - angle);
        let score = cost(arrow.tip, arrow.tail, screen, blockers) + tilt * TILT;
        if best.is_none_or(|(least, _)| score < least) {
            best = Some((score, arrow));
        }
    }
    best.map_or(
        Arrow {
            tip: target,
            tail: target,
        },
        |(_, arrow)| arrow,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect {
        min: Vec2::ZERO,
        max: vec2(800.0, 600.0),
    };

    fn rect(min: Vec2, max: Vec2) -> Rect {
        Rect { min, max }
    }

    #[test]
    fn with_nothing_in_the_way_it_hangs_straight_down_from_above() {
        let target = vec2(400.0, 300.0);
        let arrow = place(target, 20.0, 90.0, SCREEN, &[]);
        assert!((arrow.tip - vec2(400.0, 280.0)).length() < 0.01);
        assert!((arrow.tail - vec2(400.0, 190.0)).length() < 0.01);
    }

    #[test]
    fn it_keeps_off_a_room_above_the_target() {
        let target = vec2(400.0, 300.0);
        // Everything above the target is a room.
        let room = rect(vec2(0.0, 0.0), vec2(800.0, 295.0));
        let arrow = place(target, 20.0, 90.0, SCREEN, &[room]);
        assert!(cost(arrow.tip, arrow.tail, SCREEN, &[room]) < 1.0);
        assert!(arrow.tail.y > 295.0);
    }

    #[test]
    fn it_finds_the_one_gap_left() {
        let target = vec2(400.0, 300.0);
        // Rooms all around, except to the right.
        let blockers = [
            rect(vec2(0.0, 0.0), vec2(800.0, 280.0)),
            rect(vec2(0.0, 320.0), vec2(800.0, 600.0)),
            rect(vec2(0.0, 280.0), vec2(380.0, 320.0)),
        ];
        let arrow = place(target, 10.0, 90.0, SCREEN, &blockers);
        assert!(arrow.tail.x > target.x + 50.0);
        assert!((arrow.tail.y - target.y).abs() < 15.0);
    }

    #[test]
    fn a_target_off_the_screen_is_pointed_at_from_its_edge() {
        let arrow = place(vec2(1500.0, 300.0), 20.0, 90.0, SCREEN, &[]);
        assert!((arrow.tip.x - (SCREEN.max.x - MARGIN)).abs() < 0.01);
        assert!(arrow.tail.x < arrow.tip.x);
        assert!(inside(SCREEN, arrow.tail));
    }

    #[test]
    fn the_same_inputs_give_the_same_arrow() {
        let blockers = [rect(vec2(300.0, 100.0), vec2(500.0, 290.0))];
        let first = place(vec2(400.0, 300.0), 20.0, 90.0, SCREEN, &blockers);
        let second = place(vec2(400.0, 300.0), 20.0, 90.0, SCREEN, &blockers);
        assert_eq!(first, second);
    }
}
