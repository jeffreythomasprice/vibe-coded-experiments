//! Haunts 5, 15, 21, 23, 24, 29, 30 and 48.

mod common;

use common::{TestResult, table};
use data::{Stat, Winner};

#[test]
fn a_werewolf_dies_only_to_silver() -> TestResult {
    for players in [3, 6] {
        let mut t = table(5, players, &["research_laboratory", "attic"])?;
        let traitor = t.traitor()?;
        let dog = t.game.living_monsters("dog")[0];
        let hero = t.hero(0)?;
        t.stand(hero, "research_laboratory")?;
        t.until(hero, "make_bullets", |game| {
            game.held(hero, "silver_bullets") > 0
        })?;
        t.stand(hero, "attic")?;
        t.until(hero, "find_revolver", |game| {
            game.held(hero, "revolver") > 0
        })?;
        let at = t.game.room_of(hero).ok_or("no room")?;
        t.game.move_monster(dog, at);
        t.place(traitor, at);
        for foe in [Some(dog), None] {
            for _ in 0..400 {
                let gone = match foe {
                    Some(_) => t.game.living_monsters("dog").is_empty(),
                    None => t.game.party[traitor].dead,
                };
                if gone {
                    break;
                }
                t.shoot(hero, foe, traitor, "revolver")?;
            }
        }
        assert!(t.game.living_monsters("dog").is_empty(), "the dog lives");
        assert!(
            t.game.party[traitor].dead,
            "the wolf lives: {:?}",
            t.game.foes()
        );
        t.expect_winner(Winner::Heroes)?;
    }
    Ok(())
}

#[test]
fn the_dragon_falls_to_enough_wounds() -> TestResult {
    let mut t = table(15, 3, &["crypt", "catacombs"])?;
    let dragon = t.game.living_monsters("dragon")[0];
    let hero = t.hero(0)?;
    t.game.grant(hero, "spear");
    let at = t.game.monster_room(dragon).ok_or("no room")?;
    t.place(hero, at);
    t.fight_until(hero, dragon, Stat::Might, |game| game.is_over())?;
    t.expect_winner(Winner::Heroes)
}

#[test]
fn the_dead_rise_until_the_lord_falls() -> TestResult {
    for players in [3, 6] {
        let mut t = table(21, players, &["crypt", "graveyard", "gardens"])?;
        let traitor = t.traitor()?;
        assert!(t.game.party[traitor].dead);
        let zombies = t.game.living_monsters("zombie").len();
        assert!(zombies >= players, "{zombies}");
        let hero = t.hero(0)?;
        t.game.kill(hero);
        assert_eq!(t.game.living_monsters("zombie").len(), zombies + 1);
        let other = t.hero(0)?;
        t.game.grant(other, "medallion");
        let lord = t.game.living_monsters("zombie_lord")[0];
        let at = t.game.monster_room(lord).ok_or("no room")?;
        t.place(other, at);
        t.fight_until(other, lord, Stat::Might, |game| game.is_over())?;
        t.expect_winner(Winner::Heroes)?;
    }
    Ok(())
}

#[test]
fn a_tentacle_holds_what_it_beats() -> TestResult {
    for players in [3, 6] {
        let mut t = table(23, players, &[])?;
        assert_eq!(t.game.living_monsters("arm").len(), players);
        assert_eq!(t.game.living_monsters("sucker").len(), players);
        t.game.set_counter("head", 2);
        let hero = t.hero(0)?;
        let (area, pos) = t.game.room_of(hero).ok_or("no room")?;
        t.game.spawn_haunt_monster("head", area, pos, 1);
        let head = t.game.living_monsters("head")[0];
        t.fight_until(hero, head, Stat::Might, |game| game.is_over())?;
        t.expect_winner(Winner::Heroes)?;
    }
    Ok(())
}

#[test]
fn the_organ_drives_the_bats_off() -> TestResult {
    for players in [3, 6] {
        let mut t = table(24, players, &["attic", "chasm"])?;
        assert_eq!(t.game.living_monsters("bat").len(), 6);
        let hero = t.hero(0)?;
        t.stand(hero, "organ_room")?;
        t.until_counter(hero, "start_organ", "organ")?;
        t.until(hero, "play_organ", |game| game.is_over())?;
        t.expect_winner(Winner::Heroes)?;
    }
    Ok(())
}

#[test]
fn the_monster_burns_or_falls() -> TestResult {
    let mut t = table(29, 3, &["furnace_room", "tower"])?;
    let monster = t.game.living_monsters("monster")[0];
    let hero = t.hero(0)?;
    t.stand(hero, "furnace_room")?;
    let at = t.game.room_of(hero).ok_or("no room")?;
    t.game.move_monster(monster, at);
    t.act(hero, "light_torch")?;
    assert_eq!(t.game.held(hero, "torch"), 1);
    t.act(hero, "throw_torch")?;
    assert_eq!(t.game.held(hero, "torch"), 0);
    t.stand(hero, "tower")?;
    let tower = t.game.room_of(hero).ok_or("no room")?;
    t.game.move_monster(monster, tower);
    t.until(hero, "push_monster", |game| game.is_over())?;
    t.expect_winner(Winner::Heroes)
}

#[test]
fn a_spear_stakes_the_vampires() -> TestResult {
    let mut t = table(30, 3, &["crypt"])?;
    let hero = t.hero(0)?;
    t.game.grant(hero, "spear");
    for name in ["bride", "dracula"] {
        let vampire = t.game.living_monsters(name)[0];
        let at = t.game.monster_room(vampire).ok_or("no room")?;
        t.place(hero, at);
        for _ in 0..400 {
            if t.game.living_monsters(name).is_empty() {
                break;
            }
            t.shoot(hero, Some(vampire), hero, "spear")?;
        }
        let events = t.game.take_events();
        assert!(
            t.game.living_monsters(name).is_empty(),
            "{name} lives: dead {}, holds spear {}, foes {:?}, notices {:?}",
            t.game.party[hero].dead,
            t.game.held(hero, "spear"),
            t.game.foes(),
            events.iter().rev().take(6).collect::<Vec<_>>(),
        );
    }
    t.expect_winner(Winner::Heroes)
}

#[test]
fn jack_comes_back_until_the_curse_is_understood() -> TestResult {
    let mut t = table(48, 3, &["library"])?;
    let hero = t.hero(0)?;
    t.stand(hero, "library")?;
    t.until(hero, "find_weapon", |game| game.held(hero, "axe") > 0)?;
    let jack = t.game.living_monsters("jack")[0];
    let at = t.game.room_of(hero).ok_or("no room")?;
    t.game.move_monster(jack, at);
    for _ in 0..400 {
        if t.game.living_monsters("jack").is_empty() {
            break;
        }
        t.shoot(hero, Some(jack), hero, "axe")?;
    }
    assert!(!t.game.is_over());
    let traitor = t.traitor()?;
    t.game.active = traitor;
    let before = t.game.active;
    t.end_turn_of((before + 2) % 3);
    t.until(hero, "study_might", |game| game.counter("study") >= 3)?;
    for _ in 0..400 {
        if t.game.is_over() {
            break;
        }
        if t.game.living_monsters("jack").is_empty() {
            t.game.spawn_haunt_monster("jack", at.0, at.1, 1);
        }
        let jack = t.game.living_monsters("jack")[0];
        t.game.move_monster(jack, at);
        t.shoot(hero, Some(jack), hero, "axe")?;
    }
    t.expect_winner(Winner::Heroes)
}
