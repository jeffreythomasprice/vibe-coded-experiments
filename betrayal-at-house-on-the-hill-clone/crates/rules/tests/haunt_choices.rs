//! The finer rules of haunts 18 and 21 to 25, many of them choices a player makes.

mod common;

use cards::{Answer, Step};
use common::{Table, TestResult, table};
use data::{CardKind, Stat};

/// Ends the member's turn, leaving whatever it asks unanswered.
fn end(t: &mut Table, member: usize) {
    t.game.active = member;
    t.game.end_turn(&mut t.rng);
}

/// Rolls and puts away the cards that are open, leaving any question they bring unanswered.
fn roll_cards(t: &mut Table) {
    for _ in 0..10 {
        let (game, rng) = (&mut t.game, &mut t.rng);
        match game
            .card
            .as_ref()
            .map(|card| card.resolution.step().clone())
        {
            Some(Step::Roll { .. }) => game.answer(Answer::Roll, rng),
            Some(Step::Done) => game.dismiss(rng),
            _ => return,
        }
    }
}

fn prompt(t: &Table) -> String {
    t.game
        .asking()
        .map(|ask| ask.prompt.clone())
        .unwrap_or_default()
}

fn offered(t: &mut Table, member: usize, id: &str) -> bool {
    t.game.active = member;
    t.game.haunt_actions().iter().any(|each| each.id == id)
}

#[test]
fn the_fire_goes_where_the_player_ending_their_turn_says() -> TestResult {
    let mut t = table(18, 3, &["furnace_room", "chapel", "library", "gymnasium"])?;
    let traitor = t.traitor()?;
    assert_eq!(
        t.game.party[traitor].stats.get(Stat::Might).value(),
        Some(5)
    );
    let hero = t.hero(0)?;
    t.stand(hero, "furnace_room")?;
    t.until(hero, "overheat", |game| game.counter("furnace") == 1)?;
    t.stand(hero, "entrance_hall")?;
    for _ in 0..3 {
        if prompt(&t) != "Which room catches fire?" {
            end(&mut t, hero);
        }
    }
    assert_eq!(prompt(&t), "Which room catches fire?");
    let before = t.game.closed.len();
    let rooms = t.game.asking().map(|ask| ask.rooms.clone()).ok_or("none")?;
    assert!(rooms.len() > 1);
    let (area, pos) = rooms[1];
    t.game.pick_haunt_room(area, pos, &mut t.rng);
    assert!(t.game.closed.len() > before);
    assert!(t.game.closed.contains_key(&(area, pos)));
    Ok(())
}

#[test]
fn the_dead_heroes_player_moves_their_zombie() -> TestResult {
    let mut t = table(21, 3, &["crypt", "graveyard"])?;
    t.game.manual_monsters = true;
    let hero = t.hero(0)?;
    let before = t.game.living_monsters("zombie");
    t.game.kill(hero);
    let risen: Vec<u32> = t
        .game
        .living_monsters("zombie")
        .into_iter()
        .filter(|token| !before.contains(token))
        .collect();
    assert_eq!(risen.len(), 1);
    let other = t.hero(0)?;
    end(&mut t, other);
    let mut moved_by_owner = false;
    for _ in 0..40 {
        if let Some((token, _)) = t.game.current_monster()
            && token == risen[0]
        {
            moved_by_owner = t.game.asking().is_some_and(|ask| ask.chooser == hero);
            break;
        }
        if let Some(ask) = t.game.asking() {
            let done = ask.options.iter().position(|each| each.starts_with("Done"));
            t.game.attack_choose(done.unwrap_or(0), &mut t.rng);
        } else if t.game.card.is_some() {
            roll_cards(&mut t);
        } else {
            let active = t.game.active;
            end(&mut t, active);
        }
    }
    assert!(moved_by_owner);
    Ok(())
}

#[test]
fn a_hero_draws_three_items_and_keeps_one() -> TestResult {
    let mut t = table(21, 3, &["crypt"])?;
    let hero = t.hero(0)?;
    t.game.active = hero;
    let held = t.game.party[hero].inventory.items().len();
    t.game.draw_soon(hero, CardKind::Item);
    t.game.end_turn_soon();
    t.game.step(&mut t.rng);
    t.game.end_turn(&mut t.rng);
    let ask = t.game.asking().ok_or("nothing asked")?;
    assert_eq!(ask.options.len(), 3);
    t.game.attack_choose(1, &mut t.rng);
    assert_eq!(t.game.party[hero].inventory.items().len(), held + 1);
    Ok(())
}

