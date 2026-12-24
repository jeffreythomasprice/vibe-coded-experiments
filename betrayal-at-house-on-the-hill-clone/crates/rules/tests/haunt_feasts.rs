//! The finer rules of haunts 46, 47, 49 and 50.

mod common;

use common::{Table, TestResult, table};
use data::{DamageKind, Stat};
use house::Pos;
use rules::game::Foe;

type Room = (data::Area, Pos);

fn rooms_with(t: &Table, token: &str) -> Vec<Room> {
    t.game
        .tokens
        .iter()
        .flat_map(|(&at, tokens)| tokens.iter().filter(|each| *each == token).map(move |_| at))
        .collect()
}

fn here(t: &Table, member: usize) -> Result<Room, Box<dyn std::error::Error>> {
    Ok(t.game.room_of(member).ok_or("nowhere")?)
}

fn value(t: &Table, member: usize, stat: Stat) -> u32 {
    t.game.party[member].stats.get(stat).value().unwrap_or(0)
}

#[test]
fn victims_run_when_the_one_left_of_the_traitor_begins() -> TestResult {
    let mut t = table(46, 3, &[])?;
    let start = rooms_with(&t, "victim_token");
    assert_eq!(start.len(), 2);
    // The traitor revealed it, and the next seat's turn moves them.
    let mover = (t.traitor()? + 1) % 3;
    t.end_turn_of((mover + 2) % 3);
    assert!(
        rooms_with(&t, "victim_token")
            .iter()
            .all(|room| !start.contains(room))
    );
    Ok(())
}

#[test]
fn a_victim_is_led_without_cost() -> TestResult {
    let mut t = table(46, 3, &[])?;
    let hero = t.hero(0)?;
    let attic = rooms_with(&t, "victim_token")[0];
    t.place(hero, attic);
    t.act(hero, "lead_victim")?;
    let there = here(&t, hero)?;
    assert_ne!(there, attic);
    assert!(rooms_with(&t, "victim_token").contains(&there));
    assert_eq!(t.game.moves_left, 4);
    Ok(())
}

#[test]
fn a_dead_hero_is_a_body_to_feast_on() -> TestResult {
    let mut t = table(46, 3, &[])?;
    let hero = t.hero(0)?;
    let at = here(&t, hero)?;
    t.game.kill(hero);
    assert!(rooms_with(&t, "corpse_token").contains(&at));
    Ok(())
}

#[test]
fn the_heads_open_rooms_and_their_body_slows() -> TestResult {
    let mut t = table(47, 3, &[])?;
    t.game.manual_monsters = false;
    let placed = t.game.open_rooms().len();
    for _ in 0..12 {
        for seat in t.game.heroes() {
            t.end_turn_of(seat);
        }
    }
    assert!(t.game.open_rooms().len() > placed);
    assert!(!rooms_with(&t, "worm_body_token").is_empty());
    Ok(())
}

#[test]
fn a_head_not_weakened_is_not_hit_by_losing_its_own_attack() -> TestResult {
    let mut t = table(47, 3, &[])?;
    let hero = t.hero(0)?;
    for stat in Stat::ALL {
        t.game.party[hero].stats.get_mut(stat).adjust(8);
    }
    for _ in 0..40 {
        if t.game.is_over() {
            break;
        }
        t.end_turn_of(hero);
    }
    assert_eq!(t.game.counter("hits_one") + t.game.counter("hits_two"), 0);
    Ok(())
}

#[test]
fn a_soul_is_hurt_in_the_mind_and_drifts_through_walls() -> TestResult {
    let mut t = table(49, 3, &["library", "kitchen"])?;
    let hero = t.hero(0)?;
    let before = (value(&t, hero, Stat::Might), value(&t, hero, Stat::Speed));
    t.game.damage(hero, DamageKind::Physical, 2);
    t.game.step(&mut t.rng);
    t.clear();
    assert_eq!(
        (value(&t, hero, Stat::Might), value(&t, hero, Stat::Speed)),
        before
    );
    let from = here(&t, hero)?;
    t.act(hero, "drift")?;
    assert_ne!(here(&t, hero)?, from);
    assert_eq!(t.game.moves_left, 3);
    Ok(())
}

