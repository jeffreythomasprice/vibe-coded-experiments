//! Haunts 9, 12, 34, 39, 41, 43, 44 and 49.

mod common;

use common::{TestResult, table};
use data::Winner;
use rules::game::Foe;

#[test]
fn the_fiddler_is_defied() -> TestResult {
    for players in [3, 6] {
        let mut t = table(9, players, &[])?;
        assert!(t.game.traitor().is_none());
        let hero = t.game.heroes()[0];
        t.stand(hero, "pentagram_chamber")?;
        t.game.grant(hero, "holy_symbol");
        t.until(hero, "defy_fiddler", |game| game.is_over())?;
        t.expect_winner(Winner::Heroes)?;
    }
    Ok(())
}

#[test]
fn killing_every_twin_wins() -> TestResult {
    for players in [3, 6] {
        let mut t = table(12, players, &[])?;
        let twins = t.game.living_monsters("evil_twin");
        assert_eq!(twins.len(), players);
        for token in twins {
            assert!(t.game.monsters.iter().any(|e| e.twin_of.is_some()));
            t.game.kill_monster(token);
        }
        t.game.check_outcome();
        t.expect_winner(Winner::Heroes)?;
    }
    Ok(())
}

#[test]
fn collars_come_off_with_two_keys() -> TestResult {
    let mut t = table(34, 4, &[])?;
    let wearers = t.game.in_state("collared");
    assert_eq!(wearers.len(), 4);
    for wearer in wearers {
        if t.game.is_over() {
            break;
        }
        t.game.grant(wearer, "key");
        t.game.grant(wearer, "key");
        t.act(wearer, &format!("unlock:{wearer}"))?;
    }
    t.expect_winner(Winner::Heroes)
}

#[test]
fn the_heir_takes_the_throne() -> TestResult {
    let mut t = table(39, 3, &["attic", "kitchen", "library", "chapel"])?;
    t.clear();
    let hero = t.game.heroes()[1];
    t.game.grant(hero, "spear");
    t.game.grant(hero, "ring");
    t.stand(hero, "statuary_corridor")?;
    for other in t.game.heroes() {
        if !t.game.is_over() {
            t.game.grant(other, "spear");
            t.game.grant(other, "ring");
            t.stand(other, "statuary_corridor")?;
        }
    }
    t.expect_winner(Winner::Heroes)
}

#[test]
fn the_unseen_cannot_be_struck_bare_handed() -> TestResult {
    let mut t = table(41, 3, &[])?;
    let traitor = t.traitor()?;
    let hero = t.game.heroes()[0];
    assert!(t.game.has_state(traitor, "invisible"));
    let at = t.game.room_of(traitor).ok_or("no room")?;
    t.place(hero, at);
    t.until(hero, "grope", |game| {
        game.is_over() || game.party[traitor].dead
    })
    .ok();
    assert!(t.game.party[traitor].dead || t.game.party[hero].dead);
    Ok(())
}

#[test]
fn the_serum_ends_the_sickness() -> TestResult {
    let mut t = table(43, 3, &[])?;
    let hero = t.game.heroes()[0];
    t.stand(hero, "research_laboratory")?;
    t.until_counter(hero, "brew", "lab")?;
    for _ in 0..2 {
        t.game.grant(hero, "herbs");
        if t.game.held(hero, "serum") == 0 {
            t.act(hero, "add_herbs")?;
        }
    }
    assert!(t.game.held(hero, "serum") > 0);
    for other in t.game.heroes() {
        let at = t.game.room_of(hero).ok_or("no room")?;
        t.place(other, at);
        t.act(hero, &format!("inject:{other}"))?;
    }
    // A traitor still at large keeps the sickness going.
    assert!(!t.game.is_over());
    let traitor = t.traitor()?;
    t.game.kill(traitor);
    t.game.check_outcome();
    t.expect_winner(Winner::Heroes)
}

#[test]
fn enough_rituals_stop_the_ageing() -> TestResult {
    let rooms = ["crypt", "kitchen", "tower"];
    let mut t = table(44, 3, &rooms)?;
    for room in rooms {
        let hero = t.game.heroes()[0];
        t.stand(hero, room)?;
        let before = t.game.counter("ritual");
        t.until(hero, "ritual_sanity", |game| {
            game.counter("ritual") > before
        })?;
    }
    t.expect_winner(Winner::Heroes)
}

