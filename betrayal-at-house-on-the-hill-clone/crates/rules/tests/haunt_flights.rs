//! The finer rules of haunts 28, 30, 31, 32, 34 and 35.

mod common;

use common::{Table, TestResult, table};
use data::{Area, Stat};
use rules::game::Foe;

fn offered(t: &mut Table, member: usize, id: &str) -> bool {
    t.game.active = member;
    t.game.haunt_actions().iter().any(|each| each.id == id)
}

/// Ends turns until it is the member's again.
fn round_to(t: &mut Table, member: usize) {
    for _ in 0..12 {
        let active = t.game.active;
        t.end_turn_of(active);
        if t.game.active == member {
            return;
        }
    }
}

fn strengthen(t: &mut Table, member: usize) {
    for stat in Stat::ALL {
        t.game.party[member].stats.get_mut(stat).adjust(8);
    }
}

#[test]
fn a_demon_takes_the_ring_and_keeps_it_when_stunned() -> TestResult {
    let mut t = table(28, 3, &["larder", "gardens", "crypt", "chapel"])?;
    let hero = t.hero(0)?;
    let lord = t.game.living_monsters("demon_lord")[0];
    let at = t.game.monster_room(lord).ok_or("no portal")?;
    let demon = t.game.living_monsters("demon_1")[0];
    t.game.grant(hero, "ring");
    t.place(hero, at);
    // Only the first of the Demons is left to go for it.
    t.game
        .monsters
        .retain(|each| each.monster.token == demon || each.monster.token == lord);
    for each in &mut t.game.monsters {
        if each.monster.token == demon {
            for (_, value) in &mut each.kind.stats {
                *value = 8;
            }
        } else {
            each.kind.attacks = false;
        }
    }
    let carried = |t: &Table| {
        t.game
            .monsters
            .iter()
            .any(|each| each.carried.iter().any(|item| item.id == "ring"))
    };
    for _ in 0..200 {
        if carried(&t) {
            break;
        }
        strengthen(&mut t, hero);
        t.place(hero, at);
        for stat in [Stat::Might, Stat::Speed] {
            t.game.party[hero].stats.get_mut(stat).adjust(-4);
        }
        let traitor = t.traitor()?;
        t.end_turn_of(traitor);
    }
    assert!(carried(&t));
    t.game.stun_monster(demon);
    assert!(carried(&t));
    Ok(())
}

#[test]
fn a_bound_demon_goes_where_it_is_sent() -> TestResult {
    let mut t = table(28, 3, &["larder", "gardens", "crypt", "chapel"])?;
    let hero = t.hero(0)?;
    let demon = t.game.living_monsters("demon_2")[0];
    t.game.grant(hero, "ring");
    let at = t.game.monster_room(demon).ok_or("no room")?;
    t.place(hero, at);
    t.fight_until(hero, demon, Stat::Sanity, |game| {
        game.monsters
            .iter()
            .any(|each| each.monster.token == demon && !each.kind.attacks)
    })?;
    for each in &mut t.game.monsters {
        each.monster = rules::monsters::Monster::new(each.monster.token);
    }
    let send = format!("demon_move:{demon}");
    t.act(hero, &send)?;
    assert_ne!(t.game.monster_room(demon), Some(at));
    Ok(())
}

#[test]
fn a_dominated_hero_loses_speed_and_in_the_end_turns() -> TestResult {
    let mut t = table(30, 3, &["crypt", "chapel"])?;
    let bride = t.game.living_monsters("bride")[0];
    let at = t.game.monster_room(bride).ok_or("no room")?;
    // The bride sways men.
    let man = t.game.heroes().into_iter().find(|&hero| {
        let id = &t.game.party[hero].id;
        t.game
            .data
            .characters
            .iter()
            .any(|each| &each.id == id && each.sex == data::CharacterSex::Male)
    });
    let Some(man) = man else {
        return Ok(());
    };
    t.game.monsters.retain(|each| each.monster.token == bride);
    for _ in 0..200 {
        if t.game.role(man) != rules::haunt::Role::Hero {
            break;
        }
        t.place(man, at);
        t.game.party[man].stats.get_mut(Stat::Sanity).adjust(-8);
        t.game.party[man].stats.get_mut(Stat::Might).adjust(8);
        let traitor = t.traitor()?;
        t.end_turn_of(traitor);
    }
    assert_ne!(t.game.role(man), rules::haunt::Role::Hero);
    Ok(())
}

#[test]
fn heroes_slow_each_other_as_the_house_flies() -> TestResult {
    let mut t = table(31, 3, &["tower", "collapsed_room"])?;
    let (first, second) = (t.hero(0)?, t.hero(1)?);
    let tower = t.game.house.find("tower").ok_or("no tower")?;
    t.place(second, tower);
    t.game.active = first;
    assert_eq!(t.game.leaving_surcharge(tower), 1);
    t.game.grant(first, "parachute");
    t.game.drop_at(tower, "parachute");
    t.place(first, tower);
    t.game.active = first;
    assert!(t.game.pick_up(&[0]).is_err());
    let collapsed = t.game.house.find("collapsed_room").ok_or("no room")?;
    assert!(
        t.game
            .fixtures
            .get(&collapsed)
            .is_some_and(|here| here.iter().all(|each| !t.game.in_force(each, first)))
    );
    t.act(first, "jump_sanity")?;
    if !t.game.escaped().contains(&first) {
        assert!(!offered(&mut t, first, "jump_knowledge"));
    }
    Ok(())
}