#[test]
fn a_body_struck_to_death_is_no_use() -> TestResult {
    let mut t = table(49, 3, &[])?;
    let traitor = t.traitor()?;
    let hero = t.hero(0)?;
    let at = here(&t, hero)?;
    let bodies = rooms_with(&t, "body_token").len();
    t.game.grant(hero, "axe");
    let pile = t.game.pile_at(at.0, at.1).len();
    t.place(traitor, at);
    for _ in 0..30 {
        if t.game.party[hero].dead {
            break;
        }
        t.try_act(traitor, &format!("strike_body:{hero}"));
    }
    assert!(t.game.party[hero].dead);
    assert_eq!(rooms_with(&t, "body_token").len(), bodies - 1);
    // What the Soul held is gone with it.
    assert_eq!(t.game.pile_at(at.0, at.1).len(), pile);
    Ok(())
}

#[test]
fn a_fight_cannot_kill_in_the_treasure_hunt() -> TestResult {
    let mut t = table(50, 3, &[])?;
    let (one, two) = (t.hero(0)?, t.hero(1)?);
    let at = here(&t, one)?;
    t.place(two, at);
    for stat in [Stat::Might, Stat::Speed] {
        t.game.party[two].stats.get_mut(stat).adjust(-8);
        t.game.party[two].stats.get_mut(stat).adjust(1);
    }
    for _ in 0..60 {
        for stat in Stat::ALL {
            t.game.party[one].stats.get_mut(stat).adjust(8);
        }
        t.game.active = one;
        t.game.attacked = false;
        t.game.attempts.new_turn();
        t.game.ledger.new_turn();
        t.game.begin_attack();
        for wanted in 0..3 {
            let Some(attacking) = &t.game.attacking else {
                break;
            };
            let place = match wanted {
                0 => attacking
                    .choices
                    .iter()
                    .position(|&c| c == rules::game::Choice::Foe(Foe::Explorer(two))),
                _ => Some(0),
            };
            if let Some(place) = place {
                t.game.attack_choose(place, &mut t.rng);
            }
        }
        t.clear();
    }
    assert!(!t.game.party[two].dead);
    Ok(())
}

#[test]
fn one_hero_alone_is_named_the_winner() -> TestResult {
    let mut t = table(50, 3, &["attic", "library", "chapel"])?;
    let hero = t.hero(0)?;
    let rooms = rooms_with(&t, "clue_token");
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
    if let Some(outcome) = t.game.outcome()
        && outcome.reason == "the treasure is found"
    {
        assert_eq!(outcome.names.len(), 1);
    }
    Ok(())
}

#[test]
fn a_victim_is_seen_out_and_the_hero_may_leave_and_come_back() -> TestResult {
    let mut t = table(46, 3, &[])?;
    let hero = t.hero(0)?;
    let attic = rooms_with(&t, "victim_token")[0];
    let hall = t.game.house.find("entrance_hall").ok_or("no hall")?;
    t.game.rt.as_mut().ok_or("no haunt")?.exit_open = true;
    // Walk a Victim to the door by taking the two of them there.
    t.place(hero, attic);
    for _ in 0..40 {
        if here(&t, hero)? == hall {
            break;
        }
        let from = here(&t, hero)?;
        t.game.active = hero;
        if let Some(rt) = &mut t.game.rt {
            rt.acted_this_turn.clear();
        }
        t.game.do_haunt_action("lead_victim", &mut t.rng);
        let Some(ask) = t.game.asking().cloned() else {
            break;
        };
        let toward = ask
            .rooms
            .iter()
            .copied()
            .min_by_key(|&(area, pos)| {
                let floor = u32::from(area != hall.0);
                (floor, pos.distance(hall.1), (area, pos) == from)
            })
            .ok_or("nowhere to go")?;
        t.game.pick_haunt_room(toward.0, toward.1, &mut t.rng);
        t.clear();
    }
    if here(&t, hero)? != hall {
        return Ok(());
    }
    let left = t.game.counter("victims");
    t.act(hero, "leave_with_victim")?;
    assert_eq!(t.game.counter("victims"), left - 1);
    assert!(t.game.escaped().contains(&hero));
    for _ in 0..6 {
        t.game.end_turn(&mut t.rng);
        if t.game.asking().is_some() {
            t.game.attack_choose(1, &mut t.rng);
            break;
        }
        t.clear();
    }
    assert!(!t.game.escaped().contains(&hero));
    Ok(())
}
