//! Haunts 20, 29, 37, 40 and 46: what the books leave to a player's choice.

mod common;

use common::{Table, TestResult};
use data::{Area, GameData};
use rules::game::Game;

/// A table that leaves what the setup asks unanswered.
fn raw(number: u32, players: usize, rooms: &[&str]) -> Result<Table, Box<dyn std::error::Error>> {
    let data: GameData = include_str!("../../../data.toml").parse()?;
    let mut rng = fastrand::Rng::with_seed(u64::from(number) * 17 + players as u64);
    let chosen: Vec<usize> = (0..players).collect();
    let mut game = Game::new(&data, &chosen, 1, &mut rng)?;
    game.tick(0.0, &mut rng);
    for room in rooms {
        game.build_room(room, &mut rng)
            .ok_or_else(|| format!("{room} does not fit"))?;
    }
    let omen = data.haunt_chart.omens.first().cloned().unwrap_or_default();
    game.begin_haunt(number, 0, &omen, "entrance_hall", &mut rng);
    game.step(&mut rng);
    Ok(Table { game, rng })
}

fn ask(t: &Table) -> Result<rules::game::Ask, Box<dyn std::error::Error>> {
    t.game.asking().cloned().ok_or_else(|| "no question".into())
}

/// Picks the first room offered, and the first way round if asked.
fn pick_first(t: &mut Table) -> Result<(Area, house::Pos), Box<dyn std::error::Error>> {
    let a = ask(t)?;
    let &(area, pos) = a.rooms.first().ok_or("no rooms")?;
    t.game.pick_haunt_room(area, pos, &mut t.rng);
    if t.game.asking().is_some_and(|a| a.key == "which_way_round") {
        t.game.attack_choose(0, &mut t.rng);
    }
    Ok((area, pos))
}

#[test]
fn the_traitor_puts_the_chapel_and_a_hero_the_crypt() -> TestResult {
    let mut t = raw(20, 3, &[])?;
    let traitor = t.traitor()?;
    let a = ask(&t)?;
    assert_eq!(a.chooser, traitor);
    assert!(a.build.as_deref() == Some("chapel") && a.rooms.len() > 1);
    let at = pick_first(&mut t)?;
    assert_eq!(t.game.house.find("chapel"), Some(at));
    let a = ask(&t)?;
    assert_eq!(a.chooser, t.game.hero_chooser());
    assert!(a.rooms.iter().all(|r| r.0 == Area::Basement));
    let at = pick_first(&mut t)?;
    assert_eq!(t.game.house.find("crypt"), Some(at));
    Ok(())
}

#[test]
fn the_traitor_sends_the_monster_to_a_lab_on_the_upper_floor() -> TestResult {
    let mut t = raw(29, 3, &[])?;
    let a = ask(&t)?;
    assert_eq!(a.chooser, t.traitor()?);
    assert!(a.rooms.iter().all(|r| r.0 == Area::SecondFloor));
    let at = pick_first(&mut t)?;
    assert!(
        t.game
            .monster_room(*t.game.living_monsters("monster").first().ok_or("none")?)
            == Some(at)
    );
    Ok(())
}

#[test]
fn the_traitor_picks_between_two_labs() -> TestResult {
    let mut t = raw(29, 3, &["research_laboratory", "operating_laboratory"])?;
    let a = ask(&t)?;
    assert_eq!(a.chooser, t.traitor()?);
    assert_eq!(a.rooms.len(), 2);
    let (area, pos) = a.rooms[1];
    t.game.pick_haunt_room(area, pos, &mut t.rng);
    let token = *t.game.living_monsters("monster").first().ok_or("none")?;
    assert_eq!(t.game.monster_room(token), Some((area, pos)));
    Ok(())
}

#[test]
fn the_traitor_says_which_hero_death_sits_with() -> TestResult {
    let mut t = raw(37, 4, &[])?;
    let traitor = t.traitor()?;
    let a = ask(&t)?;
    assert_eq!(a.chooser, traitor);
    assert_eq!(a.options.len(), t.game.heroes().len());
    let hero = t.hero(1)?;
    let room = t.game.room_of(hero);
    t.game.attack_choose(1, &mut t.rng);
    let token = *t.game.living_monsters("death").first().ok_or("none")?;
    assert_eq!(t.game.monster_room(token), room);
    Ok(())
}

#[test]
fn the_traitor_places_basement_rooms_and_hides_the_grave_in_secret() -> TestResult {
    let mut t = raw(40, 3, &[])?;
    let traitor = t.traitor()?;
    let mut placed = 0;
    for _ in 0..10 {
        let a = ask(&t)?;
        assert_eq!(a.chooser, traitor);
        if a.build.is_none() {
            break;
        }
        assert!(a.rooms.iter().all(|r| r.0 == Area::Basement));
        pick_first(&mut t)?;
        placed += 1;
    }
    assert!(placed >= 1);
    let a = ask(&t)?;
    assert!(a.secret && a.build.is_none());
    assert!(a.rooms.len() >= 5);
    let (area, pos) = a.rooms[2];
    t.game.pick_haunt_room(area, pos, &mut t.rng);
    assert!(t.game.asking().is_none());
    Ok(())
}

#[test]
fn the_traitor_places_the_dining_room_a_hero_the_attic_and_the_victims_face() -> TestResult {
    let mut t = raw(46, 3, &[])?;
    let traitor = t.traitor()?;
    let a = ask(&t)?;
    assert_eq!(a.chooser, traitor);
    assert!(a.rooms.iter().all(|r| r.0 == Area::GroundFloor));
    let at = pick_first(&mut t)?;
    assert_eq!(t.game.house.find("dining_room"), Some(at));
    let a = ask(&t)?;
    assert_eq!(a.chooser, t.game.hero_chooser());
    assert!(a.rooms.iter().all(|r| r.0 == Area::SecondFloor));
    let at = pick_first(&mut t)?;
    assert_eq!(t.game.house.find("attic"), Some(at));
    let a = ask(&t)?;
    assert_eq!(a.options.len(), 4);
    assert_eq!(a.chooser, (traitor + 1) % 3);
    t.game.attack_choose(2, &mut t.rng);
    assert!(t.game.asking().is_none());
    Ok(())
}