#[test]
fn the_house_is_torn_apart_and_the_air_burns() -> TestResult {
    let mut t = table(32, 3, &["library", "game_room", "tower", "chapel", "attic"])?;
    for gone in ["library", "game_room", "tower", "chapel", "attic"] {
        assert!(t.game.house.find(gone).is_none(), "{gone} is still there");
    }
    let organ = t.game.house.find("organ_room").ok_or("no organ")?;
    assert!(
        t.game
            .starting_rooms()
            .iter()
            .any(|&(area, pos)| area == organ.0 && pos.distance(organ.1) == 1)
    );
    let hero = t.hero(0)?;
    strengthen(&mut t, hero);
    let total = |t: &Table| -> u32 {
        Stat::ALL
            .iter()
            .filter_map(|&stat| t.game.party[hero].stats.get(stat).value())
            .sum()
    };
    let before = total(&t);
    for _ in 0..10 {
        round_to(&mut t, hero);
        if total(&t) < before {
            break;
        }
    }
    assert!(total(&t) < before);
    Ok(())
}

#[test]
fn a_key_in_the_gallery_takes_a_jump_and_one_in_the_vault_takes_opening_it() -> TestResult {
    let mut t = table(34, 4, &["ballroom", "gallery", "vault", "attic"])?;
    let hero = t.hero(0)?;
    t.stand(hero, "gallery")?;
    assert!(!offered(&mut t, hero, "take_key"));
    t.act(hero, "jump_for_key")?;
    assert_eq!(t.game.held(hero, "key"), 1);
    assert_eq!(t.game.room_of(hero), t.game.house.find("ballroom"));
    let other = t.hero(1)?;
    t.stand(other, "vault")?;
    assert!(!offered(&mut t, other, "take_key"));
    t.end_turn_of(other);
    assert_eq!(t.game.held(other, "key"), 0);
    let vault = t.game.house.find("vault").ok_or("no vault")?;
    t.game.place_token(vault, "vault_empty_token");
    t.stand(other, "vault")?;
    t.end_turn_of(other);
    assert_eq!(t.game.held(other, "key"), 1);
    Ok(())
}

#[test]
fn failing_to_get_the_key_in_the_attic_costs_might() -> TestResult {
    let mut t = table(34, 4, &["attic"])?;
    let hero = t.hero(0)?;
    t.stand(hero, "attic")?;
    for _ in 0..60 {
        strengthen(&mut t, hero);
        t.game.party[hero].stats.get_mut(Stat::Speed).adjust(-4);
        let might = t.game.party[hero].stats.get(Stat::Might).value();
        t.game.active = hero;
        t.game.moves_left = 4;
        if let Some(rt) = &mut t.game.rt {
            rt.acted_this_turn.clear();
        }
        t.game.do_haunt_action("take_key", &mut t.rng);
        // The roll is made on a card.
        t.clear();
        if t.game.held(hero, "key") > 0 {
            return Ok(());
        }
        if t.game.party[hero].stats.get(Stat::Might).value() < might {
            return Ok(());
        }
    }
    Err("neither got nor lost anything".into())
}

#[test]
fn the_toy_plane_flies_carries_and_is_knocked_down() -> TestResult {
    let mut t = table(35, 3, &["attic", "chasm", "gymnasium"])?;
    let heroes = t.game.heroes();
    let (pilot, other) = (heroes[0], heroes[1]);
    let traitor = t.traitor()?;
    assert!(t.game.has_state(traitor, "small"));
    t.game.monsters.clear();
    let gym = t.game.house.find("gymnasium").ok_or("no gym")?;
    assert!(
        t.game
            .fixtures
            .get(&gym)
            .is_some_and(|here| here.iter().all(|each| !t.game.in_force(each, pilot)))
    );
    t.stand(pilot, "attic")?;
    t.game.active = pilot;
    assert_eq!(t.game.leaving_surcharge(gym), 1);
    t.until(pilot, "find_plane", |game| {
        game.tokens
            .values()
            .flatten()
            .any(|each| each == "plane_token")
    })?;
    t.until(pilot, "start_plane", |game| game.has_state(pilot, "aboard"))?;
    // Grounded, nobody in it walks off, and others may climb in.
    assert!(t.game.has_state(pilot, "riding"));
    let attic = t.game.room_of(pilot).ok_or("no room")?;
    t.place(other, attic);
    assert!(offered(&mut t, other, "board_plane"));
    round_to(&mut t, pilot);
    assert!(!t.game.has_state(pilot, "riding"));
    assert_eq!(t.game.moves_left, 5);
    // In the air, only the Revolver and the Ring reach.
    t.game.active = traitor;
    assert!(!t.game.foes().contains(&Foe::Explorer(pilot)));
    assert!(offered(&mut t, pilot, &format!("pick_up:{other}")));
    t.place(traitor, attic);
    t.until(traitor, "swat_plane", |game| {
        !game.has_state(pilot, "aboard")
    })?;
    Ok(())
}

#[test]
fn what_is_gone_below_stays_gone() -> TestResult {
    let t = table(31, 3, &["mystic_elevator"])?;
    assert!(
        t.game
            .open_rooms()
            .iter()
            .all(|room| room.1 != Area::Basement)
    );
    Ok(())
}
