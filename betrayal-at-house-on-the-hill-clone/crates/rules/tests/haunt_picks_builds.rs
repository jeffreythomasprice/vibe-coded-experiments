//! Rooms that a haunt's book has a player search the stack for are put down where that
//! player picks, and the way round they say.

mod common;

use common::TestResult;
use data::{Area, GameData};
use house::Pos;
use rules::game::Game;

struct Fresh {
    game: Game,
    rng: fastrand::Rng,
}

/// A game with the haunt just begun, and what its setup asks left on the table.
fn fresh(number: u32, players: usize) -> Result<Fresh, Box<dyn std::error::Error>> {
    let data: GameData = include_str!("../../../data.toml").parse()?;
    let mut rng = fastrand::Rng::with_seed(u64::from(number) * 17 + players as u64);
    let chosen: Vec<usize> = (0..players).collect();
    let mut game = Game::new(&data, &chosen, 1, &mut rng)?;
    game.tick(0.0, &mut rng);
    let omen = data.haunt_chart.omens.first().cloned().unwrap_or_default();
    game.begin_haunt(number, 0, &omen, "entrance_hall", &mut rng);
    game.step(&mut rng);
    Ok(Fresh { game, rng })
}

impl Fresh {
    fn asked(&self) -> Result<rules::game::Ask, Box<dyn std::error::Error>> {
        Ok(self.game.asking().cloned().ok_or("nothing is asked")?)
    }

    /// Picks the room at this index of those offered, as the room is turned. Returns where
    /// it went.
    fn pick(&mut self, index: usize) -> Result<(Area, Pos), Box<dyn std::error::Error>> {
        let ask = self.asked()?;
        let &(area, pos) = ask.rooms.get(index).ok_or("no such room offered")?;
        self.game.pick_haunt_room(area, pos, &mut self.rng);
        Ok((area, pos))
    }
}

#[test]
fn a_hero_puts_the_stairs_from_basement_in_the_basement() -> TestResult {
    let mut t = fresh(18, 3)?;
    let ask = t.asked()?;
    assert_eq!(Some(ask.chooser), Some(t.game.hero_chooser()));
    assert_eq!(t.game.role(ask.chooser), rules::haunt::Role::Hero);
    assert!(!ask.secret);
    assert!(ask.rooms.len() > 1);
    assert!(ask.rooms.iter().all(|at| at.0 == Area::Basement));
    let last = ask.rooms.len() - 1;
    let at = t.pick(last)?;
    assert_eq!(t.game.house.find("stairs_from_basement"), Some(at));
    Ok(())
}

#[test]
fn a_hero_puts_the_stairs_from_basement_in_the_house() -> TestResult {
    let mut t = fresh(49, 3)?;
    let ask = t.asked()?;
    assert_eq!(ask.chooser, t.game.hero_chooser());
    assert_eq!(t.game.role(ask.chooser), rules::haunt::Role::Hero);
    let at = t.pick(ask.rooms.len() - 1)?;
    assert_eq!(t.game.house.find("stairs_from_basement"), Some(at));
    Ok(())
}

#[test]
fn the_revealer_puts_the_research_laboratory_where_they_choose() -> TestResult {
    let mut t = fresh(43, 3)?;
    let ask = t.asked()?;
    assert_eq!(ask.chooser, 0);
    assert!(ask.rooms.len() > 1);
    let at = t.pick(ask.rooms.len() - 1)?;
    assert_eq!(t.game.house.find("research_laboratory"), Some(at));
    Ok(())
}

#[test]
fn the_revealer_puts_the_mystic_elevator_above_the_basement() -> TestResult {
    let mut t = fresh(31, 3)?;
    let ask = t.asked()?;
    assert_eq!(ask.chooser, 0);
    assert!(ask.rooms.iter().all(|at| at.0 != Area::Basement));
    // Nothing has been moved yet: the lift is not there to take anyone.
    assert!(t.game.house.find("mystic_elevator").is_none());
    let at = t.pick(ask.rooms.len() - 1)?;
    assert_eq!(t.game.house.find("mystic_elevator"), Some(at));
    assert!(t.game.asking().is_none());
    Ok(())
}

#[test]
fn a_hero_puts_the_paint_store_where_they_choose_and_the_paint_goes_there() -> TestResult {
    let mut t = fresh(14, 3)?;
    let ask = t.asked()?;
    assert_eq!(ask.chooser, t.game.hero_chooser());
    assert!(ask.key.starts_with("place_store:"));
    let room = ask.key.trim_start_matches("place_store:").to_owned();
    let at = t.pick(ask.rooms.len() - 1)?;
    assert_eq!(t.game.house.find(&room), Some(at));
    assert!(
        t.game
            .pile_at(at.0, at.1)
            .iter()
            .any(|item| item.id == "paint")
    );
    Ok(())
}

