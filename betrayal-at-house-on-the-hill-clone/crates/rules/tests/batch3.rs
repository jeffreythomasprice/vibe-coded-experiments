//! Haunts 3, 4, 6, 7, 10, 11, 13 and 35.

mod common;

use common::{TestResult, table};
use data::{Stat, Winner};

#[test]
fn the_witch_dies_once_made_mortal() -> TestResult {
    let mut t = table(3, 3, &["conservatory"])?;
    let witch = t.game.living_monsters("witch")[0];
    let hero = t.hero(0)?;
    t.stand(hero, "conservatory")?;
    t.until(hero, "dig_root", |game| game.held(hero, "mandrake") > 0)?;
    t.game.grant(hero, "book");
    let at = t.game.room_of(hero).ok_or("no room")?;
    t.game.move_monster(witch, at);
    t.until_counter(hero, "form_of_mortal", "mortal")?;
    t.fight_until_over(hero, witch, Stat::Might)?;
    t.expect_winner(Winner::Heroes)
}

#[test]
fn the_web_is_torn_and_the_eggs_destroyed_before_the_way_out() -> TestResult {
    for players in [3, 6] {
        let mut t = table(4, players, &[])?;
        let trapped = 0;
        assert!(t.game.has_state(trapped, "trapped"));
        let hero = t.hero(1)?;
        let at = t.game.room_of(trapped).ok_or("no room")?;
        t.place(hero, at);
        t.until(hero, "break_web", |game| {
            !game.has_state(trapped, "trapped")
        })?;
        t.game.grant(hero, "medical_kit");
        t.until_counter(hero, "destroy_eggs", "eggs")?;
        t.stand(hero, "entrance_hall")?;
        t.until(hero, "force_door_might", |game| {
            game.rt.as_ref().is_some_and(|rt| rt.exit_open)
        })?;
        t.until(hero, "leave_house", |game| game.is_over())?;
        t.expect_winner(Winner::Heroes)?;
    }
    Ok(())
}

#[test]
fn a_damaged_ship_stays_on_the_ground() -> TestResult {
    for players in [3, 6] {
        let mut t = table(6, players, &[])?;
        let aliens = if players <= 4 { 1 } else { 2 };
        assert_eq!(t.game.living_monsters("alien").len(), aliens);
        let hero = t.hero(0)?;
        let alien = t.game.living_monsters("alien")[0];
        let at = t.game.monster_room(alien).ok_or("no room")?;
        t.place(hero, at);
        t.until(hero, "damage_ship", |game| game.is_over())?;
        t.expect_winner(Winner::Heroes)?;
    }
    Ok(())
}

#[test]
fn spray_kills_the_creepers() -> TestResult {
    let mut t = table(7, 3, &["kitchen", "gardens", "chapel", "tower", "patio"])?;
    let hero = t.hero(0)?;
    t.game.grant(hero, "book");
    t.stand(hero, "kitchen")?;
    t.until(hero, "make_spray", |game| {
        game.held(hero, "plant_spray") > 0
    })?;
    for _ in 0..3 {
        let root = *t.game.living_monsters("root").first().ok_or("no root")?;
        let at = t.game.monster_room(root).ok_or("no room")?;
        t.place(hero, at);
        t.act(hero, "spray_creeper")?;
    }
    t.expect_winner(Winner::Heroes)
}

#[test]
fn zombies_are_at_peace_in_the_rooms_they_loved() -> TestResult {
    let mut t = table(10, 3, &["chapel", "library", "attic"])?;
    assert_eq!(t.game.living_monsters("zombie").len(), 3);
    assert_eq!(t.game.living_monsters("madman").len(), 1);
    t.game.set_counter("trapped", 3);
    t.game.check_outcome();
    t.expect_winner(Winner::Heroes)
}

#[test]
fn an_exorcism_banishes_the_specters() -> TestResult {
    let mut t = table(11, 3, &["chapel", "library", "crypt"])?;
    let traitor = t.traitor()?;
    assert_eq!(t.game.living_monsters("madman").len(), 1);
    t.stand(traitor, "entrance_hall")?;
    t.act(traitor, "open_window")?;
    assert!(!t.game.living_monsters("specter").is_empty());
    let hero = t.hero(0)?;
    for (room, action) in [
        ("chapel", "exorcise_chapel"),
        ("library", "exorcise_library"),
        ("crypt", "exorcise_crypt"),
    ] {
        t.stand(hero, room)?;
        let before = t.game.counter("exorcism");
        t.until(hero, action, |game| game.counter("exorcism") > before)?;
    }
    t.expect_winner(Winner::Heroes)
}

#[test]
fn the_dreamer_wakes_to_the_holy_symbol() -> TestResult {
    for players in [3, 6] {
        let mut t = table(13, players, &[])?;
        let dreamer = t.traitor()?;
        assert!(t.game.has_state(dreamer, "asleep"));
        assert_eq!(t.game.living_monsters("nightmare").len(), players);
        assert!(t.game.counter("needed") >= players as i64);
        let hero = t.hero(0)?;
        t.game.grant(hero, "holy_symbol");
        let bed = t.game.room_of(dreamer).ok_or("no room")?;
        t.place(hero, bed);
        t.until(hero, "wake_sanity", |game| game.is_over())?;
        t.expect_winner(Winner::Heroes)?;
    }
    Ok(())
}

#[test]
fn the_shrunken_fly_away() -> TestResult {
    let mut t = table(35, 3, &["attic", "gardens"])?;
    let heroes = t.game.heroes();
    let pilot = heroes[0];
    t.stand(pilot, "attic")?;
    t.until(pilot, "find_plane", |game| {
        game.tokens
            .values()
            .flatten()
            .any(|token| token == "plane_token")
    })?;
    let attic = t.game.room_of(pilot).ok_or("no room")?;
    t.until(pilot, "start_plane", |game| game.has_state(pilot, "aboard"))?;
    for &other in &heroes[1..] {
        t.place(other, attic);
        t.act(other, "board_plane")?;
    }
    // The plane takes off when the pilot's turn comes round again.
    t.game.monsters.clear();
    for _ in 0..4 {
        let active = t.game.active;
        t.end_turn_of(active);
        if t.game.active == pilot {
            break;
        }
    }
    assert!(!t.game.has_state(pilot, "riding"));
    t.stand(pilot, "gardens")?;
    t.act(pilot, "fly_out")?;
    t.expect_winner(Winner::Heroes)
}

#[test]
fn the_front_door_takes_the_roll_its_haunt_says() -> TestResult {
    for (number, need) in [(16, 6), (18, 4), (46, 5)] {
        let mut t = table(number, 3, &[])?;
        let hero = t.hero(1)?;
        t.stand(hero, "entrance_hall")?;
        t.game.active = hero;
        let labels: Vec<String> = t
            .game
            .haunt_actions()
            .into_iter()
            .map(|each| each.label)
            .collect();
        let wanted = format!("Might {need}+");
        assert!(
            labels.iter().any(|label| label.contains(&wanted)),
            "haunt {number}: {labels:?}"
        );
    }
    Ok(())
}
