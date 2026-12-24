//! Haunts 1, 2, 8, 16, 26, 28, 33 and 38: how each starts, how each side wins, and the
//! rules of their own.

mod common;

use common::{Table, TestResult, table};
use data::{Area, Stat, Winner};

#[test]
fn the_mummy_takes_its_bride() -> TestResult {
    for players in [3, 6] {
        let mut t = table(1, players, &[])?;
        assert_eq!(t.game.living_monsters("mummy").len(), 1);
        assert!(!t.game.in_play("girl") || t.game.holder_of("girl").is_none());
        let traitor = t.traitor()?;
        let mummy = t.game.living_monsters("mummy")[0];
        assert_eq!(t.game.monster_room(mummy), t.game.room_of(traitor));
        // Handed the Girl and the Ring by the Sarcophagus, it has what it wants.
        for item in ["girl", "ring"] {
            t.game.grant(traitor, item);
        }
        t.act(traitor, "give_mummy:girl")?;
        t.act(traitor, "give_mummy:ring")?;
        t.expect_winner(Winner::Traitor)?;
    }
    Ok(())
}

#[test]
fn the_mummy_is_banished_by_those_who_learn_its_name() -> TestResult {
    let mut t = table(1, 3, &["library"])?;
    let hero = t.hero(0)?;
    t.stand(hero, "library")?;
    t.until_counter(hero, "find_name", "name")?;
    t.game.grant(hero, "book");
    t.until_counter(hero, "learn_spell", "spell")?;
    let mummy = t.game.living_monsters("mummy")[0];
    let at = t.game.room_of(hero).ok_or("no room")?;
    t.game.move_monster(mummy, at);
    t.fight_until_over(hero, mummy, Stat::Sanity)?;
    t.expect_winner(Winner::Heroes)
}

#[test]
fn the_ghost_goes_to_whoever_calls_it_first() -> TestResult {
    let mut t = table(2, 3, &["crypt", "attic"])?;
    let hero = t.hero(0)?;
    t.stand(hero, "pentagram_chamber")?;
    assert!(t.game.living_monsters("ghost").is_empty());
    t.game.set_counter("heroes", 0);
    t.until(hero, "seance_sanity", |game| game.counter("summoned") == 1)?;
    assert_eq!(t.game.living_monsters("ghost").len(), 1);
    // The bones are found and buried.
    t.stand(hero, "attic")?;
    t.until(hero, "find_bones", |game| game.held(hero, "corpse") > 0)?;
    t.stand(hero, "crypt")?;
    t.until(hero, "bury_bones", |game| game.is_over())?;
    t.expect_winner(Winner::Heroes)
}

#[test]
fn the_house_falls_in_once_the_traitor_has_the_ghost() -> TestResult {
    let mut t = table(2, 3, &["attic"])?;
    let traitor = t.traitor()?;
    t.game.grant(traitor, "spirit_board_card");
    t.until(traitor, "traitor_seance_knowledge", |game| {
        game.counter("traitor_knowledge") == 1
    })?;
    t.until(traitor, "traitor_seance_sanity", |game| {
        game.counter("summoned") == 2
    })?;
    t.end_turn_of(traitor);
    let attic = t.game.house.find("attic").ok_or("no attic")?;
    assert!(t.game.is_closed(attic));
    Ok(())
}

#[test]
fn an_exorcism_banishes_the_banshee_and_the_firebats() -> TestResult {
    for (number, monster) in [(8, "banshee"), (38, "firebat")] {
        let mut t = table(number, 3, &["chapel", "library", "crypt"])?;
        assert!(!t.game.living_monsters(monster).is_empty());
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
        t.expect_winner(Winner::Heroes)?;
    }
    Ok(())
}

#[test]
fn the_phantom_guards_the_girl_and_the_bomb() -> TestResult {
    let mut t = table(16, 3, &["larder"])?;
    let hero = t.hero(0)?;
    t.stand(hero, "larder")?;
    let at = t.game.room_of(hero).ok_or("no room")?;
    assert_eq!(at.0, Area::Basement);
    // It flees from those it beats, so it may take a few meetings.
    for _ in 0..50 {
        if t.game.held(hero, "girl") > 0 {
            break;
        }
        t.game.spawn_haunt_monster("phantom", at.0, at.1, 1);
        let phantom = t.game.living_monsters("phantom")[0];
        let gone = t.fight_until(hero, phantom, Stat::Might, |game| {
            game.living_monsters("phantom").is_empty()
        });
        gone?;
    }
    assert!(t.game.held(hero, "girl") > 0);
    Ok(())
}

#[test]
fn the_ritual_finishes_or_the_rats_die() -> TestResult {
    for players in [3, 6] {
        let mut t = table(26, players, &["pentagram_chamber", "crypt", "gardens"])?;
        assert_eq!(t.game.living_monsters("rat").len(), players * 2);
        let traitor = t.traitor()?;
        t.stand(traitor, "pentagram_chamber")?;
        t.until(traitor, "ritual", |game| game.is_over())?;
        t.expect_winner(Winner::Traitor)?;
    }
    let mut t = table(26, 3, &["crypt"])?;
    for rat in t.game.living_monsters("rat") {
        t.game.kill_monster(rat);
    }
    t.expect_winner(Winner::Heroes)
}

#[test]
fn the_ring_ends_the_demon_lord() -> TestResult {
    for players in [3, 6] {
        let mut t = table(28, players, &["larder", "gardens", "crypt"])?;
        let demons: usize = (1..=4)
            .map(|n| t.game.living_monsters(&format!("demon_{n}")).len())
            .sum();
        assert_eq!(demons, (players - 1).min(4));
        let hero = t.hero(0)?;
        t.game.grant(hero, "ring");
        let lord = t.game.living_monsters("demon_lord")[0];
        let at = t.game.monster_room(lord).ok_or("no room")?;
        t.place(hero, at);
        t.fight_until(hero, lord, Stat::Sanity, |game| game.is_over())?;
        t.expect_winner(Winner::Heroes)?;
    }
    Ok(())
}

#[test]
fn the_elder_god_takes_its_summoner() -> TestResult {
    let mut t = table(33, 4, &["chapel", "furnace_room"])?;
    let traitor = t.traitor()?;
    t.game.grant(traitor, "book");
    t.stand(traitor, "chapel")?;
    t.act(traitor, "set_down_book")?;
    t.until(traitor, "summon", |game| game.counter("god") == 1)?;
    assert!(t.game.party[traitor].dead);
    assert_eq!(t.game.living_monsters("elder_god").len(), 1);
    let hero = t.hero(0)?;
    t.game.grant(hero, "book");
    t.stand(hero, "furnace_room")?;
    t.act(hero, "destroy_book")?;
    t.expect_winner(Winner::Heroes)
}

#[test]
fn the_summoner_can_be_stopped() -> TestResult {
    let mut t: Table = table(33, 3, &[])?;
    let traitor = t.traitor()?;
    t.game.kill(traitor);
    t.expect_winner(Winner::Heroes)
}
