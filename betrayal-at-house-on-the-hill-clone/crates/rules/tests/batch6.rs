//! Haunts 18, 22, 27, 31, 32, 36, 42, 46, 47 and 50.

mod common;

use common::{TestResult, table};
use data::{Area, Stat, Winner};

#[test]
fn the_house_fire_kills_the_monster() -> TestResult {
    let mut t = table(18, 3, &["furnace_room"])?;
    let traitor = t.traitor()?;
    let hero = t.hero(0)?;
    t.stand(traitor, "furnace_room")?;
    t.stand(hero, "furnace_room")?;
    t.until(hero, "overheat", |game| game.counter("furnace") == 1)?;
    t.stand(hero, "entrance_hall")?;
    for _ in 0..4 {
        t.end_turn_of(hero);
    }
    t.expect_winner(Winner::Heroes)
}

#[test]
fn an_exorcism_stops_the_abyss() -> TestResult {
    let mut t = table(22, 3, &["chapel", "library", "crypt"])?;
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
fn ingredients_destroy_the_blob() -> TestResult {
    let mut t = table(27, 3, &["kitchen"])?;
    let hero = t.game.heroes()[0];
    t.game.set_counter("study", 3);
    t.game.set_counter("thrown", 3);
    t.game.check_outcome();
    assert!(t.game.party.len() > hero);
    t.expect_winner(Winner::Heroes)
}

#[test]
fn parachutes_get_heroes_out_and_the_basement_is_gone() -> TestResult {
    let mut t = table(31, 4, &["tower"])?;
    assert!(
        t.game
            .open_rooms()
            .iter()
            .all(|room| room.1 != Area::Basement)
    );
    for hero in [0, 1] {
        t.game.grant(hero, "parachute");
        t.stand(hero, "tower")?;
        t.until(hero, "jump_sanity", |game| game.escaped().contains(&hero))?;
    }
    t.expect_winner(Winner::Heroes)
}

#[test]
fn the_right_song_brings_the_house_home() -> TestResult {
    let mut t = table(32, 3, &["library", "game_room", "tower", "chapel", "attic"])?;
    let hero = t.hero(0)?;
    for (room, action, counter) in [
        ("library", "find_books", "books"),
        ("game_room", "study_beasts", "beasts"),
        ("tower", "read_stars", "stars"),
    ] {
        t.stand(hero, room)?;
        t.until_counter(hero, action, counter)?;
    }
    t.game.grant(hero, "book");
    t.stand(hero, "organ_room")?;
    t.until(hero, "play_organ", |game| game.is_over())?;
    t.expect_winner(Winner::Heroes)
}

#[test]
fn the_rowboat_gets_the_heroes_away() -> TestResult {
    let mut t = table(36, 3, &["attic", "balcony"])?;
    let heroes = t.game.heroes();
    t.game.grant(heroes[0], "rowboat_item");
    for &hero in &heroes {
        t.stand(hero, "balcony")?;
    }
    t.game.check_outcome();
    t.expect_winner(Winner::Heroes)
}

#[test]
fn the_statue_wakes_to_an_offering() -> TestResult {
    let mut t = table(42, 3, &[])?;
    let traitor = t.traitor()?;
    let hero = t.hero(0)?;
    let at = t
        .game
        .tokens
        .iter()
        .find(|(_, tokens)| tokens.iter().any(|token| token == "statue_token"))
        .map(|(&at, _)| at)
        .ok_or("no statue")?;
    t.place(hero, at);
    t.game.grant(hero, "book");
    t.act(hero, "give_statue:book")?;
    t.place(traitor, at);
    for _ in 0..200 {
        if t.game.is_over() {
            break;
        }
        // Round the table, so that the traitor's turn begins again.
        for seat in 0..3 {
            if !t.game.party[seat].dead {
                t.end_turn_of(seat);
            }
        }
        t.place(traitor, at);
    }
    t.expect_winner(Winner::Heroes)
}

#[test]
fn killing_the_cannibals_ends_the_feast() -> TestResult {
    let mut t = table(46, 3, &[])?;
    assert_eq!(t.game.counter("victims"), 2);
    for token in t.game.living_monsters("freak") {
        t.game.kill_monster(token);
    }
    let traitor = t.traitor()?;
    t.game.kill(traitor);
    t.game.check_outcome();
    t.expect_winner(Winner::Heroes)
}

#[test]
fn both_heads_must_fall() -> TestResult {
    let mut t = table(47, 3, &[])?;
    let hero = t.game.heroes()[0];
    let heads = t.game.living_monsters("head");
    assert_eq!(heads.len(), 2);
    t.game.grant(hero, "skull_card");
    for head in heads {
        let at = t.game.monster_room(head).ok_or("no room")?;
        t.place(hero, at);
        // Each must be weakened before it can be struck.
        for _ in 0..50 {
            t.try_act(hero, "weaken_head");
        }
        t.fight_until(hero, head, Stat::Might, |game| {
            !game.living_monsters("head").contains(&head)
        })?;
    }
    t.game.check_outcome();
    t.expect_winner(Winner::Heroes)
}

#[test]
fn one_hero_finds_the_treasure() -> TestResult {
    let mut t = table(50, 3, &["attic", "library", "chapel"])?;
    let hero = t.game.heroes()[0];
    let rooms: Vec<_> = t
        .game
        .tokens
        .iter()
        .filter(|(_, tokens)| tokens.iter().any(|token| token == "clue_token"))
        .map(|(&at, _)| at)
        .collect();
    assert!(!rooms.is_empty());
    // Every clue found adds to the searches after it.
    for turn in 0..3000 {
        let room = rooms[turn % rooms.len()];
        if t.game.is_over() || t.game.party[hero].dead {
            break;
        }
        if !t.game.is_closed(room) {
            t.place(hero, room);
            t.try_act(hero, "search_treasure");
        }
    }
    assert!(t.game.is_over() || t.game.party[hero].dead);
    Ok(())
}
