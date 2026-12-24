//! Haunts 14, 17, 19, 20, 25, 37, 40 and 45.

mod common;

use common::{TestResult, table};
use data::{Area, Winner};

#[test]
fn paint_thrown_into_the_chamber_desecrates_it() -> TestResult {
    for players in [3, 6] {
        let mut t = table(14, players, &["kitchen"])?;
        assert_eq!(t.game.living_monsters("cultist").len(), players - 1);
        let chamber = t.game.house.find("pentagram_chamber").ok_or("no chamber")?;
        let beside = t.game.rooms_beside(chamber, false);
        let hero = t.hero(0)?;
        t.place(hero, *beside.first().ok_or("nothing beside it")?);
        for _ in 0..players {
            t.game.grant(hero, "paint");
            t.act(hero, "throw_paint")?;
            if t.game.is_over() {
                break;
            }
        }
        t.expect_winner(Winner::Heroes)?;
    }
    Ok(())
}

#[test]
fn candles_exorcise_the_poltergeist() -> TestResult {
    let mut t = table(17, 3, &["chapel", "library", "kitchen", "attic"])?;
    let hero = t.hero(0)?;
    let floor = t
        .game
        .house
        .find(&t.game.haunt.as_ref().ok_or("no haunt")?.room.clone())
        .ok_or("no room")?
        .0;
    let rooms: Vec<_> = t
        .game
        .open_rooms()
        .into_iter()
        .filter(|room| room.1 == floor)
        .map(|room| (room.1, room.2))
        .collect();
    for at in rooms {
        if t.game.is_over() {
            break;
        }
        t.place(hero, at);
        let before = t.game.counter("candles");
        for _ in 0..200 {
            if t.game.counter("candles") > before {
                break;
            }
            t.game.grant(hero, "candle_stub");
            t.try_act(hero, "light_candle");
        }
    }
    t.expect_winner(Winner::Heroes)
}

#[test]
fn a_repainted_portrait_breaks_the_spell() -> TestResult {
    let mut t = table(19, 3, &["gallery", "attic"])?;
    let hero = t.hero(0)?;
    t.stand(hero, "gallery")?;
    for _ in 0..200 {
        t.game.grant(hero, "paint");
        t.try_act(hero, "repaint");
    }
    t.expect_winner(Winner::Heroes)
}

#[test]
fn the_body_and_the_ring_lay_the_bride_to_rest() -> TestResult {
    let mut t = table(20, 3, &["library"])?;
    let hero = t.hero(0)?;
    t.stand(hero, "library")?;
    t.until_counter(hero, "name_groom", "name")?;
    t.stand(hero, "crypt")?;
    t.until_counter(hero, "locate_body", "found")?;
    t.until_counter(hero, "dig_body", "dug")?;
    t.game.grant(hero, "ring");
    let chapel = t.game.house.find("chapel").ok_or("no chapel")?;
    t.place(hero, chapel);
    t.game.check_outcome();
    t.expect_winner(Winner::Heroes)
}

#[test]
fn every_voodoo_doll_is_found() -> TestResult {
    let rooms = ["kitchen", "tower", "graveyard", "chapel", "gardens"];
    let other = [
        "furnace_room",
        "balcony",
        "underground_lake",
        "pentagram_chamber",
        "conservatory",
    ];
    let mut t = table(25, 3, &rooms)?;
    for hero in t.game.heroes() {
        let before = t.game.counter("dolls");
        for room in rooms.iter().chain(&other) {
            if t.game.counter("dolls") > before || t.game.house.find(room).is_none() {
                continue;
            }
            t.stand(hero, room)?;
            for _ in 0..30 {
                t.try_act(hero, "search_doll");
            }
        }
    }
    t.expect_winner(Winner::Heroes)
}

#[test]
fn death_is_beaten_or_the_game_forfeit() -> TestResult {
    for players in [3, 6] {
        let mut t = table(37, players, &[])?;
        let death = t.game.living_monsters("death")[0];
        let seat = t.game.monster_room(death).ok_or("no room")?;
        for hero in t.game.heroes() {
            t.place(hero, seat);
        }
        for _ in 0..40 {
            if t.game.is_over() {
                break;
            }
            let traitor = t.traitor()?;
            t.end_turn_of(traitor);
        }
        assert!(t.game.is_over());
    }
    Ok(())
}

#[test]
fn the_buried_are_dug_up() -> TestResult {
    let mut t = table(40, 3, &[])?;
    let basement: Vec<_> = t
        .game
        .open_rooms()
        .into_iter()
        .filter(|room| room.1 == Area::Basement)
        .map(|room| (room.1, room.2))
        .collect();
    assert!(basement.len() >= 5);
    let hero = t.hero(0)?;
    'rooms: for at in basement {
        for _ in 0..20 {
            t.place(hero, at);
            t.try_act(hero, "search_grave");
            if t.game.counter("found") > 0 {
                break 'rooms;
            }
            // A new turn, to search the room again.
            t.end_turn_of(hero);
            t.game.set_counter("harm", 0);
        }
    }
    assert_eq!(t.game.counter("found"), 1);
    for _ in 0..200 {
        if t.game.is_over() {
            break;
        }
        t.try_act(hero, "dig_grave");
    }
    t.expect_winner(Winner::Heroes)
}

#[test]
fn a_defused_hero_can_kill_the_demolitionist() -> TestResult {
    let mut t = table(45, 3, &[])?;
    let traitor = t.traitor()?;
    let hero = t.hero(0)?;
    assert!(t.game.has_state(hero, "armed"));
    assert!(t.game.held(traitor, "dynamite") > 0);
    t.game.grant(hero, "madman");
    let id = format!("defuse:{hero}");
    for _ in 0..100 {
        if !t.game.has_state(hero, "armed") {
            break;
        }
        t.try_act(hero, &id);
    }
    assert!(!t.game.has_state(hero, "armed"));
    t.game.kill(traitor);
    t.game.check_outcome();
    t.expect_winner(Winner::Heroes)
}
