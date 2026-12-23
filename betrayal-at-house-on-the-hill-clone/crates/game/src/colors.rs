//! The colors that mark characters. A pair of characters shares one, so when both play,
//! each gets a shade of it.

use data::{CharacterColor, GameData};

use crate::gfx::Color;

/// How far toward white or black the two of a pair are moved.
const SHADE: f32 = 0.25;

/// What marks a character of this color: their minimap dot, portrait edge and outline.
pub(crate) fn base(color: CharacterColor) -> Color {
    match color {
        CharacterColor::Orange => [255, 140, 0, 255],
        CharacterColor::Blue => [70, 130, 255, 255],
        CharacterColor::Green => [110, 240, 80, 255],
        CharacterColor::White => [255, 255, 255, 255],
        CharacterColor::Red => [255, 70, 70, 255],
        CharacterColor::Purple => [170, 120, 255, 255],
    }
}

fn mix(color: Color, toward: u8, amount: f32) -> Color {
    let [r, g, b, a] = color;
    let step = |c: u8| (f32::from(c) + (f32::from(toward) - f32::from(c)) * amount).round() as u8;
    [step(r), step(g), step(b), a]
}

/// `color` moved toward white by `amount` (0 to 1).
pub(crate) fn lighten(color: Color, amount: f32) -> Color {
    mix(color, 255, amount)
}

/// `color` moved toward black by `amount` (0 to 1).
pub(crate) fn darken(color: Color, amount: f32) -> Color {
    mix(color, 0, amount)
}

/// The color of the character at `index` in the data, given the place of their pair if
/// the pair is playing too: the earlier of the two is lighter, the later darker.
pub(crate) fn shaded(color: Color, index: usize, partner: Option<usize>) -> Color {
    match partner {
        Some(other) if index < other => lighten(color, SHADE),
        Some(_) => darken(color, SHADE),
        None => color,
    }
}

/// The color of each of `chosen` (places in the data's characters), in that order.
pub(crate) fn party_colors(data: &GameData, chosen: &[usize]) -> Vec<Color> {
    chosen
        .iter()
        .map(|&index| {
            let Some(character) = data.characters.get(index) else {
                return base(CharacterColor::White);
            };
            let partner = data
                .characters
                .iter()
                .position(|other| other.id == character.pair)
                .filter(|other| chosen.contains(other));
            shaded(base(character.color), index, partner)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn data() -> Result<GameData, data::ParseError> {
        include_str!("../../../data.toml").parse()
    }

    fn partner(data: &GameData, index: usize) -> Option<usize> {
        let pair = &data.characters.get(index)?.pair;
        data.characters.iter().position(|c| &c.id == pair)
    }

    #[test]
    fn alone_a_character_has_the_plain_color() -> TestResult {
        let data = data()?;
        let other = partner(&data, 0).ok_or("no partner")?;
        let third = (0..data.characters.len())
            .find(|&i| i != 0 && i != other)
            .ok_or("no third")?;
        let colors = party_colors(&data, &[0, third]);
        assert_eq!(colors[0], base(data.characters[0].color));
        assert_eq!(colors[1], base(data.characters[third].color));
        Ok(())
    }

    #[test]
    fn a_pair_is_told_apart_by_shade() -> TestResult {
        let data = data()?;
        let other = partner(&data, 0).ok_or("no partner")?;
        let plain = base(data.characters[0].color);
        let both = party_colors(&data, &[0, other]);
        let reversed = party_colors(&data, &[other, 0]);
        assert_ne!(both[0], both[1]);
        assert_ne!(both[0], plain);
        assert_ne!(both[1], plain);
        // Who is first in the party does not matter.
        assert_eq!(both[0], reversed[1]);
        assert_eq!(both[1], reversed[0]);
        Ok(())
    }

    #[test]
    fn shading_keeps_alpha() {
        assert_eq!(lighten([0, 0, 0, 90], 1.0), [255, 255, 255, 90]);
        assert_eq!(darken([200, 100, 50, 90], 1.0), [0, 0, 0, 90]);
    }
}
