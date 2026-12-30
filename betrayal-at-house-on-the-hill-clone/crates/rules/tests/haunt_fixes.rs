//! The finer rules of haunts 1, 5, 8, 10, 12 and 15.

mod common;

use cards::{Answer, Step};
use common::{Table, TestResult, table};
use data::{DamageKind, Stat};

/// Rolls and puts away the cards that are open, leaving any question asked.
fn put_cards_away(t: &mut Table) {
    for _ in 0..60 {
        let (game, rng) = (&mut t.game, &mut t.rng);
        let Some(card) = &game.card else {
            // The dice of a fight or strike wait for their Roll button.
            if game.due_roller().is_some() {
                game.attack_choose(0, rng);
                continue;
            }
            return;
        };
        match card.resolution.step().clone() {
            Step::Roll { .. } => game.answer(Answer::Roll, rng),
            Step::Done => game.dismiss(rng),
            Step::Split { amount, .. } => game.answer(Answer::Split(amount / 2), rng),
            _ => game.answer(Answer::Nowhere, rng),
        }
    }
}

/// Plays on from the end of the member's turn without answering anything.
fn pass(t: &mut Table, member: usize) {
    t.game.active = member;
    t.game.end_turn(&mut t.rng);
}

/// Plays on until the monsters are being moved, and the game's own have rolled and moved,
/// so that a player's are the next thing asked about.
fn to_monsters_asked(t: &mut Table) {
    to_monsters(t);
    for _ in 0..60 {
        if t.game.asking().is_some() || !t.game.moving_monsters() {
            return;
        }
        if t.game.due_roller().is_some() {
            t.game.attack_choose(0, &mut t.rng);
        } else if t.game.card.is_some() {
            put_cards_away(t);
        } else {
            t.game.advance(&mut t.rng);
        }
    }
}

/// Plays on until the monsters are being moved.
fn to_monsters(t: &mut Table) {
    for _ in 0..8 {
        if t.game.moving_monsters() {
            return;
        }
        let active = t.game.active;
        pass(t, active);
        // Whatever the turn's end brought up is put away, short of the monsters' own.
        if !t.game.moving_monsters() {
            t.clear();
        }
    }
}

fn traits(t: &Table, member: usize) -> u32 {
    Stat::ALL
        .iter()
        .filter_map(|&stat| t.game.party[member].stats.get(stat).value())
        .sum()
}

#[test]
fn the_girl_is_taken_in_by_whoever_enters_first() -> TestResult {
    let mut t = table(1, 3, &["library", "chapel", "gymnasium"])?;
    let at = t
        .game
        .tokens
        .iter()
        .find(|(_, tokens)| tokens.iter().any(|token| token == "girl_token"))
        .map(|(&at, _)| at)
        .ok_or("no Girl")?;
    let hero = t.hero(0)?;
    t.place(hero, at);
    assert_eq!(t.game.held(hero, "girl"), 1);
    assert!(!t.game.tokens[&at].iter().any(|token| token == "girl_token"));
    Ok(())
}

#[test]
fn the_mummy_is_banished_with_the_book_held_by_a_companion() -> TestResult {
    let mut t = table(1, 3, &["library"])?;
    let (hero, bearer) = (t.hero(0)?, t.hero(1)?);
    t.game.set_counter("spell", 1);
    t.game.grant(bearer, "book");
    t.stand(hero, "library")?;
    t.stand(bearer, "library")?;
    let mummy = t.game.living_monsters("mummy")[0];
    let at = t.game.room_of(hero).ok_or("no room")?;
    t.game.move_monster(mummy, at);
    t.fight_until_over(hero, mummy, Stat::Sanity)?;
    t.expect_winner(data::Winner::Heroes)
}