#[test]
fn the_revealer_places_the_chamber_far_away_then_the_stairs_then_the_ballroom() -> TestResult {
    let mut t = fresh(9, 3)?;
    let revealer = 0;
    let from = t.game.room_of(revealer).ok_or("no room")?;
    let ask = t.asked()?;
    assert_eq!(ask.chooser, revealer);
    assert_eq!(ask.key, "pentagram_chamber");
    assert!(ask.rooms.iter().all(|at| at.0 == Area::Basement));
    let far = ask
        .rooms
        .iter()
        .map(|at| from.1.distance(at.1))
        .collect::<Vec<_>>();
    assert!(far.iter().all(|&d| d == far[0]));
    let chamber = t.pick(0)?;
    assert_eq!(t.game.house.find("pentagram_chamber"), Some(chamber));
    // Only then is the next asked.
    let ask = t.asked()?;
    assert_eq!(ask.key, "stairs_from_basement");
    assert_eq!(ask.chooser, revealer);
    let stairs = t.pick(0)?;
    assert_eq!(t.game.house.find("stairs_from_basement"), Some(stairs));
    let ask = t.asked()?;
    assert_eq!(ask.key, "ballroom");
    assert!(ask.rooms.iter().all(|at| at.0 == Area::GroundFloor));
    let ballroom = t.pick(0)?;
    assert_eq!(t.game.house.find("ballroom"), Some(ballroom));
    assert!(t.game.asking().is_none());
    Ok(())
}

#[test]
fn the_dreamer_adds_the_ways_out_and_the_nightmares_wait_for_them() -> TestResult {
    let mut t = fresh(13, 5)?;
    let traitor = t.game.traitor().ok_or("no traitor")?;
    let before = t.game.found(&[
        "grand_staircase",
        "master_bedroom",
        "bedroom",
        "chapel",
        "dining_room",
        "conservatory",
        "entrance_hall",
        "gardens",
        "graveyard",
        "patio",
        "tower",
        "balcony",
    ]);
    assert!(before.len() < 5);
    assert_eq!(t.game.counter("needed"), 0);
    let mut added = 0;
    while let Some(ask) = t.game.asking().cloned() {
        assert_eq!(ask.chooser, traitor);
        if ask.rooms.is_empty() {
            assert!(ask.options.len() > 1);
            t.game.attack_choose(1, &mut t.rng);
        } else {
            assert!(ask.key.starts_with("place_way_out:"));
            let room = ask.key.trim_start_matches("place_way_out:").to_owned();
            let at = t.pick(ask.rooms.len() - 1)?;
            assert_eq!(t.game.house.find(&room), Some(at));
            added += 1;
            assert!(added < 20);
        }
    }
    assert_eq!(added + before.len(), 5);
    assert_eq!(t.game.counter("needed"), 5);
    assert_eq!(t.game.living_monsters("nightmare").len(), 5);
    Ok(())
}

#[test]
fn a_room_is_put_down_as_it_was_turned() -> TestResult {
    let mut t = fresh(39, 3)?;
    // Answer what comes first until a room is asked for.
    for _ in 0..40 {
        let ask = t.asked()?;
        if ask.placing.is_some() {
            break;
        }
        match ask.rooms.first() {
            Some(&(area, pos)) => t.game.pick_haunt_room(area, pos, &mut t.rng),
            None => t.game.attack_choose(0, &mut t.rng),
        }
    }
    let ask = t.asked()?;
    let placing = ask.placing.clone().ok_or("the room is not shown")?;
    assert_eq!(placing.ways.len(), ask.rooms.len());
    let (index, ways) = placing
        .ways
        .iter()
        .enumerate()
        .find(|(_, ways)| ways.len() > 1)
        .ok_or("no place where it fits two ways")?;
    let at = ask.rooms[index];
    let first = ask.turns_at(at).ok_or("fits nowhere")?;
    t.game.turn(1, Some(at));
    let turned = t
        .game
        .asking()
        .and_then(|ask| ask.turns_at(at))
        .ok_or("fits nowhere")?;
    assert_ne!(first, turned);
    assert!(ways.contains(&turned));
    t.game.pick_haunt_room(at.0, at.1, &mut t.rng);
    assert!(t.game.asking().is_none_or(|ask| ask.placing.is_none()));
    let doors = t
        .game
        .house
        .board(at.0)
        .and_then(|board| board.room(at.1))
        .map(|room| room.tile.doors.clone());
    assert_eq!(doors, Some(placing.tile.turned(turned).doors));
    Ok(())
}