#[test]
fn the_abyss_takes_the_rooms_each_player_picks() -> TestResult {
    let mut t = table(22, 3, &["chapel", "library", "crypt", "gymnasium"])?;
    let traitor = t.traitor()?;
    let mut asked = false;
    for _ in 0..6 {
        end(&mut t, traitor);
        roll_cards(&mut t);
        if prompt(&t).starts_with("Which room collapses?") {
            asked = true;
            break;
        }
        t.clear();
    }
    assert!(asked);
    assert_eq!(t.game.asking().map(|ask| ask.chooser), Some(traitor));
    assert_eq!(t.game.active, traitor, "the turn waits for the choice");
    let before = t.game.closed.len();
    t.clear();
    assert!(t.game.closed.len() > before);
    assert_ne!(t.game.active, traitor);
    Ok(())
}

#[test]
fn nothing_hands_over_the_crystal_ball() -> TestResult {
    let mut t = table(23, 3, &[])?;
    let hero = t.hero(0)?;
    t.game.active = hero;
    t.game.draw_soon(hero, CardKind::Omen);
    t.game.end_turn(&mut t.rng);
    t.clear();
    assert!(t.game.party[hero].inventory.items().len() <= 1);
    Ok(())
}

#[test]
fn a_grabbed_hero_has_no_use_of_items_and_a_blast_frees_them() -> TestResult {
    let mut t = table(23, 3, &[])?;
    let hero = t.hero(0)?;
    let sucker = t.game.living_monsters("sucker")[0];
    let at = t.game.monster_room(sucker).ok_or("no room")?;
    t.place(hero, at);
    for _ in 0..200 {
        if t.game.has_state(hero, "grabbed") {
            break;
        }
        for stat in Stat::ALL {
            t.game.party[hero].stats.get_mut(stat).adjust(-8);
        }
        t.game.active = hero;
        t.game.attacked = false;
        t.game.attempts.new_turn();
        t.game.begin_attack();
        let choose = |t: &mut Table| {
            if t.game.attacking.is_some() {
                t.game.attack_choose(0, &mut t.rng);
            }
        };
        choose(&mut t);
        choose(&mut t);
        choose(&mut t);
        t.clear();
    }
    assert!(t.game.has_state(hero, "grabbed"));
    t.game.grant(hero, "axe");
    assert!(t.game.ready_weapons(hero).is_empty());
    t.game.defeat_monster(sucker, None, None, 1);
    assert!(!t.game.has_state(hero, "grabbed"));
    Ok(())
}

#[test]
fn only_a_musician_plays_the_organ_the_easier_way() -> TestResult {
    let mut t = table(24, 6, &["organ_room"])?;
    t.game.set_counter("organ", 1);
    let mut ways = Vec::new();
    for hero in t.game.heroes() {
        t.stand(hero, "organ_room")?;
        let plain = offered(&mut t, hero, "play_organ");
        let music = offered(&mut t, hero, "play_organ_music");
        assert_ne!(plain, music);
        ways.push(music);
    }
    // Zoe is the second of the cast.
    assert!(ways.contains(&true) && ways.contains(&false));
    Ok(())
}

#[test]
fn a_clinging_bat_can_be_swatted_with_a_weapon() -> TestResult {
    let mut t = table(24, 3, &["attic", "chasm"])?;
    let hero = t.hero(0)?;
    t.game.grant(hero, "axe");
    let mut turn = t.game.active;
    for _ in 0..200 {
        if offered(&mut t, hero, "swat") {
            break;
        }
        end(&mut t, turn);
        t.clear();
        turn = t.game.active;
        let bats = t.game.living_monsters("bat");
        if let Some(at) = bats.first().and_then(|&bat| t.game.monster_room(bat)) {
            t.place(hero, at);
        }
        for stat in Stat::ALL {
            t.game.party[hero].stats.get_mut(stat).adjust(8);
        }
    }
    assert!(offered(&mut t, hero, "swat"));
    assert!(
        t.game
            .haunt_actions()
            .iter()
            .any(|each| each.id.starts_with("swat:"))
    );
    Ok(())
}

#[test]
fn any_room_may_be_searched_for_a_doll_and_clues_heard_again() -> TestResult {
    let mut t = table(25, 3, &["gymnasium"])?;
    let hero = t.hero(0)?;
    t.stand(hero, "gymnasium")?;
    assert!(offered(&mut t, hero, "search_doll"));
    assert!(offered(&mut t, hero, "hear_clue"));
    let traitor = t.traitor()?;
    assert!(!offered(&mut t, traitor, "search_doll"));
    Ok(())
}