#[test]
fn the_mummy_must_attack_and_may_slip_through_a_passage() -> TestResult {
    let mut t = table(1, 3, &["library", "chapel"])?;
    t.game.manual_monsters = true;
    let hero = t.hero(0)?;
    t.stand(hero, "library")?;
    let mummy = t.game.living_monsters("mummy")[0];
    let at = t.game.room_of(hero).ok_or("no room")?;
    t.game.move_monster(mummy, at);
    to_monsters(&mut t);
    put_cards_away(&mut t);
    let ask = t.game.asking().ok_or("nothing asked")?;
    assert!(ask.options.iter().any(|each| each.starts_with("Attack ")));
    assert!(!ask.options.iter().any(|each| each.starts_with("Done")));
    t.clear();

    for each in &mut t.game.monsters {
        each.kind.fixed_moves = Some(1);
    }
    let away = t.game.house.find("entrance_hall").ok_or("no hall")?;
    t.game.move_monster(mummy, away);
    to_monsters(&mut t);
    put_cards_away(&mut t);
    let rooms = t.game.asking().ok_or("no second turn")?.rooms.len();
    assert_eq!(rooms, t.game.open_rooms().len() - 1);
    Ok(())
}

#[test]
fn a_monsters_moves_are_rolled_for_on_a_card_before_it_is_moved() -> TestResult {
    let mut t = table(1, 3, &["library", "chapel"])?;
    t.game.manual_monsters = true;
    let hero = t.hero(0)?;
    t.stand(hero, "library")?;
    let mummy = t.game.living_monsters("mummy")[0];
    let away = t.game.house.find("entrance_hall").ok_or("no hall")?;
    t.game.move_monster(mummy, away);
    to_monsters(&mut t);
    let card = t.game.card.as_ref().ok_or("no roll card for the monster")?;
    assert_eq!(card.resolution.face().name, "Monster moves");
    assert!(matches!(card.resolution.step(), Step::Roll { .. }));
    assert!(
        t.game.asking().is_none(),
        "nothing is asked before it is rolled"
    );
    assert!(t.game.current_monster().is_none());
    t.game.take_events();
    t.game.answer(Answer::Roll, &mut t.rng);
    assert!(
        t.game
            .take_events()
            .iter()
            .any(|event| matches!(event, rules::game::Event::Thrown(_))),
        "the dice are thrown on the card"
    );
    put_cards_away(&mut t);
    let (token, left) = t.game.current_monster().ok_or("the monster is not moved")?;
    assert_eq!(token, mummy);
    assert!(left >= 1);
    assert!(t.game.asking().is_some(), "now its player is asked");
    Ok(())
}

#[test]
fn a_werewolf_takes_half_the_damage_and_cannot_ride_the_elevator() -> TestResult {
    let mut t = table(5, 3, &["mystic_elevator"])?;
    // The points of the change are still to be spent.
    t.game.advance(&mut t.rng);
    t.clear();
    let traitor = t.traitor()?;
    for stat in Stat::ALL {
        t.game.party[traitor].stats.get_mut(stat).adjust(8);
    }
    t.game.damage(traitor, DamageKind::Physical, 5);
    t.game.advance(&mut t.rng);
    let step = t
        .game
        .card
        .as_ref()
        .map(|card| card.resolution.step().clone());
    assert!(
        matches!(step, Some(cards::Step::Split { amount: 3, .. })),
        "{step:?}"
    );
    t.clear();
    t.stand(traitor, "mystic_elevator")?;
    t.game.active = traitor;
    assert!(t.game.usable_fixtures().is_empty());
    Ok(())
}

#[test]
fn the_traitor_chooses_where_the_banshee_goes() -> TestResult {
    let mut t = table(8, 3, &["library", "chapel"])?;
    let traitor = t.traitor()?;
    for _ in 0..20 {
        pass(&mut t, traitor);
        if t.game.asking().is_some_and(|ask| ask.key == "banshee_go") {
            assert_eq!(t.game.asking().map(|ask| ask.chooser), Some(traitor));
            return Ok(());
        }
        put_cards_away(&mut t);
        if t.game.asking().is_some_and(|ask| ask.key == "banshee_go") {
            assert_eq!(t.game.asking().map(|ask| ask.chooser), Some(traitor));
            return Ok(());
        }
        t.clear();
    }
    Err("never asked".into())
}

