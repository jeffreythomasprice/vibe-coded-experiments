//! Choices of haunts 3, 24, 26, 47, 48 and 50 that a player makes, not the dice.

mod common;

use cards::{Answer, Step};
use common::{Table, TestResult, table};
use data::{Area, GameData, Stat};
use house::Pos;
use rules::game::Game;

type Room = (Area, Pos);

/// Basement rooms, to stand around the chamber.
const CELLAR: [&str; 11] = [
    "catacombs",
    "crypt",
    "wine_cellar",
    "storeroom",
    "larder",
    "underground_lake",
    "furnace_room",
    "junk_room",
    "servants_quarters",
    "vault",
    "pentagram_chamber",
];

/// A game of `players` with these rooms built, the members put where `place` says, then the
/// haunt begun with nothing answered.
fn raw_table(
    number: u32,
    players: usize,
    rooms: &[&str],
    stand_in: &[(&str, std::ops::Range<usize>)],
) -> Result<Table, Box<dyn std::error::Error>> {
    let data: GameData = include_str!("../../../data.toml").parse()?;
    let mut rng = fastrand::Rng::with_seed(u64::from(number) * 77 + players as u64);
    let chosen: Vec<usize> = (0..players).collect();
    let mut game = Game::new(&data, &chosen, 1, &mut rng)?;
    game.tick(0.0, &mut rng);
    for room in rooms {
        if *room == "pentagram_chamber" {
            // Where the most rooms are beside it.
            let places = game.places_for_room(room, &mut rng);
            let crowded = places
                .iter()
                .copied()
                .max_by_key(|&(area, pos)| {
                    [(1, 0), (-1, 0), (0, 1), (0, -1)]
                        .into_iter()
                        .filter(|&(dx, dy)| {
                            game.house.board(area).is_some_and(|board| {
                                board
                                    .room(Pos {
                                        x: pos.x + dx,
                                        y: pos.y + dy,
                                    })
                                    .is_some()
                            })
                        })
                        .count()
                })
                .ok_or("nowhere for the chamber")?;
            game.build_room_at(room, crowded, &mut rng);
            continue;
        }
        game.build_room(room, &mut rng)
            .ok_or_else(|| format!("{room} does not fit"))?;
    }
    for (room, members) in stand_in {
        let at = game.house.find(room).ok_or("no such room")?;
        for member in members.clone() {
            game.place_explorer(member, at, &mut rng);
        }
    }
    let omen = data.haunt_chart.omens.first().cloned().unwrap_or_default();
    game.begin_haunt(number, 0, &omen, "entrance_hall", &mut rng);
    game.step(&mut rng);
    Ok(Table { game, rng })
}

fn asked(t: &Table) -> Result<rules::game::Ask, Box<dyn std::error::Error>> {
    Ok(t.game.asking().cloned().ok_or("nothing is asked")?)
}

/// Makes it the member's turn, fresh, and well.
fn ready(t: &mut Table, member: usize) {
    for stat in Stat::ALL {
        t.game.party[member].stats.get_mut(stat).adjust(8);
    }
    t.game.active = member;
    t.game.moves_left = 4;
    t.game.attacked = false;
    t.game.attempts.new_turn();
    t.game.ledger.new_turn();
    if let Some(rt) = &mut t.game.rt {
        rt.acted_this_turn.clear();
    }
}

fn pick(t: &mut Table, at: Room) {
    t.game.pick_haunt_room(at.0, at.1, &mut t.rng);
}

#[test]
fn each_explorer_in_the_chamber_picks_the_room_next_door_before_the_rats_go_down() -> TestResult {
    let mut t = raw_table(26, 3, &CELLAR, &[("pentagram_chamber", 0..3)])?;
    let chamber = t.game.house.find("pentagram_chamber").ok_or("no chamber")?;
    let beside = t.game.rooms_beside(chamber, true);
    assert!(beside.len() > 1);
    assert!(t.game.living_monsters("rat").is_empty());
    let mut moved = Vec::new();
    for _ in 0..3 {
        let ask = asked(&t)?;
        assert!(!ask.secret);
        assert_eq!(ask.rooms, beside);
        // The explorer's own player picks, the last of the beside rooms for each.
        let to = *ask.rooms.last().ok_or("no rooms")?;
        moved.push((ask.chooser, to));
        pick(&mut t, to);
        assert!(t.game.living_monsters("rat").is_empty() || moved.len() == 3);
    }
    let choosers: Vec<usize> = moved.iter().map(|each| each.0).collect();
    assert_eq!(choosers, vec![0, 1, 2]);
    for (member, to) in moved {
        assert_eq!(t.game.room_of(member), Some(to));
    }
    Ok(())
}

