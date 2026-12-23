//! Dice shown tumbling and then at rest, for as long as their roll is being looked at.

use camera::Rect;
use glam::{Vec2, vec2};

use super::{DICE_LAYER, layout};
use crate::gfx::{Color, DrawList};

/// How long the dice tumble before showing what was rolled.
const TUMBLE: f32 = 0.5;

const EDGE: Color = [20, 20, 20, 255];
const IVORY: Color = [235, 228, 205, 255];
const PIP: Color = [30, 25, 25, 255];
const SIDE: f32 = 26.0;
const GAP: f32 = 6.0;
/// As many as fit across a card.
const PER_ROW: usize = 10;

/// The height of one row of dice, which the screen keeps room for.
pub(crate) const ROW_HEIGHT: f32 = SIDE;

#[derive(Debug, Clone)]
pub(crate) struct DiceRoll {
    faces: Vec<u8>,
    age: f32,
}

impl DiceRoll {
    pub fn new(faces: &[u8]) -> Self {
        Self {
            faces: faces.to_vec(),
            age: 0.0,
        }
    }

    /// How tall the rows of dice are altogether.
    pub fn height(&self) -> f32 {
        let rows = self.faces.len().div_ceil(PER_ROW);
        rows as f32 * (SIDE + GAP) - if rows > 0 { GAP } else { 0.0 }
    }

    pub fn update(&mut self, dt: f32) {
        self.age += dt;
    }

    pub fn tumbling(&self) -> bool {
        self.age < TUMBLE
    }

    /// Draws the dice in rows centered on `middle`, from `top` down.
    pub fn draw(&self, list: &mut DrawList, middle: f32, top: f32) {
        for (number, chunk) in self.faces.chunks(PER_ROW).enumerate() {
            let y = top + number as f32 * (SIDE + GAP);
            let boxes = layout::row(chunk.len(), Vec2::splat(SIDE), GAP, middle, y);
            for (column, (&face, die)) in chunk.iter().zip(boxes).enumerate() {
                let index = number * PER_ROW + column;
                let (shown, hop) = if self.tumbling() {
                    let frame = (self.age * 18.0) as usize;
                    let shown = ((frame + index * 2) % 3) as u8;
                    let hop = ((self.age * 30.0 + index as f32 * 2.0).sin() * 4.0).abs();
                    (shown, hop)
                } else {
                    (face, 0.0)
                };
                draw_die(list, die, shown, hop);
            }
        }
    }
}

fn draw_die(list: &mut DrawList, die: Rect, face: u8, hop: f32) {
    let at = (die.min - vec2(0.0, hop)).round();
    let size = Vec2::splat(SIDE);
    list.rect(at - 1.0, size + 2.0, EDGE, DICE_LAYER);
    list.rect(at, size, IVORY, DICE_LAYER);
    let pips: &[(f32, f32)] = match face {
        0 => &[],
        1 => &[(0.5, 0.5)],
        _ => &[(0.28, 0.28), (0.72, 0.72)],
    };
    for &(x, y) in pips {
        let pip = Vec2::splat(6.0);
        let center = at + size * vec2(x, y);
        list.rect((center - pip / 2.0).round(), pip, PIP, DICE_LAYER);
    }
}