#[test]
fn a_zombie_that_sees_a_hero_has_to_go_for_them() -> TestResult {
    let mut t = table(10, 3, &[])?;
    t.game.manual_monsters = true;
    let hall = t.game.house.find("entrance_hall").ok_or("no hall")?;
    let stairs = t.game.house.find("grand_staircase").ok_or("no stairs")?;
    let foyer = t.game.house.find("foyer").ok_or("no foyer")?;
    for hero in t.game.heroes() {
        t.place(hero, hall);
    }
    let zombie = t.game.living_monsters("zombie")[0];
    t.game.monsters.retain(|each| each.monster.token == zombie);
    t.game.move_monster(zombie, stairs);
    for each in &mut t.game.monsters {
        each.kind.fixed_moves = Some(1);
    }
    to_monsters(&mut t);
    let ask = t.game.asking().ok_or("nothing asked")?;
    assert_eq!(ask.rooms, vec![foyer]);
    assert!(!ask.options.iter().any(|each| each.starts_with("Done")));
    Ok(())
}

#[test]
fn a_dead_player_moves_their_twin() -> TestResult {
    let mut t = table(12, 3, &[])?;
    t.game.manual_monsters = true;
    t.game.kill(2);
    t.clear();
    to_monsters_asked(&mut t);
    assert_eq!(t.game.asking().map(|ask| ask.chooser), Some(2));
    Ok(())
}

#[test]
fn the_crystal_ball_is_asked_for_and_without_it_every_trait_wears() -> TestResult {
    let mut t = table(12, 3, &["library"])?;
    let (hero, holder) = (t.hero(0)?, t.hero(1)?);
    t.game.grant(holder, "crystal_ball");
    t.stand(hero, "library")?;
    t.stand(holder, "library")?;
    t.act(hero, &format!("borrow:{holder}"))?;
    assert_eq!(t.game.held(hero, "crystal_ball"), 1);

    let own = t
        .game
        .monsters
        .iter()
        .find(|each| each.twin_of.as_ref() == Some(&t.game.party[holder].id))
        .map(|each| each.monster.token)
        .ok_or("no twin")?;
    let at = t.game.room_of(holder).ok_or("no room")?;
    t.game.move_monster(own, at);
    for stat in Stat::ALL {
        t.game.party[holder].stats.get_mut(stat).adjust(8);
    }
    let before = traits(&t, holder);
    t.fight_until(holder, own, Stat::Might, |game| game.attacked)?;
    assert!(traits(&t, holder) < before);
    Ok(())
}

#[test]
fn the_shield_keeps_off_the_furnace_and_the_armor_takes_a_turn() -> TestResult {
    let mut t = table(15, 3, &["furnace_room", "library"])?;
    let (hero, other) = (t.hero(0)?, t.hero(1)?);
    t.game.grant(hero, "shield");
    t.stand(hero, "furnace_room")?;
    let before = traits(&t, hero);
    t.end_turn_of(hero);
    assert_eq!(traits(&t, hero), before);

    t.game.grant(other, "antique_armor");
    t.stand(other, "library")?;
    t.act(other, "don_armor")?;
    assert!(t.game.has_state(other, "armored"));
    Ok(())
}

#[test]
fn items_can_be_thrown_to_the_dragons_fire() -> TestResult {
    let mut t = table(15, 3, &["library"])?;
    let (hero, traitor) = (t.hero(0)?, t.traitor()?);
    for _ in 0..40 {
        if !t.game.party[hero].inventory.holds("axe") {
            t.game.grant(hero, "axe");
        }
        for stat in Stat::ALL {
            t.game.party[hero].stats.get_mut(stat).adjust(8);
        }
        t.stand(hero, "library")?;
        let dragon = t.game.living_monsters("dragon")[0];
        let at = t.game.room_of(hero).ok_or("no room")?;
        t.game.move_monster(dragon, at);
        pass(&mut t, traitor);
        put_cards_away(&mut t);
        if t.game
            .asking()
            .is_some_and(|ask| ask.key.starts_with("burn:"))
        {
            t.clear();
            assert!(!t.game.party[hero].inventory.holds("axe"));
            return Ok(());
        }
        t.clear();
    }
    Err("never burned".into())
}