#[test]
fn the_traitor_picks_where_each_rat_goes_when_there_are_fewer_rats_than_rooms() -> TestResult {
    let rooms = [
        "chapel",
        "library",
        "kitchen",
        "attic",
        "gymnasium",
        "dining_room",
        "bedroom",
        "crypt",
        "graveyard",
        "gardens",
        "patio",
    ];
    let mut t = raw_table(26, 3, &rooms, &[])?;
    let traitor = t.traitor()?;
    let mut places = Vec::new();
    for _ in 0..6 {
        let ask = asked(&t)?;
        assert_eq!(ask.chooser, traitor);
        assert!(!ask.secret);
        assert!(ask.rooms.len() > 6 - places.len());
        let to = *ask.rooms.last().ok_or("no rooms")?;
        // Each room gets at most one.
        assert!(!places.contains(&to));
        places.push(to);
        pick(&mut t, to);
    }
    assert!(t.game.asking().is_none());
    assert_eq!(t.game.living_monsters("rat").len(), 6);
    for to in places {
        let here = t
            .game
            .living_monsters("rat")
            .into_iter()
            .filter(|&rat| t.game.monster_room(rat) == Some(to))
            .count();
        assert_eq!(here, 1);
    }
    Ok(())
}

#[test]
fn the_traitor_doubles_the_rats_up_where_they_choose() -> TestResult {
    let mut t = raw_table(26, 3, &["chapel", "library", "kitchen", "attic"], &[])?;
    let traitor = t.traitor()?;
    let eligible = asked(&t)?.rooms;
    // One goes in each room, and the traitor says where the rest do.
    let placed = t.game.living_monsters("rat").len();
    assert_eq!(placed, eligible.len());
    let mut owed = 6 - placed;
    assert!(owed > 0);
    let target = eligible[0];
    while owed > 0 {
        let ask = asked(&t)?;
        assert_eq!(ask.chooser, traitor);
        pick(&mut t, target);
        owed -= 1;
    }
    let at_target = t
        .game
        .living_monsters("rat")
        .into_iter()
        .filter(|&rat| t.game.monster_room(rat) == Some(target))
        .count();
    assert_eq!(at_target, 1 + (6 - placed));
    assert!(t.game.asking().is_none());
    Ok(())
}

#[test]
fn the_ritual_rat_goes_where_the_traitor_says() -> TestResult {
    let mut t = raw_table(26, 3, &CELLAR, &[])?;
    t.clear();
    let traitor = t.traitor()?;
    let chamber = t.game.house.find("pentagram_chamber").ok_or("no chamber")?;
    let beside = t.game.rooms_beside(chamber, true);
    assert!(beside.len() > 1);
    let rats = t.game.living_monsters("rat");
    for rat in rats.into_iter().take(1) {
        t.game.kill_monster(rat);
    }
    t.stand(traitor, "pentagram_chamber")?;
    let before = t.game.living_monsters("rat").len();
    // The ritual may fail its roll: go on until a Rat is called.
    for _ in 0..100 {
        if t.game.asking().is_some() {
            break;
        }
        ready(&mut t, traitor);
        if t.game
            .haunt_actions()
            .iter()
            .any(|each| each.id == "ritual")
        {
            t.game.do_haunt_action("ritual", &mut t.rng);
            // Roll for it, and put the card away, but leave what is asked.
            for _ in 0..10 {
                let Some(card) = &t.game.card else { break };
                match card.resolution.step().clone() {
                    Step::Roll { .. } => t.game.answer(Answer::Roll, &mut t.rng),
                    Step::Done => t.game.dismiss(&mut t.rng),
                    _ => t.game.answer(Answer::Nowhere, &mut t.rng),
                }
            }
        }
    }
    let ask = asked(&t)?;
    assert_eq!(ask.chooser, traitor);
    assert_eq!(ask.rooms, beside);
    let to = *ask.rooms.last().ok_or("no rooms")?;
    pick(&mut t, to);
    assert_eq!(t.game.living_monsters("rat").len(), before + 1);
    assert!(
        t.game
            .living_monsters("rat")
            .into_iter()
            .any(|rat| t.game.monster_room(rat) == Some(to))
    );
    Ok(())
}

