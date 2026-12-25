//! Haunts 1, 2, 7, 10, 15 and 30: where the traitor puts what the books leave to them.

mod common;

use common::{Table, TestResult};
use data::{Area, GameData};
use house::Pos;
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

/// Picks the first room offered.
fn pick_first(t: &mut Table) -> Result<(Area, Pos), Box<dyn std::error::Error>> {
    let a = ask(t)?;
    let &(area, pos) = a.rooms.first().ok_or("no rooms")?;
    t.game.pick_haunt_room(area, pos, &mut t.rng);
    Ok((area, pos))
}

fn token_at(t: &Table, at: (Area, Pos), token: &str) -> bool {
    t.game
        .tokens
        .get(&at)
        .is_some_and(|tokens| tokens.iter().any(|each| each == token))
}

#[test]
fn the_traitor_puts_the_girl_in_a_far_room() -> TestResult {
    let mut t = raw(1, 3, &["library", "kitchen", "chapel", "attic"])?;
    let traitor = t.traitor()?;
    let a = ask(&t)?;
    assert_eq!(a.chooser, traitor);
    assert!(!a.rooms.is_empty());
    let at = pick_first(&mut t)?;
    assert!(token_at(&t, at, "girl_token"));
    Ok(())
}

#[test]
fn the_traitor_picks_the_first_room_to_collapse_without_an_attic() -> TestResult {
    let mut t = raw(2, 3, &["library", "chapel"])?;
    assert!(t.game.house.find("attic").is_none());
    let traitor = t.traitor()?;
    // The setup's own questions first.
    t.clear();
    t.game.set_counter("summoned", 2);
    t.game.step(&mut t.rng);
    t.game.active = traitor;
    t.game.end_turn(&mut t.rng);
    let a = ask(&t)?;
    assert_eq!(a.chooser, traitor);
    assert!(a.rooms.iter().all(|r| r.0 == Area::SecondFloor));
    let at = pick_first(&mut t)?;
    assert!(t.game.is_closed(at));
    Ok(())
}

#[test]
fn the_traitor_chooses_which_rooms_get_the_roots() -> TestResult {
    let rooms = [
        "bedroom",
        "chapel",
        "conservatory",
        "dining_room",
        "gardens",
        "patio",
        "graveyard",
    ];
    let mut t = raw(7, 3, &rooms)?;
    let traitor = t.traitor()?;
    let a = ask(&t)?;
    assert_eq!(a.chooser, traitor);
    let before = a.rooms.len();
    let at = pick_first(&mut t)?;
    assert_eq!(t.game.living_monsters("root").len(), 1);
    assert_eq!(
        t.game.monster_room(t.game.living_monsters("root")[0]),
        Some(at)
    );
    assert_eq!(ask(&t)?.rooms.len(), before - 1);
    Ok(())
}

#[test]
fn the_traitor_puts_each_zombie_in_an_omen_room() -> TestResult {
    let mut t = raw(10, 3, &["library", "chapel", "kitchen", "attic"])?;
    let traitor = t.traitor()?;
    assert_eq!(ask(&t)?.chooser, traitor);
    let mut asked = 0;
    while t.game.asking().is_some() && asked < 10 {
        pick_first(&mut t)?;
        asked += 1;
    }
    assert_eq!(asked, 3);
    assert_eq!(t.game.living_monsters("zombie").len(), 3);
    Ok(())
}

#[test]
fn the_traitor_says_which_room_holds_the_shield() -> TestResult {
    let mut t = raw(15, 3, &["chasm", "crypt"])?;
    let traitor = t.traitor()?;
    let a = ask(&t)?;
    assert_eq!(a.chooser, traitor);
    assert_eq!(a.rooms.len(), 2);
    let at = pick_first(&mut t)?;
    assert!(t.game.pile_at(at.0, at.1).iter().any(|i| i.id == "shield"));
    Ok(())
}

#[test]
fn the_traitor_picks_where_dracula_lies_in_secret() -> TestResult {
    let mut t = raw(30, 3, &["crypt", "graveyard"])?;
    let traitor = t.traitor()?;
    let a = ask(&t)?;
    assert_eq!(a.chooser, traitor);
    assert!(a.secret);
    assert_eq!(a.rooms.len(), 2);
    let at = pick_first(&mut t)?;
    let dracula = t.game.living_monsters("dracula");
    assert_eq!(dracula.len(), 1);
    assert_eq!(t.game.monster_room(dracula[0]), Some(at));
    Ok(())
}