#[test]
fn the_spirit_falls_to_minds() -> TestResult {
    let mut t = table(49, 3, &[])?;
    assert_eq!(t.game.living_monsters("astral_spirit").len(), 1);
    for hero in t.game.heroes() {
        assert!(t.game.has_state(hero, "soul"));
    }
    t.game.set_counter("wisdom", 2);
    let spirit = t.game.living_monsters("astral_spirit")[0];
    let hero = t.game.heroes()[0];
    let at = t.game.monster_room(spirit).ok_or("no room")?;
    t.place(hero, at);
    t.fight_until_over(hero, spirit, data::Stat::Sanity)?;
    t.expect_winner(Winner::Heroes)
}

#[test]
fn the_unseen_are_never_offered_and_armed_heroes_go_for_them_anyway() -> TestResult {
    let mut t = table(41, 3, &[])?;
    let traitor = t.traitor()?;
    let hero = t.game.heroes()[0];
    let at = t.game.room_of(traitor).ok_or("no room")?;
    t.place(hero, at);
    t.game.grant(hero, "revolver");
    t.game.active = hero;
    t.game.attacked = false;
    assert!(!t.game.foes().contains(&Foe::Explorer(traitor)));
    let labels: Vec<String> = t
        .game
        .haunt_actions()
        .into_iter()
        .map(|each| each.label)
        .collect();
    assert!(
        labels
            .iter()
            .any(|label| label == "Grope with the Revolver"),
        "{labels:?}"
    );
    assert!(
        labels
            .iter()
            .any(|label| label == "Fire the Revolver into a room"),
        "{labels:?}"
    );
    Ok(())
}

#[test]
fn the_unseen_strike_openly_only_with_a_weapon_and_slow_nobody() -> TestResult {
    let mut t = table(41, 3, &[])?;
    let traitor = t.traitor()?;
    let hero = t.game.heroes()[0];
    let at = t.game.room_of(traitor).ok_or("no room")?;
    t.place(hero, at);
    t.game.active = traitor;
    t.game.attacked = false;
    assert_eq!(t.game.leaving_surcharge(at), 0, "the unseen are not slowed");
    assert!(!t.game.foes().contains(&Foe::Explorer(hero)));
    t.game.grant(traitor, "axe");
    assert!(t.game.foes().contains(&Foe::Explorer(hero)));
    t.game.active = hero;
    let others = t.game.heroes().len() - 1;
    assert!(
        t.game.leaving_surcharge(at) <= u32::try_from(others)?,
        "the unseen slow nobody"
    );
    Ok(())
}

#[test]
fn the_skull_is_asked_before_moving() -> TestResult {
    let mut t = table(41, 3, &[])?;
    let hero = t.game.heroes()[0];
    t.game.grant(hero, "skull_card");
    t.game.active = hero;
    let asks = |game: &rules::game::Game| {
        game.haunt_actions()
            .iter()
            .any(|each| each.id == "track_skull")
    };
    assert!(asks(&t.game));
    Ok(())
}

#[test]
fn groping_and_asking_the_board_are_rolled_for_on_a_card() -> TestResult {
    let mut t = table(41, 3, &[])?;
    let traitor = t.traitor()?;
    let hero = t.game.heroes()[0];
    // Somewhere the traitor is not.
    let away = t
        .game
        .build_room("kitchen", &mut t.rng)
        .ok_or("no kitchen")?;
    assert_ne!(t.game.room_of(traitor), Some(away));
    t.place(hero, away);
    t.game.grant(hero, "spirit_board_card");

    for (id, name) in [
        ("grope", "Grope for the traitor"),
        ("track_board", "Ask the Spirit Board"),
    ] {
        t.game.active = hero;
        t.game.attacked = false;
        if let Some(rt) = &mut t.game.rt {
            rt.acted_this_turn.clear();
        }
        t.game.take_events();
        t.game.do_haunt_action(id, &mut t.rng);
        let card = t.game.card.as_ref().ok_or("no roll card")?;
        assert_eq!(card.resolution.face().name, name);
        assert!(
            matches!(card.resolution.step(), cards::Step::Roll { .. }),
            "waits for the Roll button"
        );
        assert!(
            !t.game
                .take_events()
                .iter()
                .any(|event| matches!(event, rules::game::Event::Thrown(_))),
            "nothing is thrown before it is asked for"
        );
        t.game.answer(cards::Answer::Roll, &mut t.rng);
        assert!(
            t.game
                .take_events()
                .iter()
                .any(|event| matches!(event, rules::game::Event::Thrown(_))),
            "the dice are thrown on the card"
        );
        let notes = t
            .game
            .card
            .as_ref()
            .map(|card| card.resolution.notes().to_vec());
        assert!(
            id != "grope" || notes.is_some_and(|notes| notes.iter().any(|n| n.contains("nothing"))),
            "the card says what came of it"
        );
        t.clear();
    }
    Ok(())
}