#[test]
fn the_hero_scared_by_jack_picks_which_traits_lose_a_point() -> TestResult {
    let mut t = table(48, 3, &[])?;
    let hero = t.hero(0)?;
    let value = |t: &Table, stat| t.game.party[hero].stats.get(stat).value().unwrap_or(0);
    for stat in [Stat::Might, Stat::Knowledge] {
        t.game.party[hero].stats.get_mut(stat).adjust(8);
    }
    t.game.party[hero].stats.get_mut(Stat::Sanity).to_lowest();
    for _ in 0..80 {
        // The hero stands with Jack as their turn begins.
        for seat in 0..3 {
            if let (Some(&jack), Some(at)) =
                (t.game.living_monsters("jack").first(), t.game.room_of(hero))
            {
                t.game.move_monster(jack, at);
            }
            t.game.active = seat;
            t.game.end_turn(&mut t.rng);
            // Roll what is put to them, until the question comes.
            for _ in 0..20 {
                if t.game.asking().is_some() {
                    break;
                }
                let Some(card) = &t.game.card else {
                    // The dice of Jack's strike wait for their Roll button.
                    if t.game.due_roller().is_some() {
                        t.game.attack_choose(0, &mut t.rng);
                        continue;
                    }
                    break;
                };
                match card.resolution.step() {
                    Step::Roll { .. } => t.game.answer(Answer::Roll, &mut t.rng),
                    Step::Done => t.game.dismiss(&mut t.rng),
                    _ => t.clear(),
                }
            }
            if t.game.asking().is_some() {
                break;
            }
        }
        if t.game.asking().is_some() {
            break;
        }
    }
    let ask = asked(&t)?;
    assert_eq!(ask.chooser, hero);
    assert!(!ask.secret);
    assert_eq!(
        ask.options,
        [
            "Sanity and Might",
            "Sanity and Speed",
            "Knowledge and Might",
            "Knowledge and Speed"
        ]
        .iter()
        .map(|each| each.to_string())
        .collect::<Vec<_>>()
    );
    let (k, m) = (value(&t, Stat::Knowledge), value(&t, Stat::Might));
    t.game.attack_choose(2, &mut t.rng);
    assert_eq!(value(&t, Stat::Knowledge) + 1, k);
    assert_eq!(value(&t, Stat::Might) + 1, m);
    Ok(())
}

/// Rolls the card that is open and puts it away, leaving whatever the haunt asks.
fn settle_card(t: &mut Table) {
    for _ in 0..10 {
        let Some(card) = &t.game.card else { break };
        match card.resolution.step().clone() {
            Step::Roll { .. } => t.game.answer(Answer::Roll, &mut t.rng),
            Step::Done => t.game.dismiss(&mut t.rng),
            _ => t.game.answer(Answer::Nowhere, &mut t.rng),
        }
    }
}

#[test]
fn the_puzzle_box_takes_the_two_hidden_clues_its_finder_picks() -> TestResult {
    // The box's roll is the dice's: try other throws until it is solved.
    for burn in 0..40 {
        if puzzle_box(burn)? {
            return Ok(());
        }
    }
    Err("the puzzle box was never solved".into())
}

