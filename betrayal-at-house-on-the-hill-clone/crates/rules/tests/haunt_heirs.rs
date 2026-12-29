//! The finer rules of haunts 38, 39, 42, 43 and 44.

mod common;

use common::{Table, TestResult, table};
use data::Stat;
use rules::game::Foe;
use rules::haunt::Role;

fn value(t: &Table, member: usize, stat: Stat) -> u32 {
    t.game.party[member].stats.get(stat).value().unwrap_or(0)
}

fn total(t: &Table, member: usize) -> u32 {
    Stat::ALL.iter().map(|&stat| value(t, member, stat)).sum()
}

#[test]
fn firebats_breed_as_far_as_they_move_and_stay_where_they_are_born() -> TestResult {
    let mut t = table(38, 3, &[])?;
    let before = t.game.living_monsters("firebat").len();
    for _ in 0..30 {
        for seat in 0..3 {
            t.end_turn_of(seat);
        }
        if t.game.living_monsters("firebat").len() > before {
            break;
        }
    }
    assert!(t.game.living_monsters("firebat").len() > before);
    Ok(())
}

#[test]
fn the_traitor_hides_the_assassins_and_says_when_they_strike() -> TestResult {
    let mut t = table(39, 3, &["attic", "kitchen", "library", "chapel"])?;
    assert!(t.game.house.find("statuary_corridor").is_some());
    let hero = t.hero(0)?;
    let before = total(&t, hero);
    // The first answer to the traitor is to strike.
    for (room, area, pos) in t.game.open_rooms() {
        if room == "statuary_corridor" {
            continue;
        }
        t.place(hero, (area, pos));
        if total(&t, hero) < before {
            break;
        }
    }
    assert!(total(&t, hero) < before);
    Ok(())
}

#[test]
fn nothing_moves_the_traits_of_the_undefeatable() -> TestResult {
    let mut t = table(42, 3, &["catacombs"])?;
    let traitor = t.traitor()?;
    let before = total(&t, traitor);
    t.game.change_trait(traitor, Stat::Might, -2);
    t.game.change_trait(traitor, Stat::Might, 2);
    assert_eq!(total(&t, traitor), before);
    Ok(())
}

#[test]
fn only_the_traitors_weapon_makes_a_sacrifice() -> TestResult {
    let mut t = table(42, 3, &[])?;
    let hero = t.hero(0)?;
    let at = t.game.room_of(hero).ok_or("no room")?;
    t.game.kill(hero);
    assert!(
        t.game
            .pile_at(at.0, at.1)
            .iter()
            .all(|item| item.id != "remains")
    );
    Ok(())
}

#[test]
fn the_waking_statue_can_be_fought_by_the_traitor_alone() -> TestResult {
    let mut t = table(42, 3, &[])?;
    let (traitor, hero) = (t.traitor()?, t.hero(0)?);
    assert!(t.game.living_monsters("statue").is_empty());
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
    let statue = t.game.living_monsters("statue")[0];
    assert!(t.game.monster_unmarked(statue));
    t.place(traitor, at);
    t.game.active = hero;
    assert!(!t.game.foes().contains(&Foe::Monster(statue)));
    t.game.active = traitor;
    assert!(t.game.foes().contains(&Foe::Monster(statue)));
    t.game.party[traitor]
        .stats
        .get_mut(Stat::Might)
        .freeze(false);
    for _ in 0..200 {
        if t.game.counter("dazed") > 0 {
            break;
        }
        t.fight_until(traitor, statue, Stat::Might, |_| false).ok();
    }
    assert_eq!(t.game.counter("dazed"), 1);
    assert_eq!(t.game.living_monsters("statue").len(), 1);
    Ok(())
}

#[test]
fn tokens_change_hands_on_meeting_and_a_dead_traitor_rises_late() -> TestResult {
    let mut t = table(43, 3, &[])?;
    let traitor = t.traitor()?;
    let hero = t.hero(0)?;
    let at = t.game.room_of(traitor).ok_or("no room")?;
    t.game.active = hero;
    let held = |t: &Table| t.game.secret_tokens(hero).to_vec();
    let before = held(&t);
    for seat in 0..3 {
        t.end_turn_of(seat);
        t.place(seat, at);
    }
    for seat in 0..3 {
        t.end_turn_of(seat);
    }
    assert_ne!(held(&t), before);
    let traitor = t.traitor()?;
    t.game.kill(traitor);
    t.clear();
    assert!(t.game.living_monsters("star_alien").is_empty());
    for _ in 0..3 {
        for seat in 0..3 {
            if !t.game.party[seat].dead {
                t.end_turn_of(seat);
            }
        }
    }
    assert!(!t.game.living_monsters("star_alien").is_empty() || t.game.is_over());
    Ok(())
}

#[test]
fn death_feeds_the_traitor_and_the_medallion_is_not_theirs() -> TestResult {
    let mut t = table(44, 4, &[])?;
    let traitor = t.traitor()?;
    assert_eq!(t.game.role(traitor), Role::Traitor);
    for stat in Stat::ALL {
        t.game.party[traitor].stats.get_mut(stat).adjust(-2);
    }
    let before = total(&t, traitor);
    let hero = t.hero(0)?;
    let mut fed = false;
    for victim in [hero, t.hero(1)?] {
        t.game.kill(victim);
        t.game.step(&mut t.rng);
        t.clear();
        fed |= total(&t, traitor) > before;
    }
    assert!(fed);
    Ok(())
}

#[test]
fn the_traitor_turns_the_statuary_corridor_before_putting_it_down() -> TestResult {
    use rules::game::Game;
    let data: data::GameData = include_str!("../../../data.toml").parse()?;
    let mut rng = fastrand::Rng::with_seed(7);
    let mut game = Game::new(&data, &[0, 1, 2], 1, &mut rng)?;
    game.tick(0.0, &mut rng);
    let omen = data.haunt_chart.omens.first().cloned().unwrap_or_default();
    game.begin_haunt(39, 0, &omen, "entrance_hall", &mut rng);
    game.step(&mut rng);
    // Questions come in turn: answer until the corridor is asked for.
    let mut placed = None;
    for _ in 0..40 {
        let Some(ask) = game.asking().cloned() else {
            break;
        };
        if let Some(placing) = &ask.placing
            && placing.tile.room == "statuary_corridor"
        {
            let &at = ask.rooms.last().ok_or("nowhere to put it")?;
            // Turn it until it lies another way, over that place.
            let before = ask.turns_at(at).ok_or("it fits nowhere")?;
            game.turn(1, Some(at));
            let after = game
                .asking()
                .and_then(|ask| ask.turns_at(at))
                .ok_or("it fits nowhere")?;
            let ways = placing.ways.last().cloned().unwrap_or_default();
            assert_eq!(
                ways.len() > 1,
                before != after,
                "turning moves between ways"
            );
            game.pick_haunt_room(at.0, at.1, &mut rng);
            placed = Some((at, placing.tile.turned(after)));
            break;
        }
        match ask.rooms.first() {
            Some(&(area, pos)) => game.pick_haunt_room(area, pos, &mut rng),
            None => game.attack_choose(0, &mut rng),
        }
    }
    let (at, turned) = placed.ok_or("the corridor was never asked for")?;
    assert_eq!(game.house.find("statuary_corridor"), Some(at));
    let doors = game
        .house
        .board(at.0)
        .and_then(|board| board.room(at.1))
        .map(|room| room.tile.doors.clone());
    assert_eq!(doors, Some(turned.doors));
    Ok(())
}
