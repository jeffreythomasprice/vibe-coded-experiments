//! A game saved whole and read back is the same game, whichever haunt is in play, and goes
//! on the same way.

mod common;

use std::sync::Arc;

use common::{Table, TestResult, table};
use data::GameData;
use rules::game::Game;
use serde_json::Value;

/// A game as JSON with every list put in order, as the tables of a game are written in the
/// order the hashes keep them, which is not one that means anything.
fn canonical(game: &Game) -> Result<Value, Box<dyn std::error::Error>> {
    fn sort(value: &mut Value) {
        match value {
            Value::Array(items) => {
                items.iter_mut().for_each(sort);
                items.sort_by_key(Value::to_string);
            }
            Value::Object(map) => map.values_mut().for_each(sort),
            _ => {}
        }
    }
    let mut value: Value = serde_json::from_slice(&game.save_whole()?)?;
    sort(&mut value);
    Ok(value)
}

fn again(data: &Arc<GameData>, game: &Game) -> Result<Game, Box<dyn std::error::Error>> {
    Ok(Game::from_saved(data, &game.save_whole()?)?)
}

fn play_on(t: &mut Table, turns: usize) {
    for _ in 0..turns {
        let active = t.game.active;
        t.end_turn_of(active);
    }
}

#[test]
fn every_haunt_comes_back_the_same_and_plays_on_the_same() -> TestResult {
    let data: Arc<GameData> = Arc::new(include_str!("../../../data.toml").parse()?);
    for number in 1..=50 {
        let mut t = table(number, 3, &[])?;
        let copy = again(&data, &t.game)?;
        assert_eq!(canonical(&t.game)?, canonical(&copy)?, "haunt {number}");
        let mut other = Table {
            game: copy,
            rng: t.rng.clone(),
        };
        play_on(&mut t, 6);
        play_on(&mut other, 6);
        assert_eq!(
            canonical(&t.game)?,
            canonical(&other.game)?,
            "haunt {number} after playing on"
        );
        // And once more from the copy that has played.
        let third = again(&data, &other.game)?;
        assert_eq!(
            canonical(&third)?,
            canonical(&other.game)?,
            "haunt {number}"
        );
    }
    Ok(())
}