/// Plays to the puzzle box; `false` if the roll to solve it failed.
fn puzzle_box(burn: usize) -> Result<bool, Box<dyn std::error::Error>> {
    let mut t = table(50, 6, &[])?;
    // As many rooms as can be had, each with a clue.
    let ids: Vec<String> = t
        .game
        .data
        .rooms
        .iter()
        .filter(|room| room.card.is_some() && room.start.is_none())
        .map(|room| room.id.clone())
        .collect();
    let mut built = 0;
    for id in ids {
        if built < 20 && t.game.build_room(&id, &mut t.rng).is_some() {
            t.game.step(&mut t.rng);
            built += 1;
        }
    }
    t.clear();
    for _ in 0..burn {
        t.rng.u32(..);
    }
    let heroes = t.game.heroes();
    let symbols: Vec<Room> = t
        .game
        .open_rooms()
        .into_iter()
        .filter(|(id, ..)| t.game.room_cards.get(id).copied().flatten().is_some())
        .map(|(_, area, pos)| (area, pos))
        .collect();
    assert!(symbols.len() >= 5);
    // Search every room until one has the box.
    let mut hero = heroes[0];
    'rooms: for (number, &at) in symbols.iter().enumerate() {
        // Each takes a turn, so that no one has clues enough to find the treasure.
        hero = heroes[number % heroes.len()];
        if t.game.party[hero].dead || t.game.is_over() {
            continue;
        }
        for stat in [Stat::Might, Stat::Speed, Stat::Sanity] {
            t.game.party[hero].stats.get_mut(stat).adjust(8);
        }
        t.game.party[hero]
            .stats
            .get_mut(Stat::Knowledge)
            .to_lowest();
        t.place(hero, at);
        for _ in 0..8 {
            t.game.active = hero;
            t.game.moves_left = 4;
            t.game.attempts.new_turn();
            t.game.ledger.new_turn();
            if let Some(rt) = &mut t.game.rt {
                rt.acted_this_turn.clear();
            }
            if !t
                .game
                .haunt_actions()
                .iter()
                .any(|each| each.id == "search_treasure")
            {
                break;
            }
            t.game.do_haunt_action("search_treasure", &mut t.rng);
            settle_card(&mut t);
            if t.game
                .asking()
                .is_some_and(|ask| ask.prompt.starts_with("A puzzle box"))
            {
                break 'rooms;
            }
            // Some other question, or a collapse: answer and go on.
            t.clear();
        }
    }
    if !t
        .game
        .asking()
        .is_some_and(|ask| ask.prompt.starts_with("A puzzle box"))
        || t.game.is_over()
    {
        return Ok(false);
    }
    // Try it.
    t.game.attack_choose(1, &mut t.rng);
    settle_card(&mut t);
    let Some(ask) = t.game.asking().cloned() else {
        return Ok(false);
    };
    if !ask.prompt.starts_with("Take a hidden clue") {
        return Ok(false);
    }
    assert_eq!(ask.chooser, hero);
    assert!(!ask.secret);
    assert!(!ask.rooms.contains(&t.game.room_of(hero).ok_or("nowhere")?));
    let first = ask.rooms.clone();
    let chosen = first[first.len() - 1];
    pick(&mut t, chosen);
    // What the clue itself asks comes first.
    for _ in 0..10 {
        settle_card(&mut t);
        match t.game.asking().cloned() {
            Some(ask) if !ask.prompt.starts_with("Take a hidden") => match ask.rooms.first() {
                Some(&at) => pick(&mut t, at),
                None => t.game.attack_choose(0, &mut t.rng),
            },
            _ => break,
        }
    }
    let Some(second) = t.game.asking().cloned() else {
        return Ok(false);
    };
    assert_eq!(second.chooser, hero);
    assert_eq!(second.rooms.len(), first.len() - 1);
    assert!(!second.rooms.contains(&chosen));
    pick(&mut t, second.rooms[0]);
    assert!(
        t.game
            .asking()
            .is_none_or(|ask| !ask.prompt.starts_with("Take a hidden clue"))
    );
    Ok(true)
}

/// Ends turns round the table until the question has this start, answering others.
/// Rolls and puts away the cards that are open, leaving any question asked.
fn put_cards_away(t: &mut Table) {
    for _ in 0..60 {
        let (game, rng) = (&mut t.game, &mut t.rng);
        let Some(card) = &game.card else {
            return;
        };
        match card.resolution.step().clone() {
            Step::Roll { .. } => game.answer(Answer::Roll, rng),
            Step::Done => game.dismiss(rng),
            _ => game.answer(Answer::Nowhere, rng),
        }
    }
}

fn until_asked(t: &mut Table, start: &str) -> TestResult {
    for _ in 0..60 {
        put_cards_away(t);
        if t.game
            .asking()
            .is_some_and(|ask| ask.prompt.starts_with(start))
        {
            return Ok(());
        }
        if let Some(ask) = t.game.asking().cloned() {
            // Monsters are told they are done, so that they stay where they are.
            match ask.options.iter().position(|each| each.starts_with("Done")) {
                Some(done) => t.game.attack_choose(done, &mut t.rng),
                None => t.clear(),
            }
            continue;
        }
        // Each in turn, since they pass the turn on to the next.
        let seat = t.game.active;
        t.game.end_turn(&mut t.rng);
        if t.game.active == seat && t.game.asking().is_none() {
            t.game.active = (seat + 1) % t.game.party.len();
        }
    }
    Err(format!("never asked {start}").into())
}

#[test]
fn the_witch_flies_where_her_player_picks_when_the_monsters_are_moved_by_hand() -> TestResult {
    let mut t = table(3, 3, &["attic", "library"])?;
    t.game.manual_monsters = true;
    let traitor = t.traitor()?;
    // The heroes are out of her sight, upstairs.
    for hero in t.game.heroes() {
        t.stand(hero, "attic")?;
    }
    let witch = *t.game.living_monsters("witch").first().ok_or("no witch")?;
    until_asked(&mut t, "Wings of Raven")?;
    let ask = asked(&t)?;
    assert_eq!(ask.chooser, traitor);
    assert!(!ask.secret);
    // Any room in the house but her own.
    let here = t.game.monster_room(witch).ok_or("no room")?;
    assert!(!ask.rooms.contains(&here));
    assert_eq!(ask.rooms.len(), t.game.open_rooms().len() - 1);
    let to = *ask.rooms.last().ok_or("no rooms")?;
    pick(&mut t, to);
    assert_eq!(t.game.monster_room(witch), Some(to));
    Ok(())
}

#[test]
fn the_traitor_says_which_hero_a_bat_goes_after() -> TestResult {
    let mut t = table(24, 3, &[])?;
    t.game.manual_monsters = true;
    let traitor = t.traitor()?;
    let at = t.game.house.find("entrance_hall").ok_or("no hall")?;
    let heroes = t.game.heroes();
    for &hero in &heroes {
        t.place(hero, at);
    }
    let bats = t.game.spawn_haunt_monster("bat", at.0, at.1, 1);
    assert_eq!(bats.len(), 1);
    until_asked(&mut t, "Which hero does the Bat")?;
    let ask = asked(&t)?;
    assert_eq!(ask.chooser, traitor);
    assert!(!ask.secret);
    let names: Vec<String> = heroes.iter().map(|&hero| t.game.name_of(hero)).collect();
    assert_eq!(ask.options, names);
    // Whoever is picked, the Bat tries to latch onto them, or flies on; more Bats may ask.
    for _ in 0..40 {
        if !t
            .game
            .asking()
            .is_some_and(|next| next.prompt.starts_with("Which hero does the Bat"))
        {
            break;
        }
        assert_eq!(asked(&t)?.chooser, traitor);
        t.game.attack_choose(1, &mut t.rng);
    }
    assert!(
        t.game
            .asking()
            .is_none_or(|next| !next.prompt.starts_with("Which hero does the Bat"))
    );
    Ok(())
}

#[test]
fn a_head_opens_a_door_and_its_player_turns_the_new_room() -> TestResult {
    let mut t = table(47, 3, &["attic", "library", "kitchen", "chapel"])?;
    t.game.manual_monsters = true;
    let heads = t.game.living_monsters("head");
    assert_eq!(heads.len(), 2);
    let mut turned = false;
    'rounds: for _ in 0..40 {
        // A head's turn: take the door that opens on no room, if it has one.
        for _ in 0..20 {
            put_cards_away(&mut t);
            let Some(ask) = t.game.asking().cloned() else {
                break;
            };
            let empty = ask.rooms.iter().copied().find(|&(area, pos)| {
                t.game
                    .house
                    .board(area)
                    .is_some_and(|board| board.room(pos).is_none())
            });
            if let Some(placing) = &ask.placing {
                // The new room is held, shown where it goes, and turned like any other.
                assert!(ask.options.is_empty());
                assert!(placing.ways.iter().all(|ways| ways.len() > 1));
                let at = ask.rooms[0];
                let first = ask.turns_at(at);
                t.game.turn(1, Some(at));
                let second = t.game.asking().and_then(|ask| ask.turns_at(at));
                assert_ne!(first, second);
                let before = t.game.open_rooms().len();
                t.game.pick_haunt_room(at.0, at.1, &mut t.rng);
                assert_eq!(t.game.open_rooms().len(), before + 1);
                let doors = t
                    .game
                    .house
                    .board(at.0)
                    .and_then(|board| board.room(at.1))
                    .map(|room| room.tile.doors.clone());
                assert_eq!(doors, second.map(|turns| placing.tile.turned(turns).doors));
                turned = true;
                break 'rounds;
            }
            match empty {
                Some((area, pos)) => pick(&mut t, (area, pos)),
                None => match ask.options.iter().position(|each| each.starts_with("Done")) {
                    Some(done) => t.game.attack_choose(done, &mut t.rng),
                    None => t.clear(),
                },
            }
        }
        let seat = t.game.active;
        t.game.end_turn(&mut t.rng);
        if t.game.active == seat && t.game.asking().is_none() {
            t.game.active = (seat + 1) % t.game.party.len();
        }
    }
    assert!(turned, "no head opened a door with a choice of ways round");
    Ok(())
}
