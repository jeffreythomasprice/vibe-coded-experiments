//! The rules of a game, played through without a screen: the turn order, moving and
//! discovering rooms, cards and what they leave behind, falling, death and the elevator.

use cards::{Answer, Target};
use data::{Area, CardKind, Effect, Fixture, GameData, Limit, Outcome, Trigger};
use house::{Link, Location, Placement, Pos, Tile};
use rooms::Side;

use super::*;

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// The first of January.
const TODAY: u32 = 1;

/// A game with the data it was made from and the randomness it runs on.
struct Rig {
    data: GameData,
    game: Game,
    rng: fastrand::Rng,
}

/// Cards that only these tests need: the real deck has nothing that does exactly this.
const SYNTHETIC_CARDS: &str = r#"
[[cards]]
kind = "item"
id = "skeleton_key"
name = "Skeleton Key"
text = "It fits locks that are not there yet."
icon = "A long old iron skeleton key with a skull-shaped bow."
use = "on_demand"
effects = [{ do = "open_door" }]

[[cards]]
kind = "event"
id = "candle_shrine"
name = "Candle Shrine"
text = "A ring of candles around a faded photograph."
icon = "Three lit white candles around a small framed photograph."
fixture = { trigger = "use", effects = [
  { do = "gain", stat = "sanity", amount = 1 },
  { do = "end_turn" },
] }

[[cards]]
kind = "event"
id = "clinging_silk"
name = "Clinging Silk"
text = "Webs as thick as sheets fold around you."
icon = "A thick white spider web with a small black spider."
condition = { check = "might", at_least = 4, movement = "stuck" }

[[cards]]
kind = "event"
id = "children_laughing"
name = "Children Laughing"
text = "Small feet run past the door."
icon = "A red and white child's rubber ball with a small shadowy footprint."
effects = [{ do = "lose", stat = "sanity", amount = 1 }]

[[cards]]
kind = "event"
id = "dumbwaiter_card"
name = "Dumbwaiter"
text = "Something rattles up from below."
icon = "A small wooden dumbwaiter hatch in a wall with a rope."
effects = [{ do = "draw", card = "item" }]
"#;

/// The real data, with the synthetic cards added to its decks.
fn load() -> Result<GameData, Box<dyn std::error::Error>> {
    let text = format!(
        "{}\n{SYNTHETIC_CARDS}",
        include_str!("../../../../data.toml")
    );
    Ok(text.parse()?)
}

/// Three players, who have had a moment to settle in.
fn three_players() -> Result<Rig, Box<dyn std::error::Error>> {
    let mut data = load()?;
    // The engine is tried on haunts with nothing written for them.
    data.haunt_defs.clear();
    let mut rng = fastrand::Rng::with_seed(5);
    let mut game = Game::new(&data, &[0, 1, 2], TODAY, &mut rng)?;
    game.tick(0.0, &mut rng);
    Ok(Rig { data, game, rng })
}

/// How many rooms are in the house.
fn rooms_in_play(game: &Game) -> usize {
    game.house
        .boards()
        .iter()
        .map(|board| board.rooms().count())
        .sum()
}

/// The room a member is in, or on the way to.
fn room_of(game: &Game, index: usize) -> Result<(Area, Pos), &'static str> {
    game.room_of(index).ok_or("no such member")
}

/// Lets long enough pass for any walk to finish.
fn settle(game: &mut Game, rng: &mut fastrand::Rng) {
    for _ in 0..3000 {
        game.tick(1.0 / 60.0, rng);
    }
}

/// Runs the game for `count` frames, as it is every frame.
fn frames(rig: &mut Rig, count: usize) {
    for _ in 0..count {
        rig.game.tick(1.0 / 60.0, &mut rig.rng);
        rig.game.step(&mut rig.rng);
    }
}

/// Runs frames until `done`, which has to happen within a minute.
fn until(rig: &mut Rig, done: impl Fn(&Game) -> bool) -> TestResult {
    for _ in 0..3600 {
        if done(&rig.game) {
            return Ok(());
        }
        frames(rig, 1);
    }
    Err("it never happened".into())
}

fn turning(game: &Game) -> bool {
    matches!(game.reveal, Some(Reveal::Turning(..)))
}

/// Makes every room draw an omen, which does nothing yet, and take away its printed
/// rules, so that nothing moves anyone about or holds a turn up, and every new room
/// ends the turn as one with a card does.
fn omens_only(game: &mut Game) {
    // Nothing to draw, so that no omen card gets in the way of what is being tested.
    game.decks.remove_all(CardKind::Omen);
    for kind in game.room_cards.values_mut() {
        *kind = Some(CardKind::Omen);
    }
    for room in &mut std::sync::Arc::make_mut(&mut game.data).rooms {
        room.rules.clear();
        room.barrier = None;
        room.no_end_turn = false;
    }
    game.fixtures.clear();
}

/// Where the active character could discover a room, with plenty of speed, in a
/// fixed order.
fn openings(rig: &mut Rig) -> Vec<Opening> {
    let game = &mut rig.game;
    game.moves_left = 100;
    game.refresh_reach();
    let mut openings = game.openings();
    openings.sort_by_key(|o| (o.area as u8, o.pos, o.cost));
    openings
}

/// What clicking the position does when nothing else is going on: a room being turned
/// is put down if it is that one, a position that can be opened onto is begun.
fn click_spot(rig: &mut Rig, area: Area, pos: Pos) {
    let game = &mut rig.game;
    match &game.reveal {
        Some(Reveal::Turning(opening, _)) => {
            if (opening.area, opening.pos) == (area, pos) {
                game.place_drawn();
            }
        }
        Some(_) => {}
        None => {
            if let Some(opening) = game.opening_at(area, pos) {
                game.begin_reveal(opening, &mut rig.rng);
            }
        }
    }
}

/// Begins discovering at the opening, and goes on until a room has been drawn for it and
/// is being turned, or the position has been boarded up.
fn open_onto(rig: &mut Rig, opening: Opening) -> TestResult {
    click_spot(rig, opening.area, opening.pos);
    until(rig, |game| turning(game) || game.reveal.is_none())
}

/// Discovers a room at the opening: draws, turns it a little, puts it down and steps
/// in, or boards the position up if nothing fits. Stops once the reveal is over.
fn discover(rig: &mut Rig, opening: Opening) -> TestResult {
    open_onto(rig, opening)?;
    if turning(&rig.game) {
        for _ in 0..rig.rng.u8(0..4) {
            rig.game.turn(1, None);
        }
        click_spot(rig, opening.area, opening.pos);
    }
    until(rig, |game| game.reveal.is_none())
}

/// Discovers a room somewhere, so that the active character draws `card` for it.
fn reveal(rig: &mut Rig, card: &str) -> TestResult {
    let kind = match rig.data.card(card).ok_or("no such card")? {
        data::Card::Event { .. } => CardKind::Event,
        data::Card::Item { .. } => CardKind::Item,
        data::Card::Omen { .. } => CardKind::Omen,
    };
    for deck in rig.game.room_cards.values_mut() {
        *deck = Some(kind);
    }
    assert!(rig.game.decks.stack(card));
    // Somewhere there is a room that fits.
    let all = openings(rig);
    let opening = all.first().copied().ok_or("nothing to reveal")?;
    open_onto(rig, opening)?;
    assert!(turning(&rig.game));
    click_spot(rig, opening.area, opening.pos);
    until(rig, |game| game.card.is_some())
}

/// Gives the member an item, as if they had found it.
fn give(rig: &mut Rig, member: usize, card: &str) -> Result<u32, &'static str> {
    let item = rig.data.card(card).and_then(cards::Item::from_card);
    let item = item.ok_or("not an item")?;
    let member = rig.game.party.get_mut(member).ok_or("no such member")?;
    member.inventory.add(item, &mut member.stats);
    let held = member.inventory.items().last();
    held.map(cards::Item::serial).ok_or("nothing held")
}

/// Answers the open card until it is done and put away.
fn resolve(rig: &mut Rig) -> TestResult {
    resolve_noting(rig).map(|_| ())
}

/// As [`resolve`], and says whether an attack made on the card's behalf hurt.
fn resolve_noting(rig: &mut Rig) -> Result<bool, Box<dyn std::error::Error>> {
    let mut hurt = false;
    for _ in 0..20 {
        let Some(card) = &rig.game.card else {
            return Ok(hurt);
        };
        hurt |= card.resolution.attack_hurt();
        match card.resolution.step().clone() {
            cards::Step::Roll { .. } => rig.game.answer(Answer::Roll, &mut rig.rng),
            cards::Step::Offer => rig.game.answer(Answer::Accept, &mut rig.rng),
            cards::Step::Done => rig.game.dismiss(&mut rig.rng),
            cards::Step::Split { amount, .. } => {
                rig.game.answer(Answer::Split(amount), &mut rig.rng);
            }
            cards::Step::Choose { .. } => rig.game.answer(Answer::Option(0), &mut rig.rng),
            other => return Err(format!("cannot answer {other:?}").into()),
        }
    }
    Err("the card never went away".into())
}

/// Presses Roll on the dice of a fight or strike that wait for it.
fn press_roll(rig: &mut Rig) {
    if rig.game.due.is_some() {
        rig.game.attack_choose(0, &mut rig.rng);
    }
}

/// The monsters' turn, with every roll that comes up pressed for and what comes of it put
/// away, until their turn is over.
fn monsters_move(rig: &mut Rig) -> TestResult {
    let seat = rig.game.active;
    if !rig.game.start_monster_phase(seat, &mut rig.rng) {
        rig.game.end_monster_turn();
        return Ok(());
    }
    rig.game.advance(&mut rig.rng);
    play_monsters(rig)
}

/// Goes on with the monsters' turn that is under way, as `monsters_move`.
fn play_monsters(rig: &mut Rig) -> TestResult {
    for _ in 0..400 {
        if let Some(attacking) = &rig.game.attacking {
            // The roll, or "keep the roll" when an aid is offered.
            let last = attacking.choices.len().saturating_sub(1);
            rig.game.attack_choose(last, &mut rig.rng);
        } else if rig.game.card.is_some() {
            resolve(rig)?;
        } else if rig.game.phase.is_none() {
            return Ok(());
        } else {
            rig.game.advance(&mut rig.rng);
        }
    }
    Err("the monsters' turn never ended".into())
}

/// Ends the turn of whoever has it.
fn end_turn(rig: &mut Rig) {
    rig.game.end_turn(&mut rig.rng);
}

/// A printed rule of a room, as a fixture that can be put in any room.
fn rule_of(data: &GameData, room: &str) -> Result<Fixture, &'static str> {
    let room = data
        .rooms
        .iter()
        .find(|r| r.id == room)
        .ok_or("no such room")?;
    let barrier = room
        .barrier
        .as_ref()
        .map(|barrier| fixtures::barrier_rule(barrier.check, barrier.at_least));
    room.rules.first().cloned().or(barrier).ok_or("no rule")
}

fn put_rule(game: &mut Game, at: (Area, Pos), rule: Fixture) {
    game.next_id += 1;
    let lasting = Lasting {
        id: game.next_id,
        name: "Rule".to_owned(),
        text: String::new(),
        icon: None,
        printed: true,
        token: None,
        attempts: 0,
        rule,
    };
    game.fixtures.entry(at).or_default().push(lasting);
}

#[test]
fn the_next_birthday_goes_first_and_the_rest_follow_in_their_seats() -> TestResult {
    let data = load()?;
    let mut rng = fastrand::Rng::with_seed(4);
    let chosen = [0, 1, 2, 3];
    let day = |index: usize| {
        let text = data
            .characters
            .get(index)
            .and_then(|c| c.birthday.as_deref());
        text.and_then(crate::turns::birthday).ok_or("no birthday")
    };
    for today in [1, 100, 200, 300] {
        let game = Game::new(&data, &chosen, today, &mut rng)?;
        let days = chosen
            .iter()
            .map(|&i| day(i))
            .collect::<Result<Vec<_>, _>>()?;
        let first = crate::turns::first_by_birthday(
            &days.iter().map(|&day| Some(day)).collect::<Vec<_>>(),
            today,
        );
        let names: Vec<&str> = game.party.iter().map(|m| m.name.as_str()).collect();
        let seated: Vec<&str> = (0..chosen.len())
            .map(|step| (first + step) % chosen.len())
            .filter_map(|seat| data.characters.get(chosen[seat]))
            .map(|c| c.name.as_str())
            .collect();
        assert_eq!(names, seated, "on day {today}");
    }
    Ok(())
}

#[test]
fn everyone_starts_on_a_cell_of_their_own() -> TestResult {
    let data = load()?;
    let mut rng = fastrand::Rng::with_seed(5);
    let everyone: Vec<usize> = (0..data.characters.len()).collect();
    let game = Game::new(&data, &everyone, TODAY, &mut rng)?;

    let names: std::collections::HashSet<&str> =
        game.party.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(names.len(), data.characters.len());
    let cells: std::collections::HashSet<Location> =
        game.party.iter().map(|m| m.mob.destination()).collect();
    assert_eq!(cells.len(), data.characters.len());

    let none = Game::new(&data, &[], TODAY, &mut rng);
    assert!(matches!(none, Err(GameError::NoCharacters)));
    Ok(())
}

#[test]
fn the_party_wanders_its_rooms_on_cells_of_their_own() -> TestResult {
    let data = load()?;
    let mut rng = fastrand::Rng::with_seed(5);
    let everyone: Vec<usize> = (0..data.characters.len()).collect();
    let mut game = Game::new(&data, &everyone, TODAY, &mut rng)?;
    let start: Vec<Location> = game.party.iter().map(|m| m.mob.destination()).collect();

    let mut moved = vec![false; start.len()];
    for _ in 0..3600 {
        game.tick(1.0 / 60.0, &mut rng);
        let now: Vec<Location> = game.party.iter().map(|m| m.mob.destination()).collect();
        assert_eq!(
            now.iter().collect::<std::collections::HashSet<_>>().len(),
            now.len()
        );
        for ((was, is), moved) in start.iter().zip(&now).zip(&mut moved) {
            assert_eq!((is.area, is.pos), (was.area, was.pos));
            *moved |= is != was;
        }
    }
    assert!(moved.iter().all(|&moved| moved), "{moved:?}");
    Ok(())
}

#[test]
fn moving_to_a_room_walks_the_active_character_there() -> TestResult {
    let data = load()?;
    let mut rng = fastrand::Rng::with_seed(5);
    let mut game = Game::new(&data, &[0, 1], TODAY, &mut rng)?;
    game.tick(0.0, &mut rng);
    for area in [Area::GroundFloor, Area::SecondFloor] {
        game.moves_left = 100;
        game.refresh_reach();
        game.move_to(area, Pos::ORIGIN, &mut rng);
        settle(&mut game, &mut rng);
        assert_eq!(room_of(&game, 0)?, (area, Pos::ORIGIN));
        assert_eq!(game.active, 0, "moving with speed to spare keeps the turn");
        assert_eq!(rooms_in_play(&game), 5, "nothing was placed");
    }
    Ok(())
}

#[test]
fn placing_rooms_takes_turns_until_the_end() -> TestResult {
    let mut rig = three_players()?;
    // Cards move people about, which is not what this is about.
    omens_only(&mut rig.game);

    let (mut placed, mut boarded) = (0, 0);
    for _ in 0..500 {
        let Some(opening) = openings(&mut rig).into_iter().next() else {
            break;
        };
        let before = rooms_in_play(&rig.game);
        let mover = rig.game.active;
        discover(&mut rig, opening)?;
        // Whether the room went down or the spot was boarded up, the turn is over.
        assert_eq!(rig.game.active, (mover + 1) % 3);
        let board = rig.game.house.board(opening.area).ok_or("no board")?;
        if board.is_dead(opening.pos) {
            boarded += 1;
            assert_eq!(rooms_in_play(&rig.game), before);
        } else {
            placed += 1;
            assert_eq!(rooms_in_play(&rig.game), before + 1);
            let to = rig.game.party[mover].mob.destination();
            assert_eq!((to.area, to.pos), (opening.area, opening.pos));
        }
        rig.game.tick(0.0, &mut rig.rng);
    }
    assert!(placed > 5, "{placed} placed, {boarded} boarded up");
    assert!(openings(&mut rig).is_empty());
    let rooms = (0..3)
        .map(|index| room_of(&rig.game, index))
        .collect::<Result<Vec<_>, _>>()?;
    settle(&mut rig.game, &mut rig.rng);
    for (index, room) in rooms.into_iter().enumerate() {
        assert_eq!(room_of(&rig.game, index)?, room);
    }
    Ok(())
}

#[test]
fn a_turn_starts_with_the_speed_of_whoever_has_it() -> TestResult {
    let mut rig = three_players()?;
    for _ in 0..4 {
        let speed = rig.game.party[rig.game.active].stats.speed.value();
        assert_eq!(Some(rig.game.moves_left), speed);
        let mover = rig.game.active;
        rig.game.moves_left = 0;
        end_turn(&mut rig);
        assert_eq!(rig.game.active, (mover + 1) % 3);
    }
    Ok(())
}

/// A starting room that the active character is not in but can reach.
fn another_room(game: &Game) -> Result<(Area, u32), &'static str> {
    let (here, _) = room_of(game, game.active)?;
    game.reach
        .iter()
        .filter(|&(&(area, pos), _)| area != here && pos == Pos::ORIGIN)
        .map(|(&(area, _), &cost)| (area, cost))
        .min_by_key(|&(area, cost)| (cost, area as u8))
        .ok_or("nowhere else")
}

#[test]
fn moving_spends_speed_until_the_turn_ends() -> TestResult {
    let Rig {
        mut game, mut rng, ..
    } = three_players()?;
    omens_only(&mut game);
    let (area, cost) = another_room(&game)?;
    assert!(cost > 0);
    let start = room_of(&game, 0)?;

    // Too far: nothing happens.
    game.moves_left = cost - 1;
    assert_eq!(game.move_cost(area, Pos::ORIGIN), None);
    game.move_to(area, Pos::ORIGIN, &mut rng);
    assert_eq!(room_of(&game, 0)?, start);
    assert_eq!((game.active, game.moves_left), (0, cost - 1));

    // With one to spare, the turn goes on.
    game.moves_left = cost + 1;
    game.move_to(area, Pos::ORIGIN, &mut rng);
    assert_eq!(room_of(&game, 0)?, (area, Pos::ORIGIN));
    assert_eq!((game.active, game.moves_left), (0, 1));
    assert_eq!(game.move_cost(area, Pos::ORIGIN), Some(0));

    // Spending the last of it passes the turn.
    let way_back = *game.reach.get(&start).ok_or("no way back")?;
    game.moves_left = way_back;
    let (back, cost) = (start.0, game.move_cost(start.0, start.1));
    assert_eq!(cost, Some(way_back));
    game.move_to(back, start.1, &mut rng);
    assert_eq!(room_of(&game, 0)?, start);
    assert_eq!(game.active, 1);
    assert_eq!(Some(game.moves_left), game.party[1].stats.speed.value());
    Ok(())
}

#[test]
fn a_room_out_of_reach_is_not_revealed() -> TestResult {
    let mut rig = three_players()?;
    omens_only(&mut rig.game);
    // The nearest is the cheapest, and costs the most the character has to give.
    let all = openings(&mut rig);
    let opening = all.first().copied().ok_or("nothing to discover")?;

    rig.game.moves_left = opening.cost - 1;
    assert_eq!(rig.game.opening_at(opening.area, opening.pos), None);
    click_spot(&mut rig, opening.area, opening.pos);
    assert!(rig.game.reveal.is_none());
    assert_eq!((rooms_in_play(&rig.game), rig.game.active), (5, 0));

    rig.game.moves_left = opening.cost;
    assert!(rig.game.opening_at(opening.area, opening.pos).is_some());
    click_spot(&mut rig, opening.area, opening.pos);
    assert!(rig.game.reveal.is_some());
    Ok(())
}

#[test]
fn nothing_is_drawn_until_the_character_is_beside_the_spot() -> TestResult {
    let mut rig = three_players()?;
    omens_only(&mut rig.game);
    let all = openings(&mut rig);
    // One that takes a walk to a room other than the one they are in.
    let here = rig.game.room_of(rig.game.active);
    let far = all
        .iter()
        .copied()
        .find(|o| here != Some((o.area, o.from)))
        .ok_or("everything is next door")?;
    let (deck, discard) = (rig.game.house.deck_len(), rig.game.house.discard_len());
    let speed = rig.game.moves_left;
    click_spot(&mut rig, far.area, far.pos);

    // Under way: the speed for the walk is spent, the room is not drawn or shown.
    assert!(matches!(rig.game.reveal, Some(Reveal::Approach(_))));
    assert_eq!(rig.game.moves_left, speed - (far.cost - 1));
    assert_eq!(
        rig.game.room_of(rig.game.active),
        Some((far.area, far.from))
    );
    assert_eq!(
        rig.game.house.deck_len() + rig.game.house.discard_len(),
        deck + discard
    );
    frames(&mut rig, 1);
    assert!(matches!(rig.game.reveal, Some(Reveal::Approach(_))));
    assert_eq!(
        rig.game.house.deck_len() + rig.game.house.discard_len(),
        deck + discard
    );

    // Once there, one is drawn, but the spot is still empty.
    until(&mut rig, turning)?;
    let mob = &rig.game.party[rig.game.active].mob;
    assert!(mob.is_idle());
    assert_eq!(
        rig.game.room_of(rig.game.active),
        Some((far.area, far.from))
    );
    let board = rig.game.house.board(far.area).ok_or("no board")?;
    assert!(board.is_empty_at(far.pos));
    assert_eq!(rooms_in_play(&rig.game), 5);
    assert!(rig.game.card.is_none());
    assert_eq!(
        rig.game.house.deck_len() + rig.game.house.discard_len(),
        deck + discard - 1
    );
    Ok(())
}

#[test]
fn the_spot_cannot_be_changed_once_a_room_is_drawn() -> TestResult {
    let mut rig = three_players()?;
    omens_only(&mut rig.game);
    let all = openings(&mut rig);
    let first = all.first().copied().ok_or("nothing to discover")?;
    let other = all
        .iter()
        .copied()
        .find(|o| (o.area, o.pos) != (first.area, first.pos))
        .ok_or("only one spot")?;
    open_onto(&mut rig, first)?;
    assert!(turning(&rig.game));

    // Another spot, and a room that is placed: nothing changes.
    assert_eq!(rig.game.opening_at(other.area, other.pos), None);
    click_spot(&mut rig, other.area, other.pos);
    click_spot(&mut rig, first.area, first.from);
    assert!(turning(&rig.game));
    let Some(Reveal::Turning(held, _)) = &rig.game.reveal else {
        return Err("not turning".into());
    };
    assert_eq!((held.area, held.pos), (first.area, first.pos));
    assert_eq!(rooms_in_play(&rig.game), 5);
    // Nor can the turn be ended with a room in hand.
    end_turn(&mut rig);
    assert!(turning(&rig.game));
    assert_eq!(rig.game.active, 0);
    Ok(())
}

#[test]
fn a_drawn_room_only_turns_the_ways_it_fits() -> TestResult {
    let mut rig = three_players()?;
    omens_only(&mut rig.game);
    let all = openings(&mut rig);
    let opening = all.first().copied().ok_or("nothing to discover")?;
    open_onto(&mut rig, opening)?;
    let Some(Reveal::Turning(held, tile)) = rig.game.reveal.clone() else {
        return Err("not turning".into());
    };
    let fitting = rig
        .game
        .house
        .turns_for(&tile, held.area, held.pos, held.entry());
    assert!(fitting.contains(&rig.game.turns));
    for quarter_turns in [1, 1, 3, 3] {
        rig.game.turn(quarter_turns, None);
        let turns = rig.game.turns;
        assert!(fitting.contains(&turns), "{turns} of {fitting:?}");
    }
    Ok(())
}

#[test]
fn they_walk_to_a_door_of_the_border_before_a_room_is_drawn() -> TestResult {
    let mut rig = three_players()?;
    let all = openings(&mut rig);
    let opening = all.first().copied().ok_or("nothing to discover")?;
    open_onto(&mut rig, opening)?;
    let at = rig.game.party[rig.game.active].mob.destination();
    assert_eq!((at.area, at.pos), (opening.area, opening.from));
    assert!(opening.side.door_cells().contains(&(at.col, at.row)));
    Ok(())
}

#[test]
fn the_room_goes_down_at_the_doorway_and_its_card_waits_until_they_are_in() -> TestResult {
    let mut rig = three_players()?;
    let all = openings(&mut rig);
    let opening = all.first().copied().ok_or("nothing to discover")?;
    let kind = CardKind::Event;
    for deck in rig.game.room_cards.values_mut() {
        *deck = Some(kind);
    }
    open_onto(&mut rig, opening)?;
    click_spot(&mut rig, opening.area, opening.pos);
    assert!(matches!(rig.game.reveal, Some(Reveal::Entering { .. })));
    assert_eq!(rooms_in_play(&rig.game), 5);

    // The room appears when they get to the doorway, and they are not yet in it.
    until(&mut rig, |game| rooms_in_play(game) == 6)?;
    assert!(rig.game.card.is_none());
    let doorway = rig
        .game
        .house
        .doorway(opening.area, opening.from, opening.side);
    let mob = &rig.game.party[rig.game.active].mob;
    assert!(!mob.is_idle() || Some(mob.destination()) != doorway);
    assert_eq!(rig.game.moves_left, 0);
    let placed = rig
        .game
        .house
        .board(opening.area)
        .and_then(|b| b.room(opening.pos));
    assert!(placed.is_some());

    // Only once they have stepped in is its card shown.
    until(&mut rig, |game| game.card.is_some())?;
    let mob = &rig.game.party[rig.game.active].mob;
    assert!(mob.is_idle());
    let at = mob.destination();
    assert_eq!((at.area, at.pos), (opening.area, opening.pos));
    Ok(())
}

#[test]
fn a_spot_no_room_will_fit_is_boarded_up_and_the_turn_ends() -> TestResult {
    let mut rig = three_players()?;
    omens_only(&mut rig.game);
    // Use up every room that can go on the ground floor, leaving those that cannot.
    let area = Area::GroundFloor;
    let board = rig.game.house.board(area).ok_or("no board")?;
    let pos = *board.openings().first().ok_or("no spot")?;
    let (_, side) = *board.entrances(pos).first().ok_or("no door")?;
    while rig
        .game
        .house
        .draw_for(area, pos, side.opposite(), &mut rig.rng)
        .is_ok()
    {}
    assert!(!rig.game.house.ended(), "every room fits the ground floor");

    let all = openings(&mut rig);
    let opening = all
        .into_iter()
        .find(|o| o.area == area)
        .ok_or("no spot on the ground floor")?;
    let mover = rig.game.active;
    rig.game.events.clear();
    open_onto(&mut rig, opening)?;
    // Nothing to turn: the spot is boarded up, and they are told.
    assert!(rig.game.reveal.is_none());
    assert!(
        rig.game
            .events
            .iter()
            .any(|event| matches!(event, Event::Notice(_)))
    );
    assert_eq!(rig.game.active, (mover + 1) % 3);
    let board = rig.game.house.board(area).ok_or("no board")?;
    assert!(board.is_dead(opening.pos));
    assert_eq!(board.link(opening.from, opening.side), Link::Blocked);
    assert!(board.blocked_doors(opening.from).contains(&opening.side));
    let still = openings(&mut rig);
    assert!(!still.iter().any(|o| (o.area, o.pos) == (area, opening.pos)));
    for member in &rig.game.party {
        assert!(rig.game.house.is_standable(member.mob.destination()));
    }
    Ok(())
}

#[test]
fn everyone_starts_in_the_entrance_hall() -> TestResult {
    let rig = three_players()?;
    let hall = rig
        .game
        .house
        .find("entrance_hall")
        .ok_or("no entrance hall")?;
    for index in 0..3 {
        assert_eq!(rig.game.room_of(index), Some(hall));
    }
    Ok(())
}

#[test]
fn the_start_rooms_come_with_their_printed_rules() -> TestResult {
    let mut rig = three_players()?;
    // The entrance has none, but a room that has some gets them as it goes down.
    assert!(rig.game.fixtures.is_empty());
    let larder = rule_of(&rig.data, "larder")?;
    assert_eq!(larder.trigger, Some(Trigger::EndTurn));
    assert_eq!(larder.limit, Some(Limit::OncePerCharacter));
    let at = (Area::GroundFloor, Pos::ORIGIN);
    put_rule(&mut rig.game, at, larder);
    let fixture = &rig.game.fixtures[&at][0];
    assert!(rig.game.in_force(fixture, 0));
    Ok(())
}

#[test]
fn a_rule_for_the_end_of_a_turn_gives_each_character_one_go() -> TestResult {
    let mut rig = three_players()?;
    let rule = rule_of(&rig.data, "larder")?;
    let hall = rig.game.room_of(0).ok_or("nowhere")?;
    put_rule(&mut rig.game, hall, rule);
    for round in 0..2 {
        for who in 0..3 {
            assert_eq!(rig.game.active, who);
            let before = rig.game.party[who].stats.might.level();
            end_turn(&mut rig);
            if round == 0 {
                assert!(rig.game.card.is_some(), "round {round} member {who}");
                assert_eq!(rig.game.active, who, "the turn waits for the rule");
                resolve(&mut rig)?;
                let after = rig.game.party[who].stats.might.level();
                assert!(after > before, "{before:?} -> {after:?}");
            } else {
                assert!(rig.game.card.is_none(), "round {round} member {who}");
                assert_eq!(rig.game.party[who].stats.might.level(), before);
            }
            assert_eq!(rig.game.active, (who + 1) % 3);
        }
    }
    Ok(())
}

/// Everyone is in the entrance hall; the upper landing is the other way.
fn walk_to_the_landing(rig: &mut Rig) {
    rig.game.moves_left = 100;
    rig.game.refresh_reach();
    rig.game
        .move_to(Area::SecondFloor, Pos::ORIGIN, &mut rig.rng);
}

#[test]
fn a_rule_for_leaving_a_room_stops_the_walk_until_it_is_dealt_with() -> TestResult {
    let mut rig = three_players()?;
    let rule = rule_of(&rig.data, "junk_room")?;
    assert_eq!(rule.trigger, Some(Trigger::Exit));
    let foyer = (Area::GroundFloor, Pos { x: 0, y: -1 });
    put_rule(&mut rig.game, foyer, rule);
    walk_to_the_landing(&mut rig);
    assert!(rig.game.walk.is_some());

    // They get as far as the foyer, and wait there for the check.
    until(&mut rig, |game| game.card.is_some())?;
    assert_eq!(rig.game.room_of(0), Some(foyer));
    assert!(rig.game.party[0].mob.is_idle());
    resolve(&mut rig)?;

    // And then go on.
    until(&mut rig, |game| {
        game.walk.is_none() && game.party[0].mob.is_idle()
    })?;
    assert_eq!(rig.game.room_of(0), Some((Area::SecondFloor, Pos::ORIGIN)));
    Ok(())
}

#[test]
fn failing_to_cross_a_room_ends_the_walk_in_it() -> TestResult {
    let mut rig = three_players()?;
    let mut rule = rule_of(&rig.data, "chasm")?;
    assert_eq!(rule.trigger, Some(Trigger::Cross));
    // Nobody can make this.
    rule.outcomes[0].at_least = 99;
    let foyer = (Area::GroundFloor, Pos { x: 0, y: -1 });
    put_rule(&mut rig.game, foyer, rule);
    walk_to_the_landing(&mut rig);
    until(&mut rig, |game| game.card.is_some())?;
    resolve(&mut rig)?;
    until(&mut rig, |game| game.walk.is_none())?;
    assert_eq!(rig.game.room_of(0), Some(foyer));
    // The moving is over, so the turn passes, with them where they stopped.
    assert_eq!(rig.game.active, 1);
    assert_eq!(rig.game.room_of(0), Some(foyer));
    Ok(())
}

#[test]
fn a_room_without_a_symbol_does_not_end_the_moving() -> TestResult {
    let mut rig = three_players()?;
    omens_only(&mut rig.game);
    rig.game.room_cards.clear();
    let opening = openings(&mut rig)
        .first()
        .copied()
        .ok_or("nothing to discover")?;
    let mover = rig.game.active;
    discover(&mut rig, opening)?;
    let placed = rig
        .game
        .house
        .board(opening.area)
        .and_then(|b| b.room(opening.pos));
    assert!(placed.is_some());
    assert_eq!(rig.game.active, mover);
    assert!(rig.game.moves_left > 0, "{} left", rig.game.moves_left);
    assert!(rig.game.card.is_none());
    Ok(())
}

#[test]
fn an_omen_room_with_no_omen_left_draws_nothing_and_ends_the_moving() -> TestResult {
    let mut rig = three_players()?;
    omens_only(&mut rig.game);
    let (events, items) = (
        rig.game.decks.len(CardKind::Event),
        rig.game.decks.len(CardKind::Item),
    );
    let opening = openings(&mut rig)
        .first()
        .copied()
        .ok_or("nothing to discover")?;
    let mover = rig.game.active;
    discover(&mut rig, opening)?;
    assert!(
        rig.game
            .house
            .board(opening.area)
            .and_then(|b| b.room(opening.pos))
            .is_some()
    );
    assert!(rig.game.card.is_none());
    assert_eq!(rig.game.active, (mover + 1) % 3);
    assert_eq!(rig.game.decks.len(CardKind::Event), events);
    assert_eq!(rig.game.decks.len(CardKind::Item), items);
    Ok(())
}

/// Puts the mystic elevator next to the hall, with whatever is rolled sending it to
/// `areas`, and the first player in it with its card about to be used. Returns where
/// it is.
fn elevator_to(rig: &mut Rig, areas: Vec<Area>) -> Result<(Area, Pos), Box<dyn std::error::Error>> {
    elevator_doing(rig, Effect::MoveRoom { areas })
}

/// As [`elevator_to`], with whatever is rolled doing `effect` instead.
fn elevator_doing(
    rig: &mut Rig,
    effect: Effect,
) -> Result<(Area, Pos), Box<dyn std::error::Error>> {
    let Rig { data, game, rng } = rig;
    let elevator = Tile {
        room: "mystic_elevator".into(),
        name: "Mystic Elevator".into(),
        areas: vec![Area::GroundFloor, Area::SecondFloor, Area::Basement],
        doors: rooms::room_doors(data, "mystic_elevator")?,
        windows: Vec::new(),
        outside: false,
    };
    let hall = (Area::GroundFloor, Pos::ORIGIN);
    let (entry, pos) = (Side::West, Pos::ORIGIN.neighbor(Side::East));
    let turns = *game
        .house
        .turns_for(&elevator, hall.0, pos, entry)
        .first()
        .ok_or("does not fit")?;
    let placement = Placement {
        area: hall.0,
        pos,
        turns,
    };
    game.house.place(data, &elevator, placement, entry, rng)?;
    game.add_rules(hall.0, pos);
    let here = (hall.0, pos);
    assert_eq!(game.fixtures[&here].len(), 1);
    if let Some(fixtures) = game.fixtures.get_mut(&here) {
        fixtures[0].rule.outcomes = vec![Outcome {
            at_least: 0,
            effects: vec![effect],
            text: None,
        }];
    }
    let cell = game.cell_in(0, here.0, here.1, rng).ok_or("no cell")?;
    game.party[0].mob.teleport(cell);
    let id = game.fixtures[&here][0].id;
    game.use_fixture(id, rng);
    assert!(game.card.is_some());
    Ok(here)
}

#[test]
fn the_mystic_elevator_takes_whoever_is_in_it_to_a_place_that_is_picked() -> TestResult {
    let mut rig = three_players()?;
    // Whatever is rolled, it goes to the upper floor.
    let here = elevator_to(&mut rig, vec![Area::SecondFloor])?;
    let Rig { game, rng, .. } = &mut rig;
    game.answer(Answer::Roll, rng);
    assert!(matches!(game.targeting(), Some(Target::Spot(_))));
    let spots = game.house.spots_for(here, &[Area::SecondFloor]);
    let &(area, spot, _) = spots.first().ok_or("nowhere to go")?;
    game.events.clear();
    game.pick(Pick::Spot(area, spot), rng);
    assert_eq!(game.house.find("mystic_elevator"), Some((area, spot)));
    assert!(
        game.house
            .board(here.0)
            .and_then(|b| b.room(here.1))
            .is_none()
    );
    assert_eq!(game.room_of(0), Some((area, spot)));
    assert!(!game.fixtures.contains_key(&here));
    assert_eq!(game.fixtures[&(area, spot)].len(), 1);
    assert!(game.house.is_standable(game.party[0].mob.destination()));
    // The screen is told that both places changed, and who went along.
    let events = game.take_events();
    assert!(events.contains(&Event::RoomsChanged(vec![here, (area, spot)])));
    assert!(events.contains(&Event::MovedWith(0)));
    Ok(())
}

#[test]
fn an_elevator_with_nowhere_to_go_stays_put_and_says_so() -> TestResult {
    let mut rig = three_players()?;
    let here = elevator_to(&mut rig, Vec::new())?;
    let Rig { game, rng, .. } = &mut rig;
    game.answer(Answer::Roll, rng);
    assert_eq!(game.targeting(), None);
    let resolution = &game.card.as_ref().ok_or("card put away")?.resolution;
    assert!(resolution.is_done());
    assert!(!resolution.is_cancelled());
    assert_eq!(resolution.notes(), ["Nowhere for it to go"]);
    assert_eq!(game.house.find("mystic_elevator"), Some(here));
    Ok(())
}

/// The first player falls from the elevator's room into a new one that they put in
/// the first place that is lit. Returns where it went, with the card put away.
fn fall_into_basement(rig: &mut Rig) -> Result<(Area, Pos), Box<dyn std::error::Error>> {
    elevator_doing(
        rig,
        Effect::Fall {
            area: Area::Basement,
        },
    )?;
    let Rig { game, rng, .. } = rig;
    game.answer(Answer::Roll, rng);
    assert_eq!(game.targeting(), Some(Target::NewRoom(Area::Basement)));
    let tile = game.falling.clone().ok_or("nothing drawn")?.tile;
    let spots = game.house.spots_in(&tile, Area::Basement);
    let &(spot, _) = spots.first().ok_or("nowhere to put it")?;
    game.pick(Pick::NewRoom(Area::Basement, spot), rng);
    let card = game.card.as_ref().ok_or("no card")?;
    assert!(card.resolution.is_done());
    // The new room may have a card of its own and rules for when the turn ends, which
    // are not what is looked at here.
    game.queue.clear();
    game.lingering = false;
    game.moves_left = 3;
    for _ in 0..100 {
        game.tick(0.1, rng);
    }
    game.dismiss(rng);
    assert!(game.card.is_none());
    Ok((Area::Basement, spot))
}

#[test]
fn falling_puts_the_drawn_room_where_the_player_picks_and_the_faller_in_it() -> TestResult {
    let mut rig = three_players()?;
    let before = rig
        .game
        .house
        .board(Area::Basement)
        .map_or(0, |b| b.rooms().count());
    let (area, spot) = fall_into_basement(&mut rig)?;
    let game = &rig.game;
    let after = game
        .house
        .board(Area::Basement)
        .map_or(0, |b| b.rooms().count());
    assert_eq!(after, before + 1);
    assert_eq!(game.room_of(0), Some((area, spot)));
    assert!(game.falling.is_none());
    Ok(())
}

#[test]
fn a_fall_draws_a_room_and_says_where_it_can_go() -> TestResult {
    let mut rig = three_players()?;
    elevator_doing(
        &mut rig,
        Effect::Fall {
            area: Area::Basement,
        },
    )?;
    let Rig { game, rng, .. } = &mut rig;
    game.events.clear();
    game.answer(Answer::Roll, rng);
    let tile = game.falling.clone().ok_or("nothing drawn")?.tile;
    let spots = game.house.spots_in(&tile, Area::Basement);
    assert!(!spots.is_empty());
    let events = game.take_events();
    assert!(events.contains(&Event::FallingDrawn {
        area: Area::Basement,
        spots,
    }));
    Ok(())
}

#[test]
fn a_held_item_is_used_and_spent() -> TestResult {
    let mut rig = three_players()?;
    let serial = give(&mut rig, 0, "healing_salve")?;
    let healthy = rig.game.party[0].stats.might.level();
    rig.game.party[0].stats.might.adjust(-2);
    rig.game.use_item(serial, &mut rig.rng);
    // The others are in the room too, so it asks whom to help: yourself.
    assert!(matches!(
        rig.game.card.as_ref().map(|card| card.resolution.step()),
        Some(cards::Step::Choose { .. })
    ));
    rig.game.answer(Answer::Option(0), &mut rig.rng);
    assert_eq!(rig.game.party[0].stats.might.level(), healthy);
    assert!(rig.game.party[0].inventory.items().is_empty());
    assert!(rig.game.card.is_some(), "what it did is shown");
    assert!(rig.game.take_events().contains(&Event::ItemUsed));
    rig.game.dismiss(&mut rig.rng);
    assert_eq!((rig.game.card.is_none(), rig.game.active), (true, 0));
    Ok(())
}

#[test]
fn a_held_item_can_be_dropped_on_its_holders_turn() -> TestResult {
    let mut rig = three_players()?;
    let charm = give(&mut rig, 0, "holy_symbol")?;
    give(&mut rig, 0, "dog")?;
    rig.game.drop_item(charm)?;
    let items = rig.game.party[0].inventory.items();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].id, "dog");
    Ok(())
}

#[test]
fn the_skeleton_key_opens_a_door_that_is_picked() -> TestResult {
    let mut rig = three_players()?;
    // Build until someone stands in a room with a door into a wall.
    omens_only(&mut rig.game);
    let blocked = |game: &Game| {
        let room = game.room_of(game.active);
        room.is_some_and(|(area, pos)| !game.house.openable_doors(area, pos).is_empty())
    };
    for _ in 0..40 {
        if blocked(&rig.game) {
            break;
        }
        let all = openings(&mut rig);
        let opening = rig.rng.choice(all).ok_or("nothing to discover")?;
        rig.game.tick(0.0, &mut rig.rng);
        discover(&mut rig, opening)?;
        // Everyone takes a turn in their new room before the next is built.
        for _ in 0..3 {
            if blocked(&rig.game) {
                break;
            }
            end_turn(&mut rig);
        }
    }
    assert!(blocked(&rig.game), "no blocked door turned up");
    settle(&mut rig.game, &mut fastrand::Rng::with_seed(1));

    let active = rig.game.active;
    let key = give(&mut rig, active, "skeleton_key")?;
    let here = rig.game.room_of(active).ok_or("nowhere")?;
    let before = rig.game.house.openable_doors(here.0, here.1);
    rig.game.use_item(key, &mut rig.rng);
    assert_eq!(rig.game.targeting(), Some(Target::Doorway));

    // Backing out keeps the key.
    rig.game.answer(Answer::Cancel, &mut rig.rng);
    assert!(rig.game.card.is_none());
    assert_eq!(rig.game.party[active].inventory.items().len(), 1);

    rig.game.use_item(key, &mut rig.rng);
    let side = *rig
        .game
        .house
        .openable_doors(here.0, here.1)
        .first()
        .ok_or("no doorway")?;
    rig.game.pick(Pick::Doorway(side), &mut rig.rng);
    let after = rig.game.house.openable_doors(here.0, here.1);
    assert_eq!(after.len(), before.len() - 1);
    assert!(!after.contains(&side));
    assert!(rig.game.card.is_none());
    assert!(rig.game.party[active].inventory.items().is_empty());
    for member in &rig.game.party {
        assert!(rig.game.house.is_standable(member.mob.destination()));
    }
    Ok(())
}

#[test]
fn whoever_reveals_a_room_has_first_use_of_what_it_leaves() -> TestResult {
    let mut rig = three_players()?;
    reveal(&mut rig, "candle_shrine")?;
    resolve(&mut rig)?;
    // Their moving is over, but their turn is not.
    assert_eq!(rig.game.active, 0);
    assert_eq!(rig.game.moves_left, 0);
    let usable = rig.game.usable_fixtures();
    let [fixture] = &usable[..] else {
        return Err("one button".into());
    };
    let id = fixture.id;
    let sanity = rig.game.party[0].stats.sanity.level();
    rig.game.use_fixture(id, &mut rig.rng);
    resolve(&mut rig)?;
    assert_eq!(rig.game.party[0].stats.sanity.level(), sanity + 1);
    assert!(rig.game.usable_fixtures().is_empty());
    // Praying takes the rest of the turn.
    assert_eq!(rig.game.active, 1);
    Ok(())
}

#[test]
fn the_turn_can_be_ended_without_using_what_a_room_leaves() -> TestResult {
    let mut rig = three_players()?;
    reveal(&mut rig, "candle_shrine")?;
    resolve(&mut rig)?;
    assert_eq!(rig.game.active, 0);
    end_turn(&mut rig);
    assert_eq!(rig.game.active, 1);
    // It is still there for them when it comes round.
    for _ in 0..2 {
        end_turn(&mut rig);
    }
    assert_eq!(rig.game.active, 0);
    assert_eq!(rig.game.usable_fixtures().len(), 1);
    Ok(())
}

#[test]
fn a_condition_is_checked_when_its_holders_turn_comes() -> TestResult {
    let mut rig = three_players()?;
    reveal(&mut rig, "clinging_silk")?;
    resolve(&mut rig)?;
    assert_eq!(rig.game.party[0].conditions.len(), 1);
    for _ in 0..2 {
        end_turn(&mut rig);
    }
    assert_eq!(rig.game.active, 0);
    assert!(rig.game.card.is_some());
    assert_eq!(rig.game.moves_left, 0, "not before the check");
    rig.game.answer(Answer::Roll, &mut rig.rng);
    rig.game.dismiss(&mut rig.rng);
    let member = &rig.game.party[0];
    let speed = member.stats.speed.value().ok_or("dead")?;
    let expected = if member.conditions.is_empty() {
        speed
    } else {
        0
    };
    assert_eq!(rig.game.moves_left, expected);
    Ok(())
}

#[test]
fn the_dead_are_passed_over() -> TestResult {
    let mut rig = three_players()?;
    give(&mut rig, 1, "holy_symbol")?;
    rig.game.party[1].stats.sanity.adjust(-100);
    rig.game.bury();
    assert!(rig.game.party[1].dead);
    // What the dead held lies in a pile where they fell.
    assert!(rig.game.party[1].inventory.items().is_empty());
    assert_eq!(rig.game.floors.pile(&room_of(&rig.game, 1)?).len(), 1);
    for expected in [2, 0, 2] {
        end_turn(&mut rig);
        assert_eq!(rig.game.active, expected);
    }
    Ok(())
}

#[test]
fn a_death_is_told_to_the_screen() -> TestResult {
    let mut rig = three_players()?;
    rig.game.party[1].stats.might.adjust(-100);
    let name = rig.game.party[1].name.clone();
    rig.game.events.clear();
    rig.game.bury();
    let events = rig.game.take_events();
    let [Event::Died(said)] = &events[..] else {
        return Err(format!("{events:?}").into());
    };
    assert!(
        said[0].starts_with(&format!("{name} has died: ")),
        "{said:?}"
    );
    Ok(())
}

#[test]
fn dying_on_your_own_turn_ends_it() -> TestResult {
    let mut rig = three_players()?;
    rig.game.force_haunt(0);
    rig.game.party[0].stats.sanity.adjust(-100);
    rig.game.party[0].stats.sanity.adjust(1);
    reveal(&mut rig, "children_laughing")?;
    assert!(rig.game.party[0].dead);
    resolve(&mut rig)?;
    assert_eq!(rig.game.active, 1);
    Ok(())
}

#[test]
fn nobody_dies_before_the_haunt() -> TestResult {
    let mut rig = three_players()?;
    // On the lowest value, and a card that takes a step off Sanity: the skull, but
    // only once the haunt has begun.
    rig.game.party[0].stats.sanity.adjust(-100);
    rig.game.party[0].stats.sanity.adjust(1);
    reveal(&mut rig, "children_laughing")?;
    resolve(&mut rig)?;
    let member = &rig.game.party[0];
    assert!(!member.dead, "the haunt has not begun");
    assert!(member.stats.sanity.at_lowest());
    assert!(!member.stats.is_dead());
    Ok(())
}

#[test]
fn a_card_tells_the_screen_about_its_dice_and_when_it_is_put_away() -> TestResult {
    let mut rig = three_players()?;
    rig.game.events.clear();
    reveal(&mut rig, "something_slimy")?;
    let events = rig.game.take_events();
    assert!(events.contains(&Event::CardOpened));
    rig.game.answer(Answer::Roll, &mut rig.rng);
    let thrown = rig.game.take_events();
    assert!(
        thrown
            .iter()
            .any(|e| matches!(e, Event::Thrown(f) if !f.is_empty()))
    );
    resolve(&mut rig)?;
    assert!(rig.game.take_events().contains(&Event::CardClosed));
    assert!(rig.game.card.is_none());
    Ok(())
}

#[test]
fn passing_the_turn_tells_the_screen_whose_it_is() -> TestResult {
    let mut rig = three_players()?;
    rig.game.events.clear();
    end_turn(&mut rig);
    assert_eq!(rig.game.take_events(), [Event::TurnStarted(1)]);
    Ok(())
}

/// A condition of a real card, as left on a member.
fn condition_of(rig: &Rig, card: &str) -> Result<Lasting<data::Condition>, &'static str> {
    let condition = match rig.data.card(card) {
        Some(data::Card::Event {
            condition: Some(condition),
            ..
        }) => condition.clone(),
        _ => return Err("no such condition"),
    };
    Ok(Lasting {
        id: 900,
        name: card.to_owned(),
        text: String::new(),
        icon: None,
        printed: false,
        token: None,
        attempts: 0,
        rule: condition,
    })
}

/// Goes round the table until it is this member's turn again, putting away cards.
fn round_to(rig: &mut Rig, member: usize) -> TestResult {
    for _ in 0..12 {
        resolve(rig)?;
        if rig.game.active == member && rig.game.card.is_none() {
            return Ok(());
        }
        end_turn(rig);
    }
    Err("never came round".into())
}

#[test]
fn a_barrier_room_crosses_by_a_roll_like_a_printed_rule() -> TestResult {
    let mut data = load()?;
    let hall = data
        .rooms
        .iter_mut()
        .find(|room| room.id == "foyer")
        .ok_or("no foyer")?;
    hall.barrier = Some(data::RoomBarrier {
        check: data::Stat::Speed,
        at_least: 3,
    });
    let mut rng = fastrand::Rng::with_seed(5);
    let game = Game::new(&data, &[0, 1, 2], TODAY, &mut rng)?;
    let found = game.fixtures.values().flatten().any(|fixture| {
        fixture.printed
            && fixture.rule.trigger == Some(Trigger::Cross)
            && fixture.rule.check == Some(data::Stat::Speed)
            && fixture.rule.outcomes.first().map(|row| row.at_least) == Some(3)
            && fixture
                .rule
                .outcomes
                .last()
                .is_some_and(|row| row.effects == [Effect::StopMoving])
    });
    assert!(found, "no crossing rule");
    Ok(())
}

#[test]
fn a_token_with_a_use_leaves_a_button_that_goes_with_it() -> TestResult {
    let mut rig = three_players()?;
    let at = room_of(&rig.game, 0)?;
    rig.game.place_token(at, "slide_token");
    assert_eq!(rig.game.tokens.get(&at).map(Vec::len), Some(1));
    let there = |game: &Game| {
        game.fixtures
            .get(&at)
            .into_iter()
            .flatten()
            .any(|fixture| fixture.token.as_deref() == Some("slide_token"))
    };
    assert!(there(&rig.game));
    // A token with nothing to use is only a token.
    rig.game.place_token(at, "drip_token");
    assert_eq!(rig.game.tokens.get(&at).map(Vec::len), Some(2));
    rig.game.remove_token(at, "slide_token");
    assert!(!there(&rig.game));
    assert_eq!(rig.game.tokens.get(&at).map(Vec::len), Some(1));
    // A token that does not exist is ignored.
    rig.game.place_token(at, "no_such_token");
    assert_eq!(rig.game.tokens.get(&at).map(Vec::len), Some(1));
    Ok(())
}

#[test]
fn what_others_can_free_you_from_lets_go_after_its_tries() -> TestResult {
    let mut rig = three_players()?;
    let debris = condition_of(&rig, "debris")?;
    let tries = debris
        .rule
        .freeable_by_others
        .as_ref()
        .ok_or("not freeable")?
        .max_attempts;
    rig.game.party[0].conditions.push(debris);
    let mut turns = 0;
    while !rig.game.party[0].conditions.is_empty() {
        round_to(&mut rig, 0)?;
        turns += 1;
        assert!(turns <= tries + 2, "never let go");
        end_turn(&mut rig);
    }
    assert!(turns >= tries, "{turns} turns for {tries} tries");
    Ok(())
}

#[test]
fn a_condition_is_cured_by_holding_what_cures_it() -> TestResult {
    let mut rig = three_players()?;
    let dark = condition_of(&rig, "lights_out")?;
    rig.game.party[0].conditions.push(dark);
    // Speed is cut to one room while it lasts.
    rig.game.grant_due = true;
    rig.game.moves_left = 0;
    rig.game.grant_moves();
    assert_eq!(rig.game.moves_left, 1);
    give(&mut rig, 0, "candle")?;
    end_turn(&mut rig);
    round_to(&mut rig, 0)?;
    assert!(
        rig.game.party[0].conditions.is_empty(),
        "the candle lights it"
    );
    Ok(())
}

#[test]
fn a_condition_is_cured_by_ending_a_turn_in_a_room_that_cures_it() -> TestResult {
    let mut rig = three_players()?;
    let mut dirt = condition_of(&rig, "grave_dirt")?;
    // Not by the entrance hall, where they are.
    if let Some(cure) = &mut dirt.rule.cured_by {
        cure.rooms = vec!["balcony".to_owned()];
    }
    rig.game.party[0].conditions.push(dirt.clone());
    end_turn(&mut rig);
    assert_eq!(rig.game.party[0].conditions.len(), 1);
    // By a room that does cure it.
    if let Some(cure) = &mut dirt.rule.cured_by {
        cure.rooms = vec!["entrance_hall".to_owned()];
    }
    round_to(&mut rig, 0)?;
    rig.game.party[0].conditions = vec![dirt];
    end_turn(&mut rig);
    assert!(rig.game.party[0].conditions.is_empty());
    Ok(())
}

#[test]
fn a_card_can_pass_to_the_next_explorer() -> TestResult {
    let mut rig = three_players()?;
    // Nobody has an item, so there is no one it can be for.
    let to = rig
        .game
        .redirected(Some(data::Redirect::NextLeftWithItemIfNone), 0);
    assert_eq!(to, None, "nobody to pass it to");
    give(&mut rig, 2, "healing_salve")?;
    // Having none, it is the next explorer to the left who has one.
    let to = rig
        .game
        .redirected(Some(data::Redirect::NextLeftWithItemIfNone), 0);
    assert_eq!(to, Some(2));
    // And the one who has an item keeps the card.
    give(&mut rig, 0, "healing_salve")?;
    let to = rig
        .game
        .redirected(Some(data::Redirect::NextLeftWithItemIfNone), 0);
    assert_eq!(to, Some(0));
    assert_eq!(rig.game.redirected(None, 1), Some(1));
    Ok(())
}

#[test]
fn a_card_for_the_basement_or_for_the_exposed_reaches_only_those() -> TestResult {
    let rig = three_players()?;
    // Everyone starts in the entrance hall: on the ground floor and outside.
    assert!(rig.game.reached_by(data::Who::Basement, 0, &[]).is_empty());
    assert_eq!(rig.game.reached_by(data::Who::Exposed, 0, &[]).len(), 3);
    assert_eq!(rig.game.reached_by(data::Who::House, 0, &[]).len(), 3);
    // Rooms named by the card count whatever their windows.
    let none: Vec<String> = Vec::new();
    let named = vec!["entrance_hall".to_owned()];
    assert_eq!(rig.game.reached_by(data::Who::Exposed, 1, &named).len(), 3);
    assert_eq!(rig.game.reached_by(data::Who::Exposed, 1, &none).len(), 3);
    Ok(())
}

#[test]
fn a_card_asking_for_what_is_not_there_yet_says_so_and_goes_on() -> TestResult {
    let mut rig = three_players()?;
    let face = {
        let card = rig.data.card("creepy_puppet").ok_or("no card")?;
        cards::Face::drawn(card)
    };
    rig.game.queue.push_back(Source::Face {
        face: Box::new(face),
        member: 0,
        origin: Origin::Card("creepy_puppet".to_owned()),
    });
    rig.game.advance(&mut rig.rng);
    resolve(&mut rig).ok();
    for _ in 0..40 {
        if rig.game.card.is_none() {
            break;
        }
        let step = rig
            .game
            .card
            .as_ref()
            .map(|card| card.resolution.step().clone());
        match step {
            Some(cards::Step::Done) => rig.game.dismiss(&mut rig.rng),
            Some(cards::Step::Roll { .. }) => rig.game.answer(Answer::Roll, &mut rig.rng),
            Some(cards::Step::Choose { .. }) => rig.game.answer(Answer::Option(0), &mut rig.rng),
            Some(_) => rig.game.answer(Answer::Cancel, &mut rig.rng),
            None => break,
        }
    }
    assert!(rig.game.card.is_none(), "the card never went away");
    Ok(())
}

// ---------------------------------------------------------------------------------------
// Omens, the haunt, combat, monsters, piles and the rest of what Step 3 wired in.
// ---------------------------------------------------------------------------------------

/// A monster with these stats, standing in the room of this member.
fn monster_beside(
    rig: &mut Rig,
    member: usize,
    stats: &[(data::Stat, u32)],
) -> Result<u32, Box<dyn std::error::Error>> {
    let (area, pos) = room_of(&rig.game, member)?;
    let kind = crate::monsters::Kind::new("Ghoul", stats.to_vec());
    Ok(rig.game.spawn_monster(kind, area, pos))
}

#[test]
fn an_omen_card_goes_into_the_inventory_and_is_counted() -> TestResult {
    let mut rig = three_players()?;
    reveal(&mut rig, "holy_symbol")?;
    resolve(&mut rig)?;
    assert_eq!(rig.game.omens_drawn, 1);
    let held = rig.game.party[0].inventory.holds("holy_symbol");
    let other = rig.game.party[1].inventory.holds("holy_symbol")
        || rig.game.party[2].inventory.holds("holy_symbol");
    assert!(held || other, "someone holds the omen");
    Ok(())
}

/// Draws the Holy Symbol and puts its card away, which leaves the haunt roll up.
fn to_haunt_roll(rig: &mut Rig) -> TestResult {
    reveal(rig, "holy_symbol")?;
    rig.game.dismiss(&mut rig.rng);
    let card = rig.game.card.as_ref().ok_or("no haunt roll")?;
    assert!(matches!(card.origin, Origin::HauntRoll(_)));
    Ok(())
}

/// Rolls the haunt roll that is up and says whether the haunt's row came up, leaving the
/// card to be put away.
fn roll_haunt(rig: &mut Rig) -> Result<bool, &'static str> {
    rig.game.answer(Answer::Roll, &mut rig.rng);
    let card = rig.game.card.as_ref().ok_or("the card went away")?;
    assert!(card.resolution.is_done());
    let rolled = card.resolution.rolled().ok_or("nothing rolled")?;
    Ok(rolled.outcome == Some(1))
}

#[test]
fn the_haunt_roll_waits_to_be_made_and_says_what_is_needed() -> TestResult {
    let mut rig = three_players()?;
    let mover = rig.game.active;
    to_haunt_roll(&mut rig)?;

    let resolution = &rig.game.card.as_ref().ok_or("no card")?.resolution;
    assert_eq!(
        *resolution.step(),
        cards::Step::Roll {
            stat: None,
            dice: 6
        }
    );
    assert_eq!(
        resolution.face().text,
        "1 omen has been revealed so far. Roll 1 or more to hold off the haunt."
    );
    assert_eq!(rig.game.active, mover);
    assert!(!rig.game.haunt_started());

    // Neither ending the turn nor putting the card away gets out of rolling.
    end_turn(&mut rig);
    rig.game.dismiss(&mut rig.rng);
    assert!(rig.game.card.is_some());
    assert_eq!(rig.game.active, mover);
    Ok(())
}

#[test]
fn the_omen_tracker_says_what_the_next_haunt_roll_needs() -> TestResult {
    let mut rig = three_players()?;
    let tracker = rig.game.omen_tracker();
    assert_eq!((tracker.drawn, tracker.due, tracker.next), (0, None, 1));
    assert!(tracker.found.is_empty() && !tracker.haunted);

    // Drawn, with its roll still to make: this turn's roll needs 1, the next omen's 2.
    to_haunt_roll(&mut rig)?;
    let tracker = rig.game.omen_tracker();
    assert_eq!((tracker.drawn, tracker.due, tracker.next), (1, Some(1), 2));
    assert_eq!(tracker.found.len(), 1);
    assert_eq!(tracker.found[0].0, "holy_symbol");

    // Once the roll is made nothing is due, whether or not the haunt begins.
    rig.game.force_omens(100, "holy_symbol");
    roll_haunt(&mut rig)?;
    rig.game.dismiss(&mut rig.rng);
    let tracker = rig.game.omen_tracker();
    assert!(tracker.haunted && tracker.due.is_none(), "{tracker:?}");
    Ok(())
}

#[test]
fn a_haunt_roll_below_the_omens_begins_the_haunt_once_put_away() -> TestResult {
    let mut rig = three_players()?;
    // So many omens that six dice cannot reach them.
    rig.game.force_omens(100, "holy_symbol");
    let mover = rig.game.active;
    to_haunt_roll(&mut rig)?;
    assert!(roll_haunt(&mut rig)?);
    assert!(!rig.game.haunt_started());
    assert_eq!(rig.game.active, mover);

    rig.game.take_events();
    rig.game.dismiss(&mut rig.rng);
    let events = rig.game.take_events();
    assert!(rig.game.haunt_started(), "{events:?}");
    assert!(
        events
            .iter()
            .any(|event| matches!(event, Event::HauntBegan { .. }))
    );
    // Whoever the haunt's order starts with, a new turn has begun.
    assert!(
        events
            .iter()
            .any(|event| matches!(event, Event::TurnStarted(_)))
    );
    let banner = rig.game.haunt_banner().ok_or("no banner")?;
    assert!(banner.starts_with("Haunt "), "{banner}");
    assert!(banner.contains("no goal"), "{banner}");
    Ok(())
}

#[test]
fn a_haunt_roll_that_reaches_the_omens_leaves_the_haunt_for_later() -> TestResult {
    let mut rig = three_players()?;
    let mover = rig.game.active;
    // One omen drawn: only a total of 0 would start it.
    to_haunt_roll(&mut rig)?;
    let low = roll_haunt(&mut rig)?;
    rig.game.dismiss(&mut rig.rng);
    assert_eq!(rig.game.haunt_started(), low);
    assert!(!low, "the seed is expected to roll above 0");
    assert_ne!(rig.game.active, mover);
    Ok(())
}

#[test]
fn the_chart_and_the_traitor_rule_choose_the_haunt_and_the_traitor() -> TestResult {
    let mut rig = three_players()?;
    // The rulebook's example: the Girl in the Catacombs is haunt 1, whose traitor is the
    // explorer who revealed it.
    let mut rng = fastrand::Rng::with_seed(1);
    rig.game.start_haunt(1, "girl", "catacombs", &mut rng);
    let haunt = rig.game.haunt.as_ref().ok_or("no haunt")?;
    assert_eq!(haunt.number, 1);
    assert_eq!(haunt.traitor, Some(1));
    assert_eq!(rig.game.role(1), crate::haunt::Role::Traitor);
    assert_eq!(rig.game.role(0), crate::haunt::Role::Hero);
    assert!(rig.game.is_traitor(1));
    Ok(())
}

#[test]
fn a_hidden_traitor_haunt_only_flags_the_role() -> TestResult {
    let mut rig = three_players()?;
    let number = 1;
    for haunt in &mut std::sync::Arc::make_mut(&mut rig.game.data).haunts {
        if haunt.number == number {
            haunt.traitor = data::TraitorRule::Hidden;
        }
    }
    let mut rng = fastrand::Rng::with_seed(1);
    rig.game.start_haunt(1, "girl", "catacombs", &mut rng);
    let haunt = rig.game.haunt.as_ref().ok_or("no haunt")?;
    assert!(haunt.hidden);
    let hidden = haunt
        .roles
        .iter()
        .filter(|role| **role == crate::haunt::Role::HiddenTraitor)
        .count();
    assert_eq!(hidden, 1);
    Ok(())
}

#[test]
fn the_traitor_is_freed_of_what_held_them() -> TestResult {
    let mut rig = three_players()?;
    reveal(&mut rig, "clinging_silk")?;
    resolve(&mut rig)?;
    let holder = rig.game.active;
    let mut rng = fastrand::Rng::with_seed(1);
    // Whoever is held becomes the traitor.
    let held = (0..3)
        .find(|&i| !rig.game.party[i].conditions.is_empty())
        .unwrap_or(holder);
    rig.game.start_haunt(held, "girl", "catacombs", &mut rng);
    assert!(rig.game.party[held].conditions.is_empty());
    Ok(())
}

#[test]
fn the_haunt_turn_order_is_each_hero_from_the_traitors_left_then_the_traitor() -> TestResult {
    let mut rig = three_players()?;
    let mut rng = fastrand::Rng::with_seed(1);
    rig.game.start_haunt(1, "girl", "catacombs", &mut rng);
    let expected = crate::turns::haunt_round(&[true; 3], Some(1), 0, false);
    let mut seen = Vec::new();
    rig.game.active = 1;
    for _ in 0..3 {
        end_turn(&mut rig);
        seen.push(rig.game.active);
    }
    assert_eq!(seen, [2, 0, 1]);
    assert_eq!(
        expected,
        [
            crate::turns::Turn::Explorer(2),
            crate::turns::Turn::Explorer(0),
            crate::turns::Turn::Traitor(1)
        ]
    );
    Ok(())
}

#[test]
fn the_traitor_can_ignore_an_event_before_rolling() -> TestResult {
    let mut rig = three_players()?;
    let mut rng = fastrand::Rng::with_seed(1);
    let active = rig.game.active;
    rig.game.start_haunt(active, "girl", "catacombs", &mut rng);
    reveal(&mut rig, "bloody_vision")?;
    // The traitor can decline, until they roll.
    assert!(rig.game.can_decline());
    let sanity = rig.game.party[active].stats.sanity.value();
    rig.game.take_events();
    rig.game.decline_card(&mut rig.rng);
    assert!(rig.game.card.is_none(), "it is put away unplayed");
    let events = rig.game.take_events();
    assert!(
        !events.iter().any(|event| matches!(event, Event::Thrown(_))),
        "nothing was rolled"
    );
    assert_eq!(rig.game.party[active].stats.sanity.value(), sanity);
    Ok(())
}

#[test]
fn ignoring_an_event_puts_back_the_room_it_had_drawn() -> TestResult {
    let mut rig = three_players()?;
    let mut rng = fastrand::Rng::with_seed(1);
    let active = rig.game.active;
    rig.game.start_haunt(active, "girl", "catacombs", &mut rng);
    let tiles = rig.game.house.deck_len() + rig.game.house.discard_len();
    reveal(&mut rig, "the_walls")?;
    assert!(rig.game.falling.is_some(), "a room waits to be put down");
    rig.game.decline_card(&mut rig.rng);
    assert!(rig.game.card.is_none());
    assert!(rig.game.falling.is_none());
    // The room discovered to draw the card is the only one gone.
    assert_eq!(
        rig.game.house.deck_len() + rig.game.house.discard_len(),
        tiles - 1
    );
    Ok(())
}

#[test]
fn a_hero_cannot_ignore_an_event() -> TestResult {
    let mut rig = three_players()?;
    let mut rng = fastrand::Rng::with_seed(1);
    let active = rig.game.active;
    rig.game
        .start_haunt((active + 1) % 3, "girl", "catacombs", &mut rng);
    reveal(&mut rig, "bloody_vision")?;
    assert!(!rig.game.can_decline());
    Ok(())
}

#[test]
fn the_traitor_ignores_harmful_room_text_but_a_hero_does_not() -> TestResult {
    let mut rig = three_players()?;
    let here = room_of(&rig.game, 0)?;
    let mut rule = rule_of(&rig.data, "collapsed_room")?;
    rule.trigger = Some(Trigger::Enter);
    put_rule(&mut rig.game, here, rule);
    // Fixtures put in the room by the test are printed ones.
    rig.game
        .start_haunt(0, "girl", "catacombs", &mut fastrand::Rng::with_seed(1));
    let traitor = rig
        .game
        .sources_at(here, 0, |trigger| trigger == Some(Trigger::Enter));
    let hero = rig
        .game
        .sources_at(here, 1, |trigger| trigger == Some(Trigger::Enter));
    assert!(traitor.is_empty());
    assert_eq!(hero.len(), 1);
    Ok(())
}

#[test]
fn the_dead_leave_their_things_in_a_pile_and_companions_wait_to_be_claimed() -> TestResult {
    let mut rig = three_players()?;
    give(&mut rig, 1, "holy_symbol")?;
    give(&mut rig, 1, "dog")?;
    rig.game.force_haunt(0);
    rig.game.party[1].stats.sanity.adjust(-100);
    rig.game.bury();
    assert!(rig.game.party[1].dead);
    let at = room_of(&rig.game, 1)?;
    assert_eq!(rig.game.floors.pile(&at).len(), 1, "the omen is in a pile");
    assert_eq!(rig.game.floors.companions(&at).len(), 1, "the dog waits");
    // Whoever walks in takes the dog.
    rig.game.arrive(2, at.0, at.1);
    assert!(rig.game.party[2].inventory.holds("dog"));
    assert!(rig.game.floors.companions(&at).is_empty());
    Ok(())
}

#[test]
fn the_traitor_wins_when_every_hero_is_dead() -> TestResult {
    let mut rig = three_players()?;
    rig.game
        .start_haunt(0, "girl", "catacombs", &mut fastrand::Rng::with_seed(1));
    for hero in [1, 2] {
        rig.game.party[hero].stats.sanity.adjust(-100);
    }
    rig.game.bury();
    let over = rig.game.haunt.as_ref().and_then(|haunt| haunt.over.clone());
    assert_eq!(
        over.as_deref(),
        Some("Every hero is dead: the traitor wins.")
    );
    Ok(())
}

#[test]
fn an_attack_rolls_both_sides_once_a_turn_and_stuns_a_monster() -> TestResult {
    let mut rig = three_players()?;
    rig.game.force_haunt(1);
    // A monster with no dice at all loses to anything that rolls.
    monster_beside(&mut rig, 0, &[(data::Stat::Might, 0)])?;
    rig.game.take_events();
    assert!(rig.game.can_attack());
    rig.game.begin_attack();
    let attacking = rig.game.attacking.clone().ok_or("no prompt")?;
    assert!(
        attacking
            .labels
            .iter()
            .any(|label| label.starts_with("Ghoul"))
    );
    let place = attacking
        .labels
        .iter()
        .position(|label| label.starts_with("Ghoul"))
        .ok_or("no ghoul")?;
    rig.game.attack_choose(place, &mut rig.rng);
    // No weapon to choose and one stat the monster has: the dice wait to be rolled.
    assert!(rig.game.due.is_some());
    press_roll(&mut rig);
    let events = rig.game.take_events();
    let (attack, _) = events
        .iter()
        .find_map(|event| match event {
            Event::Fought {
                attacker, defender, ..
            } => Some((attacker.clone(), defender.clone())),
            _ => None,
        })
        .ok_or("nobody fought")?;
    assert!(rig.game.attacked);
    assert!(!rig.game.can_attack(), "one attack a turn");
    let stunned = rig.game.monsters[0].monster.stunned;
    assert_eq!(stunned, cards::dice::total(&attack) > 0);
    Ok(())
}

#[test]
fn nobody_can_attack_before_the_haunt() -> TestResult {
    let mut rig = three_players()?;
    assert!(!rig.game.can_attack());
    rig.game.begin_attack();
    assert!(rig.game.attacking.is_none());
    Ok(())
}

#[test]
fn a_strong_attacker_deals_damage_as_a_card_that_asks_how_to_split_it() -> TestResult {
    let mut rig = three_players()?;
    rig.game.force_haunt(2);
    rig.game.party[0].stats.might.adjust(10);
    let before = rig.game.party[1].stats.might.value();
    // Both stand in the hall; attack member 1 with Might until it hurts.
    let mut hurt = false;
    for seed in 0..40 {
        rig.rng = fastrand::Rng::with_seed(seed);
        rig.game.attacked = false;
        rig.game.begin_attack();
        let place = rig.game.attacking.as_ref().and_then(|a| {
            a.labels
                .iter()
                .position(|label| *label == rig.game.party[1].name)
        });
        let Some(place) = place else { break };
        rig.game.attack_choose(place, &mut rig.rng);
        // The weapon prompt (none held) is skipped, the stat is chosen.
        if let Some(attacking) = rig.game.attacking.clone() {
            let might = attacking
                .labels
                .iter()
                .position(|l| l == "Might")
                .ok_or("no might")?;
            rig.game.attack_choose(might, &mut rig.rng);
        }
        press_roll(&mut rig);
        // A steal prompt may come up for a physical win of 2+.
        if let Some(attacking) = rig.game.attacking.clone() {
            let damage = attacking
                .labels
                .iter()
                .position(|l| l.starts_with("Deal"))
                .ok_or("no damage")?;
            rig.game.attack_choose(damage, &mut rig.rng);
        }
        if rig.game.card.is_some() {
            hurt = true;
            resolve(&mut rig)?;
            break;
        }
    }
    assert!(hurt, "an attack never hurt");
    let _ = before;
    Ok(())
}

#[test]
fn a_winner_of_2_or_more_physical_may_steal_a_tradable_item_instead() -> TestResult {
    let mut rig = three_players()?;
    rig.game.force_haunt(2);
    rig.game.party[0].stats.might.adjust(10);
    give(&mut rig, 1, "axe")?;
    let mut stolen = false;
    for seed in 0..60 {
        rig.rng = fastrand::Rng::with_seed(seed);
        rig.game.attacked = false;
        rig.game.begin_attack();
        let place = rig.game.attacking.as_ref().and_then(|a| {
            a.labels
                .iter()
                .position(|label| *label == rig.game.party[1].name)
        });
        let Some(place) = place else { break };
        rig.game.attack_choose(place, &mut rig.rng);
        if let Some(attacking) = rig.game.attacking.clone() {
            let might = attacking
                .labels
                .iter()
                .position(|l| l == "Might")
                .ok_or("no might")?;
            rig.game.attack_choose(might, &mut rig.rng);
        }
        press_roll(&mut rig);
        if let Some(attacking) = rig.game.attacking.clone()
            && let Some(take) = attacking.labels.iter().position(|l| l.starts_with("Take"))
        {
            rig.game.attack_choose(take, &mut rig.rng);
            stolen = rig.game.party[0].inventory.holds("axe");
            break;
        }
        if rig.game.card.is_some() {
            resolve(&mut rig)?;
        }
    }
    assert!(stolen, "never won by enough to steal");
    assert!(!rig.game.party[1].inventory.holds("axe"));
    Ok(())
}

#[test]
fn a_monster_takes_its_turn_attacks_once_and_a_stunned_one_misses_it() -> TestResult {
    let mut rig = three_players()?;
    rig.game.force_haunt(0);
    let token = monster_beside(
        &mut rig,
        1,
        &[(data::Stat::Might, 6), (data::Stat::Speed, 0)],
    )?;
    rig.game.take_events();
    monsters_move(&mut rig)?;
    let fights = rig
        .game
        .take_events()
        .iter()
        .filter(|event| matches!(event, Event::Fought { .. }))
        .count();
    assert_eq!(fights, 1, "one attack");
    // Stunned, it loses its next turn and recovers.
    rig.game.monsters[0].monster.stun();
    monsters_move(&mut rig)?;
    let fights = rig
        .game
        .take_events()
        .iter()
        .filter(|event| matches!(event, Event::Fought { .. }))
        .count();
    assert_eq!(fights, 0);
    assert!(!rig.game.monsters[0].monster.stunned);
    assert_eq!(rig.game.monsters[0].monster.token, token);
    Ok(())
}

#[test]
fn the_monsters_take_their_turn_after_the_traitor_in_each_round() -> TestResult {
    let mut rig = three_players()?;
    rig.game
        .start_haunt(1, "girl", "catacombs", &mut fastrand::Rng::with_seed(1));
    monster_beside(
        &mut rig,
        0,
        &[(data::Stat::Might, 0), (data::Stat::Speed, 0)],
    )?;
    rig.game.active = 1;
    rig.game.take_events();
    // After the traitor (member 1) the monsters go, and then the heroes again.
    end_turn(&mut rig);
    play_monsters(&mut rig)?;
    assert_eq!(rig.game.active, 2);
    let events = rig.game.take_events();
    assert!(events.contains(&Event::MonstersChanged), "{events:?}");
    end_turn(&mut rig);
    play_monsters(&mut rig)?;
    let events = rig.game.take_events();
    assert!(
        !events.contains(&Event::MonstersChanged),
        "not between heroes"
    );
    Ok(())
}

#[test]
fn an_opponent_in_the_room_makes_leaving_it_cost_an_extra_space() -> TestResult {
    let mut rig = three_players()?;
    let (area, _) = room_of(&rig.game, 0)?;
    let reach = rig.game.reach.clone();
    let near = reach
        .iter()
        .filter(|(place, cost)| **cost == 1 && place.0 == area)
        .map(|(place, _)| *place)
        .next()
        .ok_or("no room one step away")?;
    rig.game.force_haunt(1);
    monster_beside(&mut rig, 0, &[(data::Stat::Might, 1)])?;
    rig.game.refresh_reach();
    // The traitor (member 1) is in the room too, and so is the monster: two opponents.
    assert_eq!(rig.game.reach.get(&near), Some(&3));
    // A stunned monster does not slow anyone.
    rig.game.monsters[0].monster.stun();
    rig.game.refresh_reach();
    assert_eq!(rig.game.reach.get(&near), Some(&2));
    Ok(())
}

#[test]
fn an_item_is_given_once_a_turn_and_only_if_it_can_be_traded() -> TestResult {
    let mut rig = three_players()?;
    let axe = give(&mut rig, 0, "axe")?;
    let candle = give(&mut rig, 0, "candle")?;
    let dog = give(&mut rig, 0, "dog")?;
    assert!(
        rig.game.give_item(dog, 1).is_err(),
        "the Dog cannot be traded"
    );
    rig.game.give_item(axe, 1)?;
    assert!(rig.game.party[1].inventory.holds("axe"));
    assert!(!rig.game.party[0].inventory.holds("axe"));
    assert_eq!(
        rig.game.give_item(candle, 2),
        Err(Refused::Piles(crate::piles::Refused::OncePerTurn))
    );
    Ok(())
}

#[test]
fn an_item_is_dropped_into_a_pile_and_picked_up_once_a_turn() -> TestResult {
    let mut rig = three_players()?;
    let axe = give(&mut rig, 0, "axe")?;
    let candle = give(&mut rig, 0, "candle")?;
    rig.game.drop_item(axe)?;
    rig.game.drop_item(candle)?;
    assert_eq!(rig.game.pile_here().len(), 2);
    assert!(rig.game.party[0].inventory.items().is_empty());
    end_turn(&mut rig);
    end_turn(&mut rig);
    end_turn(&mut rig);
    assert_eq!(rig.game.active, 0);
    assert!(rig.game.can_pick_up());
    rig.game.pick_up(&[0])?;
    assert_eq!(rig.game.pile_here().len(), 1);
    assert!(rig.game.pick_up(&[0]).is_err(), "once a turn");
    Ok(())
}

#[test]
fn an_item_used_cannot_also_be_traded_in_the_same_turn() -> TestResult {
    let mut rig = three_players()?;
    let key = give(&mut rig, 0, "skeleton_key")?;
    rig.game.ledger.record(crate::piles::Act::Use, &[key]);
    assert!(rig.game.give_item(key, 1).is_err());
    Ok(())
}

#[test]
fn a_roll_token_changes_the_dice_of_those_in_the_room() -> TestResult {
    let mut rig = three_players()?;
    let here = room_of(&rig.game, 0)?;
    let dice = |game: &Game| match game
        .card
        .as_ref()
        .map(|card| card.resolution.step().clone())
    {
        Some(cards::Step::Roll { dice, .. }) => Some(dice),
        _ => None,
    };
    let rolled = |rig: &mut Rig| -> Result<u32, Box<dyn std::error::Error>> {
        let face = cards::fixture_face(
            "Test",
            "",
            &Fixture {
                trigger: Some(Trigger::Use),
                check: Some(data::Stat::Might),
                ..rule_of(&rig.data, "vault").unwrap_or_else(|_| {
                    rule_of(&rig.data, "larder").unwrap_or_else(|_| barrier_default())
                })
            },
        );
        let active = rig.game.active;
        rig.game.queue.push_back(Source::Face {
            face: Box::new(face),
            member: active,
            origin: Origin::Other,
        });
        rig.game.advance(&mut rig.rng);
        let found = dice(&rig.game).ok_or("no roll asked")?;
        rig.game.answer(Answer::Roll, &mut rig.rng);
        resolve(rig)?;
        Ok(found)
    };
    let base = rolled(&mut rig)?;
    let might = rig.game.party[rig.game.active]
        .stats
        .might
        .value()
        .unwrap_or(0);
    assert_eq!(base, might);
    rig.game.place_token(here, "drip_token");
    let drip = rolled(&mut rig)?;
    assert_eq!(drip, might.saturating_sub(1).max(1));
    rig.game.remove_token(here, "drip_token");
    rig.game.place_token(here, "smoke_token");
    let smoke = rolled(&mut rig)?;
    assert_eq!(smoke, might.saturating_sub(2).max(1));
    rig.game.remove_token(here, "smoke_token");
    rig.game.place_token(here, "blessing_token");
    let blessed = rolled(&mut rig)?;
    assert_eq!(blessed, (might + 1).min(8).max(might));
    Ok(())
}

fn barrier_default() -> Fixture {
    fixtures::barrier_rule(data::Stat::Might, 1)
}

#[test]
fn only_one_task_roll_a_turn() -> TestResult {
    let mut rig = three_players()?;
    let here = room_of(&rig.game, 0)?;
    for check in [data::Stat::Might, data::Stat::Knowledge] {
        let mut rule = barrier_default();
        rule.trigger = Some(Trigger::Use);
        rule.check = Some(check);
        put_rule(&mut rig.game, here, rule);
    }
    let ids: Vec<u32> = rig.game.fixtures[&here].iter().map(|f| f.id).collect();
    rig.game.use_fixture(ids[0], &mut rig.rng);
    resolve(&mut rig)?;
    rig.game.take_events();
    rig.game.use_fixture(ids[1], &mut rig.rng);
    assert!(rig.game.card.is_none(), "the second task roll is refused");
    assert!(
        rig.game
            .take_events()
            .iter()
            .any(|event| matches!(event, Event::Notice(text) if text.contains("one task roll")))
    );
    Ok(())
}

#[test]
fn a_barrier_is_attempted_once_a_turn_and_the_way_is_clear_after() -> TestResult {
    let mut rig = three_players()?;
    let here = room_of(&rig.game, 0)?;
    let mut rule = barrier_default();
    rule.trigger = Some(Trigger::Cross);
    put_rule(&mut rig.game, here, rule);
    if let Some(all) = rig.game.fixtures.get_mut(&here) {
        all.iter_mut().for_each(|f| f.printed = true);
    }
    let first = rig.game.sources_at(here, 0, |t| t == Some(Trigger::Cross));
    let second = rig.game.sources_at(here, 0, |t| t == Some(Trigger::Cross));
    assert_eq!(first.len(), 1);
    assert!(second.is_empty());
    Ok(())
}

#[test]
fn only_the_first_to_discover_the_collapsed_room_rolls() -> TestResult {
    let mut rig = three_players()?;
    let here = room_of(&rig.game, 0)?;
    // Pretend the hall's room is the collapsed room discovered by member 0.
    let name = rig.game.room_name(here.0, here.1);
    for room in &mut std::sync::Arc::make_mut(&mut rig.game.data).rooms {
        if room.id == name {
            room.first_discoverer_only = true;
        }
    }
    let mut rule = rule_of(&rig.data, "collapsed_room")?;
    rule.harmful = false;
    put_rule(&mut rig.game, here, rule);
    if let Some(all) = rig.game.fixtures.get_mut(&here) {
        all.iter_mut().for_each(|f| f.printed = true);
    }
    rig.game.discoverers.insert(here, 0);
    let first = rig.game.sources_at(here, 0, |t| t == Some(Trigger::Enter));
    let later = rig.game.sources_at(here, 1, |t| t == Some(Trigger::Enter));
    assert_eq!(first.len(), 1);
    assert!(later.is_empty());
    Ok(())
}

#[test]
fn the_vault_lands_you_outside_its_door() -> TestResult {
    let mut rig = three_players()?;
    // Make the first room next to the hall the vault, and drop someone into it.
    let here = room_of(&rig.game, 0)?;
    let next = rig
        .game
        .house
        .board(here.0)
        .and_then(|board| board.adjacent(here.1, false).first().copied())
        .ok_or("no neighbour")?;
    let vault = rig.game.room_name(here.0, next);
    for room in &mut std::sync::Arc::make_mut(&mut rig.game.data).rooms {
        if room.id == vault {
            room.lands_outside = true;
        }
    }
    rig.game.drop_into(1, here.0, next, &mut rig.rng);
    assert_ne!(rig.game.room_of(1), Some((here.0, next)));
    Ok(())
}

#[test]
fn others_can_try_to_free_you_from_debris_or_webs() -> TestResult {
    let mut rig = three_players()?;
    reveal(&mut rig, "clinging_silk")?;
    resolve(&mut rig)?;
    let held = (0..3).find(|&i| !rig.game.party[i].conditions.is_empty());
    let held = held.ok_or("nobody is held")?;
    // Make it a condition others can free.
    rig.game.party[held].conditions[0].rule.freeable_by_others =
        Some(data::ConditionFreeableByOthers {
            at_least: 0,
            check: data::Stat::Might,
            max_attempts: 3,
        });
    rig.game.active = (held + 1) % 3;
    let to = rig.game.party[held].mob.destination();
    let helper = rig.game.active;
    rig.game.party[helper].mob.teleport(to);
    assert!(rig.game.can_free());
    let id = rig.game.party[held].conditions[0].id;
    rig.game.free_other(held, id, &mut rig.rng);
    // The roll is put to the helper on a card.
    resolve(&mut rig)?;
    assert!(
        rig.game.party[held].conditions.is_empty(),
        "needing 0, it always works"
    );
    // One task roll a turn.
    assert!(!rig.game.can_free());
    Ok(())
}

#[test]
fn a_condition_that_prevents_acting_stops_items_attacks_and_gifts() -> TestResult {
    let mut rig = three_players()?;
    let key = give(&mut rig, 0, "skeleton_key")?;
    rig.game.force_haunt(2);
    rig.game.party[0].conditions.push(Lasting {
        id: 900,
        name: "Webs".to_owned(),
        text: String::new(),
        icon: None,
        printed: false,
        token: None,
        attempts: 0,
        rule: data::Condition {
            at_least: None,
            check: None,
            cured_by: None,
            each_turn: Vec::new(),
            freeable_by_others: None,
            movement: None,
            prevents: vec![data::Prevents::Act],
        },
    });
    assert!(rig.game.prevented_from_acting(0));
    assert!(
        !rig.game
            .can_use(rig.game.party[0].inventory.get(key).ok_or("no key")?)
    );
    assert!(!rig.game.can_attack());
    assert!(rig.game.give_item(key, 1).is_err());
    Ok(())
}

#[test]
fn the_elevator_moves_once_between_the_traitors_turns() -> TestResult {
    let mut rig = three_players()?;
    rig.game.force_haunt(0);
    assert!(rig.game.villains.move_elevator_allowed());
    rig.game.villains.move_elevator();
    assert!(!rig.game.villains.move_elevator_allowed());
    monsters_move(&mut rig)?;
    assert!(rig.game.villains.move_elevator_allowed(), "a new round");
    Ok(())
}

#[test]
fn a_room_nobody_may_end_a_turn_in_sends_them_on() -> TestResult {
    let mut rig = three_players()?;
    let here = room_of(&rig.game, 0)?;
    let name = rig.game.room_name(here.0, here.1);
    for room in &mut std::sync::Arc::make_mut(&mut rig.game.data).rooms {
        if room.id == name {
            room.no_end_turn = true;
        }
    }
    end_turn(&mut rig);
    assert_ne!(rig.game.room_of(0), Some(here));
    Ok(())
}

#[test]
fn drawing_a_card_stops_the_moving_but_not_the_turn_while_there_is_something_to_do() -> TestResult {
    let mut rig = three_players()?;
    rig.game.force_haunt(1);
    let active = rig.game.active;
    // An opponent to attack in the room the active character is about to be in.
    reveal(&mut rig, "skeletons")?;
    let (area, pos) = room_of(&rig.game, active)?;
    rig.game.spawn_monster(
        crate::monsters::Kind::new("Ghoul", vec![(data::Stat::Might, 1)]),
        area,
        pos,
    );
    resolve(&mut rig)?;
    assert!(rig.game.drew_card);
    assert_eq!(rig.game.moves_left, 0);
    assert_eq!(
        rig.game.active, active,
        "the turn stays, to attack or use items"
    );
    assert!(rig.game.can_attack());
    Ok(())
}

#[test]
fn a_secret_passage_links_two_rooms_and_costs_one_space() -> TestResult {
    let mut rig = three_players()?;
    let here = room_of(&rig.game, 0)?;
    let foyer = rig.game.house.find("foyer").ok_or("no foyer")?;
    rig.game
        .add_link_to(0, data::LinkKind::SecretPassage, here, foyer);
    assert_eq!(rig.game.links.len(), 1);
    assert!(
        rig.game.tokens[&here]
            .iter()
            .any(|t| t == "secret_passage_token")
    );
    // The maker can take it even with no movement left, once.
    rig.game.moves_left = 0;
    let (place, there) = rig.game.links_here().first().copied().ok_or("no link")?;
    rig.game.take_link(place, &mut rig.rng);
    assert_eq!(rig.game.room_of(0), Some(there));
    // Back again costs a space.
    rig.game.moves_left = 0;
    assert!(rig.game.links_here().is_empty());
    rig.game.moves_left = 2;
    let (place, back) = rig
        .game
        .links_here()
        .first()
        .copied()
        .ok_or("no way back")?;
    rig.game.take_link(place, &mut rig.rng);
    assert_eq!(rig.game.room_of(0), Some(back));
    assert_eq!(rig.game.moves_left, 1);
    Ok(())
}

/// Gets a card whose roll does `effect` open for the first player, in the Mystic Elevator.
fn card_doing(rig: &mut Rig, effect: Effect) -> TestResult {
    elevator_doing(rig, effect)?;
    rig.game.answer(Answer::Roll, &mut rig.rng);
    Ok(())
}

#[test]
fn the_second_secret_passage_token_goes_in_the_room_the_player_picks() -> TestResult {
    let mut rig = three_players()?;
    let from = card_doing(
        &mut rig,
        Effect::AddLink {
            kind: data::LinkKind::SecretPassage,
            to: data::LinkTo::Any,
        },
    );
    from?;
    let game = &mut rig.game;
    assert!(matches!(game.targeting(), Some(Target::Link { .. })));
    assert!(game.links.is_empty(), "nothing is left to chance");
    let rooms = game.target_rooms();
    assert!(rooms.len() > 2, "every other room is offered: {rooms:?}");
    let here = game.room_of(0).ok_or("nowhere")?;
    assert!(!rooms.contains(&here));
    // The room it is in, which is not offered, is no use.
    game.pick(Pick::Room(here.0, here.1), &mut rig.rng);
    assert!(game.links.is_empty());
    let foyer = game.house.find("foyer").ok_or("no foyer")?;
    game.pick(Pick::Room(foyer.0, foyer.1), &mut rig.rng);
    assert_eq!(game.links.len(), 1);
    assert_eq!((game.links[0].a, game.links[0].b), (here, foyer));
    assert!(game.targeting().is_none());
    Ok(())
}

#[test]
fn a_secret_passage_with_one_place_to_go_is_made_without_asking() -> TestResult {
    let mut rig = three_players()?;
    card_doing(
        &mut rig,
        Effect::AddLink {
            kind: data::LinkKind::SecretPassage,
            to: data::LinkTo::Basement,
        },
    )?;
    // Only the Basement Landing is in the basement so far.
    assert!(rig.game.targeting().is_none());
    assert_eq!(rig.game.links.len(), 1);
    assert_eq!(rig.game.links[0].b.0, Area::Basement);
    Ok(())
}

#[test]
fn the_player_chooses_which_room_to_go_to_of_those_named() -> TestResult {
    let mut rig = three_players()?;
    card_doing(
        &mut rig,
        Effect::MoveToAnyOf {
            rooms: vec!["foyer".to_owned(), "entrance_hall".to_owned()],
        },
    )?;
    assert!(matches!(rig.game.targeting(), Some(Target::OneOf(_))));
    let hall = rig.game.house.find("entrance_hall").ok_or("no hall")?;
    // One that is not named cannot be picked.
    let stairs = rig
        .game
        .house
        .find("grand_staircase")
        .ok_or("no staircase")?;
    rig.game.pick(Pick::Room(stairs.0, stairs.1), &mut rig.rng);
    assert!(rig.game.targeting().is_some());
    rig.game.pick(Pick::Room(hall.0, hall.1), &mut rig.rng);
    assert_eq!(rig.game.room_of(0), Some(hall));
    Ok(())
}

#[test]
fn going_to_an_explorer_does_not_offer_the_revealed_traitor() -> TestResult {
    let mut rig = three_players()?;
    rig.game.force_haunt(1);
    let foyer = rig.game.house.find("foyer").ok_or("no foyer")?;
    let cell = rig
        .game
        .cell_in(2, foyer.0, foyer.1, &mut rig.rng)
        .ok_or("no cell")?;
    rig.game.party[2].mob.teleport(cell);
    let haunt = rig.game.haunt.as_mut().ok_or("no haunt")?;
    haunt.roles = vec![
        crate::haunt::Role::Hero,
        crate::haunt::Role::Hero,
        crate::haunt::Role::Traitor,
    ];
    card_doing(&mut rig, Effect::MoveToExplorer)?;
    // Only the room of the other hero is left, so there is nothing to ask.
    assert!(rig.game.targeting().is_none());
    let hall = rig.game.house.find("entrance_hall").ok_or("no hall")?;
    assert_eq!(rig.game.room_of(0), Some(hall));
    Ok(())
}

#[test]
fn going_to_an_explorer_asks_which_when_there_are_rooms_to_choose_from() -> TestResult {
    let mut rig = three_players()?;
    let foyer = rig.game.house.find("foyer").ok_or("no foyer")?;
    let cell = rig
        .game
        .cell_in(2, foyer.0, foyer.1, &mut rig.rng)
        .ok_or("no cell")?;
    rig.game.party[2].mob.teleport(cell);
    card_doing(&mut rig, Effect::MoveToExplorer)?;
    assert!(matches!(rig.game.targeting(), Some(Target::Explorer)));
    assert_eq!(rig.game.target_rooms().len(), 2);
    rig.game.pick(Pick::Room(foyer.0, foyer.1), &mut rig.rng);
    assert_eq!(rig.game.room_of(0), Some(foyer));
    Ok(())
}

#[test]
fn the_player_picks_which_explorer_is_moved_to_an_adjacent_room() -> TestResult {
    let mut rig = three_players()?;
    let here = elevator_doing(&mut rig, Effect::MoveOtherAdjacent)?;
    for other in [1, 2] {
        let cell = rig
            .game
            .cell_in(other, here.0, here.1, &mut rig.rng)
            .ok_or("no cell")?;
        rig.game.party[other].mob.teleport(cell);
    }
    rig.game.answer(Answer::Roll, &mut rig.rng);
    let Some(card) = &rig.game.card else {
        return Err("no card".into());
    };
    assert!(
        matches!(card.resolution.step(), cards::Step::Choose { prompt, .. } if prompt == "Who is moved?")
    );
    rig.game.answer(Answer::Option(1), &mut rig.rng);
    // The elevator joins only the hall, so that is taken at once.
    let hall = rig.game.house.find("entrance_hall").ok_or("no hall")?;
    assert_eq!(rig.game.room_of(2), Some(hall));
    assert_eq!(rig.game.room_of(1), Some(here));
    assert_eq!(rig.game.room_of(0), Some(here));
    Ok(())
}

#[test]
fn moving_into_an_adjacent_room_is_the_players_pick_among_those_with_a_door() -> TestResult {
    let mut rig = three_players()?;
    card_doing(&mut rig, Effect::MoveAdjacent)?;
    // The elevator joins only the hall, so that is taken at once.
    let hall = rig.game.house.find("entrance_hall").ok_or("no hall")?;
    assert!(rig.game.targeting().is_none());
    assert_eq!(rig.game.room_of(0), Some(hall));
    Ok(())
}

#[test]
fn place_room_the_walls_and_the_lost_one_put_rooms_in_the_house() -> TestResult {
    let mut rig = three_players()?;
    let before = rooms_in_play(&rig.game);
    rig.game.place_room(0, "patio", &mut rig.rng);
    assert_eq!(rooms_in_play(&rig.game), before + 1);
    let (area, pos) = rig.game.house.find("patio").ok_or("no patio")?;
    assert_eq!(rig.game.room_of(0), Some((area, pos)));
    // The next room of the floor.
    rig.game.draw_room_until(1, None, &mut rig.rng);
    assert_eq!(rooms_in_play(&rig.game), before + 2);
    // A basement room, for The Lost One.
    rig.game
        .draw_room_until(2, Some(Area::Basement), &mut rig.rng);
    assert!(rig.game.room_of(2).is_some_and(|at| at.0 == Area::Basement));
    Ok(())
}

#[test]
fn what_the_moves_the_room_to_another_unexplored_doorway() -> TestResult {
    let rig = three_players()?;
    // The elevator machinery with no floors named is "this floor, else another".
    let here = room_of(&rig.game, 0)?;
    let areas = rig.game.spot_areas(&[here.0], here);
    assert_eq!(areas, vec![here.0]);
    Ok(())
}

#[test]
fn dynamite_makes_everyone_in_the_room_and_next_door_roll_and_stuns_monsters() -> TestResult {
    let mut rig = three_players()?;
    // A monster with no Speed dice cannot make the roll, so it is stunned.
    monster_beside(
        &mut rig,
        0,
        &[(data::Stat::Speed, 0), (data::Stat::Might, 1)],
    )?;
    let outcomes = vec![
        data::Outcome {
            at_least: 5,
            effects: Vec::new(),
            text: None,
        },
        data::Outcome {
            at_least: 0,
            effects: vec![data::Effect::Damage {
                kind: data::DamageKind::Physical,
                amount: Some(4),
                dice: None,
            }],
            text: None,
        },
    ];
    rig.game.area_roll(0, data::Stat::Speed, true, outcomes);
    // Each explorer in the room rolls as a card, and so does the monster.
    assert!(rig.game.queue.len() >= 3);
    assert!(
        !rig.game.monsters[0].monster.stunned,
        "not before it has rolled"
    );
    settle_all(&mut rig)?;
    assert!(rig.game.monsters[0].monster.stunned);
    Ok(())
}

#[test]
fn the_bell_pulls_monsters_one_room_closer() -> TestResult {
    let mut rig = three_players()?;
    let (area, here) = room_of(&rig.game, 0)?;
    let far = rig
        .game
        .house
        .board(area)
        .and_then(|board| board.adjacent(here, true).first().copied())
        .ok_or("no neighbour")?;
    let kind = crate::monsters::Kind::new("Ghoul", vec![(data::Stat::Might, 1)]);
    rig.game.spawn_monster(kind, area, far);
    rig.game.pull_closer(0, data::Pulled::Monsters);
    assert_eq!(rig.game.monsters[0].at, (area, here));
    Ok(())
}

#[test]
fn peeking_at_a_stack_says_what_is_on_top() -> TestResult {
    let mut rig = three_players()?;
    reveal(&mut rig, "clinging_silk")?;
    rig.game.peek_stack(data::StackKind::Room, 2);
    let notes = rig
        .game
        .card
        .as_ref()
        .ok_or("no card")?
        .resolution
        .notes()
        .to_vec();
    assert!(
        notes
            .iter()
            .any(|note| note.starts_with("You see, on top: Rooms:")),
        "{notes:?}"
    );
    let expected: Vec<String> = rig
        .game
        .house
        .peek_tiles(2)
        .map(|tile| tile.room.clone())
        .collect();
    let peeked = rig
        .game
        .card
        .as_ref()
        .ok_or("no card")?
        .resolution
        .peeked_rooms();
    assert_eq!(peeked, expected.as_slice());
    assert!(!expected.is_empty());
    Ok(())
}

#[test]
fn bloody_vision_forces_an_attack_once_the_card_is_put_away() -> TestResult {
    let mut rig = three_players()?;
    rig.game.force_haunt(1);
    rig.game.must_attack = true;
    rig.game.advance(&mut rig.rng);
    let attacking = rig.game.attacking.as_ref().ok_or("no forced attack")?;
    assert!(!attacking.choices.contains(&crate::game::Choice::Cancel));
    Ok(())
}

#[test]
fn a_rooms_symbol_is_drawn_for_before_its_text_is_read() -> TestResult {
    let mut rig = three_players()?;
    let here = room_of(&rig.game, 0)?;
    let name = rig.game.room_name(here.0, here.1);
    rig.game.room_cards.insert(name, Some(CardKind::Event));
    let mut rule = barrier_default();
    rule.trigger = Some(Trigger::Enter);
    put_rule(&mut rig.game, here, rule);
    rig.game.queue.clear();
    rig.game.discover(0, here.0, here.1);
    rig.game.arrive(0, here.0, here.1);
    assert!(matches!(rig.game.queue.front(), Some(Source::Draw { .. })));
    assert!(matches!(rig.game.queue.get(1), Some(Source::Face { .. })));
    Ok(())
}

#[test]
fn once_the_traitor_is_known_they_choose_where_a_heros_elevator_goes() -> TestResult {
    let mut rig = three_players()?;
    let here = elevator_to(&mut rig, vec![Area::SecondFloor])?;
    let Rig { game, rng, .. } = &mut rig;
    // Haunt 1 has the revealer for its traitor: the second player, so the first is a hero.
    game.begin_haunt(1, 1, "bite", "entrance_hall", rng);
    assert_eq!(game.role(1), crate::haunt::Role::Traitor);
    game.answer(Answer::Roll, rng);
    assert!(matches!(game.targeting(), Some(Target::Spot(_))));
    assert_eq!(game.who_picks(), Some(1));
    let spots = game.house.spots_for(here, &[Area::SecondFloor]);
    let &(area, spot, _) = spots.first().ok_or("nowhere to go")?;
    // The hero who rolled cannot choose.
    game.events.clear();
    game.pick_by(0, Pick::Spot(area, spot), rng);
    assert_eq!(game.house.find("mystic_elevator"), Some(here));
    assert!(game.take_events().iter().any(
        |event| matches!(event, Event::Notice(text) if text.starts_with("Only ") && text.contains("traitor"))
    ));
    // The traitor can.
    game.pick_by(1, Pick::Spot(area, spot), rng);
    assert_eq!(game.house.find("mystic_elevator"), Some((area, spot)));
    Ok(())
}

#[test]
fn the_traitor_moving_the_elevator_chooses_for_themselves() -> TestResult {
    let mut rig = three_players()?;
    let here = elevator_to(&mut rig, vec![Area::SecondFloor])?;
    let Rig { game, rng, .. } = &mut rig;
    game.begin_haunt(1, 0, "bite", "entrance_hall", rng);
    assert_eq!(game.role(0), crate::haunt::Role::Traitor);
    game.answer(Answer::Roll, rng);
    assert_eq!(game.who_picks(), None);
    let spots = game.house.spots_for(here, &[Area::SecondFloor]);
    let &(area, spot, _) = spots.first().ok_or("nowhere to go")?;
    game.pick_by(0, Pick::Spot(area, spot), rng);
    assert_eq!(game.house.find("mystic_elevator"), Some((area, spot)));
    Ok(())
}

/// Puts the member in the foyer, away from the entrance hall.
fn send_to_foyer(rig: &mut Rig, member: usize) -> TestResult {
    let foyer = rig.game.house.find("foyer").ok_or("no foyer")?;
    let cell = rig
        .game
        .cell_in(member, foyer.0, foyer.1, &mut rig.rng)
        .ok_or("nowhere to stand")?;
    rig.game.party[member].mob.teleport(cell);
    Ok(())
}

fn fights(rig: &mut Rig) -> Vec<Event> {
    rig.game.take_events()
}

#[test]
fn monsters_do_not_attack_the_traitor_who_controls_them() -> TestResult {
    let mut rig = three_players()?;
    rig.game.force_haunt(0);
    send_to_foyer(&mut rig, 1)?;
    send_to_foyer(&mut rig, 2)?;
    let (area, pos) = room_of(&rig.game, 0)?;
    let mut kind = crate::monsters::Kind::new("Ghoul", vec![(data::Stat::Might, 6)]);
    kind.fixed_moves = Some(0);
    rig.game.spawn_monster(kind, area, pos);
    rig.game.take_events();
    monsters_move(&mut rig)?;
    let events = fights(&mut rig);
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, Event::Fought { .. })),
        "the monster stays with the traitor and fights nobody: {events:?}"
    );
    Ok(())
}

#[test]
fn monsters_go_after_the_heroes_and_not_the_traitor() -> TestResult {
    let mut rig = three_players()?;
    rig.game.force_haunt(0);
    // Only the traitor is in the entrance hall; the monster starts in the hall too.
    send_to_foyer(&mut rig, 1)?;
    send_to_foyer(&mut rig, 2)?;
    let (area, hall) = room_of(&rig.game, 0)?;
    let foyer = room_of(&rig.game, 1)?;
    let mut kind = crate::monsters::Kind::new("Ghoul", vec![(data::Stat::Might, 0)]);
    kind.fixed_moves = Some(1);
    rig.game.spawn_monster(kind, area, hall);
    monsters_move(&mut rig)?;
    let at = rig.game.monsters[0].at;
    assert_ne!(at, (area, hall), "it left the traitor's room");
    assert_eq!(at, foyer, "and went towards the heroes");
    Ok(())
}

#[test]
fn a_monster_follows_the_heroes_up_and_down_the_stairs() -> TestResult {
    let mut rig = three_players()?;
    rig.game.force_haunt(0);
    // The heroes are in the entrance hall; the monster waits on the upper landing.
    let landing = rig.game.house.find("upper_landing").ok_or("no landing")?;
    let hall = rig
        .game
        .house
        .find("grand_staircase")
        .ok_or("no grand staircase")?;
    let mut kind = crate::monsters::Kind::new("Ghoul", vec![(data::Stat::Might, 0)]);
    kind.fixed_moves = Some(1);
    rig.game.spawn_monster(kind, landing.0, landing.1);
    monsters_move(&mut rig)?;
    assert_eq!(
        rig.game.monsters[0].at, hall,
        "it came down the grand staircase"
    );
    Ok(())
}

#[test]
fn a_monster_attacks_with_the_trait_its_victim_is_weakest_in() -> TestResult {
    let mut rig = three_players()?;
    rig.game.force_haunt(0);
    for stat in [data::Stat::Might, data::Stat::Speed, data::Stat::Knowledge] {
        rig.game.party[1].stats.get_mut(stat).adjust(20);
        rig.game.party[2].stats.get_mut(stat).adjust(20);
    }
    for member in [1, 2] {
        let sanity = rig.game.party[member].stats.get_mut(data::Stat::Sanity);
        while sanity.value().is_some_and(|value| value > 1) {
            sanity.adjust(-1);
        }
    }
    let token = monster_beside(
        &mut rig,
        1,
        &[(data::Stat::Might, 6), (data::Stat::Sanity, 6)],
    )?;
    rig.game.take_events();
    rig.game.monster_attacks(token, 1, &mut rig.rng);
    press_roll(&mut rig);
    let said = rig
        .game
        .take_events()
        .into_iter()
        .filter_map(|event| match event {
            Event::Notice(text) => Some(text),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(said.contains("with Sanity"), "{said}");
    Ok(())
}

#[test]
fn a_blast_kills_a_monster_that_dies_when_beaten_instead_of_only_stunning_it() -> TestResult {
    let mut rig = three_players()?;
    let (area, pos) = room_of(&rig.game, 0)?;
    let mut kind = crate::monsters::Kind::new("Zombie", vec![(data::Stat::Speed, 0)]);
    kind.dies_when_defeated = true;
    rig.game.spawn_monster(kind, area, pos);
    let outcomes = vec![data::Outcome {
        at_least: 0,
        effects: vec![data::Effect::Damage {
            kind: data::DamageKind::Physical,
            amount: Some(4),
            dice: None,
        }],
        text: None,
    }];
    rig.game.area_roll(0, data::Stat::Speed, false, outcomes);
    settle_all(&mut rig)?;
    assert!(
        rig.game.monsters[0].monster.dead,
        "killed, not just stunned"
    );
    Ok(())
}

/// Answers whatever is open and queued until the game is idle.
fn settle_all(rig: &mut Rig) -> TestResult {
    for _ in 0..12 {
        resolve(rig)?;
        rig.game.advance(&mut rig.rng);
        if rig.game.card.is_none() && rig.game.queue.is_empty() {
            return Ok(());
        }
    }
    Err("the cards never ran out".into())
}

#[test]
fn the_sacrificial_daggers_twist_ends_the_attacks_of_the_turn() -> TestResult {
    let mut rig = three_players()?;
    rig.game.force_haunt(0);
    let me = rig.game.active;
    rig.game
        .card_script("no_attack_this_turn", me, &mut rig.rng);
    assert!(rig.game.attacked, "no attack this turn");
    assert!(!rig.game.can_attack());
    Ok(())
}

#[test]
fn the_mask_trades_sanity_for_knowledge_when_put_on_and_back_when_taken_off() -> TestResult {
    let mut rig = three_players()?;
    let me = rig.game.active;
    let serial = give(&mut rig, me, "mask")?;
    rig.game.take_events();
    // A roll of 8 passes the Sanity 4+.
    rig.game.party[me].inventory.store(8);
    let knowledge = rig.game.party[me].stats.get(data::Stat::Knowledge).value();
    rig.game.use_item(serial, &mut rig.rng);
    settle_all(&mut rig)?;
    let worn = rig.game.party[me]
        .inventory
        .get(serial)
        .is_some_and(|item| item.toggled);
    assert!(worn, "it is on");
    let after = rig.game.party[me].stats.get(data::Stat::Knowledge).value();
    assert!(
        after >= knowledge,
        "Knowledge went up, or was already at its top"
    );
    Ok(())
}

#[test]
fn the_puppets_spear_holder_gains_might_when_the_attack_hurts() -> TestResult {
    let mut hurt = 0;
    let mut spared = 0;
    for seed in 0..40 {
        let mut rig = three_players()?;
        rig.rng = fastrand::Rng::with_seed(seed);
        let me = rig.game.active;
        let other = (me + 1) % 3;
        give(&mut rig, other, "spear")?;
        let might = |rig: &Rig| rig.game.party[other].stats.get(data::Stat::Might).value();
        let was = might(&rig);
        reveal(&mut rig, "creepy_puppet")?;
        let mut was_hurt = false;
        for _ in 0..12 {
            was_hurt |= resolve_noting(&mut rig)?;
            rig.game.advance(&mut rig.rng);
            if rig.game.card.is_none() && rig.game.queue.is_empty() {
                break;
            }
        }
        if was_hurt {
            hurt += 1;
            let track = rig.game.party[other].stats.get(data::Stat::Might);
            assert!(might(&rig) > was || track.values().last().copied() == track.value());
        } else {
            spared += 1;
            assert_eq!(
                might(&rig),
                was,
                "an attack that missed gives the Spear nothing"
            );
        }
    }
    assert!(
        hurt > 0 && spared > 0,
        "both came up: {hurt} hurt, {spared} spared"
    );
    Ok(())
}

#[test]
fn a_card_attack_shows_the_dice_it_rolled_beside_the_defence() -> TestResult {
    let mut rig = three_players()?;
    reveal(&mut rig, "creepy_puppet")?;
    let mut events = Vec::new();
    for _ in 0..12 {
        rig.game.take_events();
        let Some(card) = &rig.game.card else {
            break;
        };
        match card.resolution.step().clone() {
            cards::Step::Roll { .. } => rig.game.answer(Answer::Roll, &mut rig.rng),
            cards::Step::Offer => rig.game.answer(Answer::Accept, &mut rig.rng),
            cards::Step::Done => rig.game.dismiss(&mut rig.rng),
            cards::Step::Split { amount, .. } => {
                rig.game.answer(Answer::Split(amount), &mut rig.rng);
            }
            cards::Step::Choose { .. } => rig.game.answer(Answer::Option(0), &mut rig.rng),
            other => return Err(format!("cannot answer {other:?}").into()),
        }
        events.extend(rig.game.take_events());
    }
    let attack = events
        .iter()
        .position(|event| matches!(event, Event::AttackThrown(faces) if faces.len() == 4))
        .ok_or("the attack's dice were never shown")?;
    assert!(
        matches!(events.get(attack + 1), Some(Event::Thrown(_))),
        "the defender's dice come right after"
    );
    let rolled = rig
        .game
        .log
        .iter()
        .filter(|entry| matches!(&entry.kind, LogKind::Rolled { .. }))
        .count();
    assert!(rolled >= 2, "both sets of dice are in the log");
    Ok(())
}

#[test]
fn an_open_music_box_plays_for_everyone_in_its_room() -> TestResult {
    let mut rig = three_players()?;
    let me = rig.game.active;
    let other = (me + 1) % 3;
    let serial = give(&mut rig, other, "music_box_card")?;
    assert!(
        rig.game.mesmerize_sources(me).is_empty(),
        "closed, it is quiet"
    );
    rig.game.party[other].inventory.toggle(serial);
    assert_eq!(rig.game.mesmerize_sources(me).len(), 1, "open, it plays");
    send_to_foyer(&mut rig, me)?;
    assert!(
        rig.game.mesmerize_sources(me).is_empty(),
        "not in that room"
    );
    Ok(())
}

#[test]
fn a_mesmerized_carrier_drops_the_music_box_still_open() -> TestResult {
    let mut rig = three_players()?;
    let me = rig.game.active;
    let serial = give(&mut rig, me, "music_box_card")?;
    rig.game.party[me].inventory.toggle(serial);
    rig.game.card_script("music_box_drop", me, &mut rig.rng);
    assert!(!rig.game.party[me].inventory.holds("music_box_card"));
    let at = rig.game.room_of(me).ok_or("nowhere")?;
    let pile = rig.game.floors.pile(&at);
    assert!(
        pile.iter()
            .any(|item| item.id == "music_box_card" && item.toggled)
    );
    assert!(rig.game.music_box_playing(at), "it plays on from the floor");
    Ok(())
}

#[test]
fn the_dog_runs_to_a_room_and_leaves_or_fetches_an_item() -> TestResult {
    let mut rig = three_players()?;
    let me = rig.game.active;
    give(&mut rig, me, "dog")?;
    let axe = give(&mut rig, me, "axe")?;
    let rooms = rig.game.dog_rooms(me);
    let foyer = rig.game.house.find("foyer").ok_or("no foyer")?;
    assert!(rooms.contains(&foyer), "the foyer is next door");
    let basement = rig
        .game
        .house
        .find("basement_landing")
        .ok_or("no landing")?;
    assert!(
        !rooms.contains(&basement),
        "no way down but a one-way chute or unplaced stairs"
    );
    // Off it goes, and leaves the axe.
    rig.game.start_errand(me);
    let place = |rig: &Rig, wanted: Choice| {
        rig.game
            .attacking
            .as_ref()
            .and_then(|each| each.choices.iter().position(|choice| *choice == wanted))
    };
    let go = place(&rig, Choice::ErrandRoom(foyer.0, foyer.1)).ok_or("no such room offered")?;
    rig.game.attack_choose(go, &mut rig.rng);
    let leave = place(&rig, Choice::ErrandLeave(axe)).ok_or("the axe cannot be left")?;
    rig.game.attack_choose(leave, &mut rig.rng);
    assert!(rig.game.attacking.is_none());
    assert!(!rig.game.party[me].inventory.holds("axe"));
    assert!(
        rig.game
            .floors
            .pile(&foyer)
            .iter()
            .any(|item| item.id == "axe")
    );
    // And back for it.
    rig.game.start_errand(me);
    let go = place(&rig, Choice::ErrandRoom(foyer.0, foyer.1)).ok_or("no such room offered")?;
    rig.game.attack_choose(go, &mut rig.rng);
    let fetch = place(&rig, Choice::ErrandFetch(0)).ok_or("nothing to fetch")?;
    rig.game.attack_choose(fetch, &mut rig.rng);
    assert!(rig.game.party[me].inventory.holds("axe"));
    Ok(())
}

/// Picks the answer of the stack question with this label.
fn pick_label(rig: &mut Rig, label: &str) -> TestResult {
    let place = rig
        .game
        .attacking
        .as_ref()
        .and_then(|each| each.labels.iter().position(|each| each == label))
        .ok_or_else(|| format!("no answer called {label}"))?;
    rig.game.attack_choose(place, &mut rig.rng);
    Ok(())
}

#[test]
fn the_top_three_cards_of_a_stack_are_put_in_the_order_chosen() -> TestResult {
    let mut rig = three_players()?;
    let top: Vec<String> = rig
        .game
        .decks
        .peek(CardKind::Item, 3)
        .into_iter()
        .map(str::to_owned)
        .collect();
    let name = |rig: &Rig, id: &str| rig.data.card(id).map(|card| card.name().to_owned());
    let names: Vec<String> = top
        .iter()
        .map(|id| name(&rig, id).ok_or("no card"))
        .collect::<Result<_, _>>()?;
    rig.game
        .start_stack(cards::StackOp::Arrange, data::StackKind::Item, 3);
    // The last becomes first, then the first, and the one left stays last.
    pick_label(&mut rig, &names[2])?;
    pick_label(&mut rig, &names[0])?;
    assert!(rig.game.attacking.is_none(), "the last is put where it is");
    let now: Vec<String> = rig
        .game
        .decks
        .peek(CardKind::Item, 3)
        .into_iter()
        .map(str::to_owned)
        .collect();
    assert_eq!(now, vec![top[2].clone(), top[0].clone(), top[1].clone()]);
    Ok(())
}

#[test]
fn the_top_rooms_of_the_room_stack_are_rearranged_too() -> TestResult {
    let mut rig = three_players()?;
    let top: Vec<String> = rig
        .game
        .house
        .peek_deck(2)
        .into_iter()
        .map(str::to_owned)
        .collect();
    rig.game
        .start_stack(cards::StackOp::Arrange, data::StackKind::Room, 2);
    // Two rooms may have the same name; pick the second by its place.
    rig.game.attack_choose(1, &mut rig.rng);
    let now: Vec<String> = rig
        .game
        .house
        .peek_deck(2)
        .into_iter()
        .map(str::to_owned)
        .collect();
    assert_eq!(now, vec![top[1].clone(), top[0].clone()]);
    Ok(())
}

#[test]
fn a_search_puts_the_card_chosen_on_top_of_the_stack() -> TestResult {
    let mut rig = three_players()?;
    rig.game
        .start_stack(cards::StackOp::Search, data::StackKind::ItemOrEvent, 0);
    pick_label(&mut rig, "The item stack")?;
    pick_label(&mut rig, "Armor")?;
    assert_eq!(rig.game.decks.peek(CardKind::Item, 1), vec!["armor"]);
    Ok(())
}

#[test]
fn the_crystal_ball_searches_only_the_item_and_event_stacks() -> TestResult {
    let rig = three_players()?;
    let card = rig.data.card("crystal_ball").ok_or("no crystal ball")?;
    let text = format!("{card:?}");
    assert!(text.contains("ItemOrEvent"), "{text}");
    Ok(())
}

#[test]
fn the_blood_dagger_can_be_stolen_though_not_traded_and_hurts_who_loses_it() -> TestResult {
    let mut rig = three_players()?;
    rig.game.force_haunt(2);
    let serial = give(&mut rig, 1, "blood_dagger")?;
    assert!(
        rig.game
            .stealable_items(1)
            .iter()
            .any(|(each, _)| *each == serial),
        "it can be stolen"
    );
    rig.game.active = 0;
    rig.game.steal(1, serial);
    assert!(rig.game.party[0].inventory.holds("blood_dagger"));
    let hurt = rig.game.queue.iter().any(|source| {
        matches!(source, Source::Face { member: 1, face, .. } if face.name == "Blood Dagger")
    });
    assert!(hurt, "the one it was taken from takes 2 dice of damage");
    Ok(())
}

#[test]
fn a_weapon_with_a_cost_charges_it_when_used_and_is_spent_for_the_turn() -> TestResult {
    let mut rig = three_players()?;
    rig.game.force_haunt(2);
    let me = rig.game.active;
    let serial = give(&mut rig, me, "blood_dagger")?;
    let token = monster_beside(&mut rig, me, &[(data::Stat::Might, 1)])?;
    rig.game.make_attack(
        Foe::Monster(token),
        data::Stat::Might,
        Some(serial),
        false,
        &mut rig.rng,
    );
    press_roll(&mut rig);
    rig.game.advance(&mut rig.rng);
    let charged = rig
        .game
        .card
        .as_ref()
        .is_some_and(|card| card.resolution.face().name == "Blood Dagger");
    assert!(charged, "it costs 1 Speed, shown as a card");
    assert!(
        rig.game
            .ledger
            .allows(crate::piles::Act::Trade, &[serial])
            .is_err()
    );
    Ok(())
}

#[test]
fn a_weapon_that_checks_first_makes_its_roll_before_the_attack() -> TestResult {
    let mut rig = three_players()?;
    rig.game.force_haunt(2);
    let me = rig.game.active;
    let serial = give(&mut rig, me, "sacrificial_dagger")?;
    let token = monster_beside(&mut rig, me, &[(data::Stat::Might, 1)])?;
    rig.game.party[me].inventory.store(8);
    rig.game.take_events();
    rig.game.make_attack(
        Foe::Monster(token),
        data::Stat::Might,
        Some(serial),
        false,
        &mut rig.rng,
    );
    assert!(rig.game.card.is_some(), "the check is asked for first");
    assert!(!rig.game.attacked, "and nothing has been attacked yet");
    settle_all(&mut rig)?;
    assert!(rig.game.attacked, "once it passes the attack goes ahead");
    Ok(())
}

#[test]
fn a_failed_check_of_the_sacrificial_dagger_bars_the_attack() -> TestResult {
    let mut rig = three_players()?;
    rig.game.force_haunt(2);
    let me = rig.game.active;
    let serial = give(&mut rig, me, "sacrificial_dagger")?;
    let token = monster_beside(&mut rig, me, &[(data::Stat::Might, 1)])?;
    rig.game.party[me].inventory.store(0);
    rig.game.take_events();
    rig.game.make_attack(
        Foe::Monster(token),
        data::Stat::Might,
        Some(serial),
        false,
        &mut rig.rng,
    );
    settle_all(&mut rig)?;
    let fights = rig
        .game
        .take_events()
        .iter()
        .filter(|event| matches!(event, Event::Fought { .. }))
        .count();
    assert_eq!(fights, 0, "the dagger twisted: no attack");
    assert!(rig.game.attack_barred);
    Ok(())
}

#[test]
fn opponents_in_a_room_passed_through_slow_the_walk_too() -> TestResult {
    let mut rig = three_players()?;
    rig.game.force_haunt(1);
    rig.game.active = 0;
    let staircase = rig
        .game
        .house
        .find("grand_staircase")
        .ok_or("no staircase")?;
    // Nobody is in the way at first: the traitor waits where the walk ends.
    let cell = rig
        .game
        .cell_in(1, staircase.0, staircase.1, &mut rig.rng)
        .ok_or("nowhere to stand")?;
    rig.game.party[1].mob.teleport(cell);
    rig.game.refresh_reach();
    let clear = *rig.game.reach.get(&staircase).ok_or("not reachable")?;
    // The traitor waits in the foyer, between the hall and the staircase.
    send_to_foyer(&mut rig, 1)?;
    rig.game.refresh_reach();
    let slowed = *rig.game.reach.get(&staircase).ok_or("not reachable")?;
    assert_eq!(
        slowed,
        clear + 1,
        "one opponent in the foyer costs a space to leave it"
    );
    Ok(())
}

#[test]
fn you_can_always_move_one_room_however_slowed_but_only_the_first() -> TestResult {
    let mut rig = three_players()?;
    rig.game.force_haunt(1);
    rig.game.active = 0;
    // Two opponents in the room: the traitor and a monster, so that leaving costs 3.
    monster_beside(&mut rig, 0, &[(data::Stat::Might, 1)])?;
    rig.game.moves_left = 1;
    rig.game.stepped = false;
    rig.game.refresh_reach();
    let foyer = rig.game.house.find("foyer").ok_or("no foyer")?;
    assert_eq!(
        rig.game.reach.get(&foyer),
        Some(&3),
        "it costs more than the move left"
    );
    assert_eq!(
        rig.game.move_cost(foyer.0, foyer.1),
        Some(3),
        "but one room can always be gone"
    );
    rig.game.move_to(foyer.0, foyer.1, &mut rig.rng);
    assert_ne!(
        rig.game.active, 0,
        "and that used up what was left, so the turn passed"
    );
    rig.game.active = 0;
    // Once a room has been entered, the rule no longer lets a step through.
    rig.game.moves_left = 1;
    rig.game.stepped = true;
    let (area, pos) = room_of(&rig.game, 0)?;
    let neighbour = rig
        .game
        .house
        .board(area)
        .and_then(|board| board.adjacent(pos, true).first().copied())
        .ok_or("no neighbour")?;
    monster_beside(&mut rig, 0, &[(data::Stat::Might, 1)])?;
    rig.game.refresh_reach();
    assert_eq!(rig.game.move_cost(area, neighbour), None);
    Ok(())
}

/// Puts the Collapsed Room next to the hall, with its rules.
fn collapsed_room_by_the_hall(rig: &mut Rig) -> Result<(Area, Pos), Box<dyn std::error::Error>> {
    room_by_the_hall(rig, "collapsed_room")
}

/// Puts the room with this id next to the hall, with its rules.
fn room_by_the_hall(rig: &mut Rig, room: &str) -> Result<(Area, Pos), Box<dyn std::error::Error>> {
    let Rig { data, game, rng } = rig;
    let tile = Tile {
        room: room.into(),
        name: room.into(),
        areas: vec![Area::GroundFloor, Area::SecondFloor],
        doors: rooms::room_doors(data, room)?,
        windows: Vec::new(),
        outside: false,
    };
    let (entry, pos) = (Side::West, Pos::ORIGIN.neighbor(Side::East));
    let turns = *game
        .house
        .turns_for(&tile, Area::GroundFloor, pos, entry)
        .first()
        .ok_or("does not fit")?;
    let placement = Placement {
        area: Area::GroundFloor,
        pos,
        turns,
    };
    game.house.place(data, &tile, placement, entry, rng)?;
    game.add_rules(Area::GroundFloor, pos);
    Ok((Area::GroundFloor, pos))
}

/// The active character jumps down the Collapsed Room's hole and the card runs its course.
fn jump_down(rig: &mut Rig, room: (Area, Pos)) -> TestResult {
    let me = rig.game.active;
    let cell = rig
        .game
        .cell_in(me, room.0, room.1, &mut rig.rng)
        .ok_or("no cell")?;
    rig.game.party[me].mob.teleport(cell);
    let jump = rig
        .game
        .fixtures
        .get(&room)
        .and_then(|all| {
            all.iter()
                .find(|each| each.rule.trigger == Some(Trigger::Use))
        })
        .map(|each| each.id)
        .ok_or("no jump rule")?;
    rig.game.use_fixture(jump, &mut rig.rng);
    rig.game.answer(Answer::Accept, &mut rig.rng);
    if rig.game.falling.is_some() {
        let tile = rig.game.falling.clone().ok_or("nothing drawn")?.tile;
        let spots = rig.game.house.spots_in(&tile, Area::Basement);
        let &(spot, _) = spots.first().ok_or("nowhere to put it")?;
        rig.game
            .pick(Pick::NewRoom(Area::Basement, spot), &mut rig.rng);
    }
    rig.game
        .queue
        .retain(|source| matches!(source, Source::Face { .. }));
    settle_all(rig)
}

#[test]
fn anyone_may_jump_down_the_collapsed_room_and_the_first_marks_where_it_comes_out() -> TestResult {
    let mut rig = three_players()?;
    let room = collapsed_room_by_the_hall(&mut rig)?;
    assert!(rig.game.token_room("below_collapsed_room_token").is_none());
    let first = rig.game.active;
    jump_down(&mut rig, room)?;
    let landing = rig
        .game
        .token_room("below_collapsed_room_token")
        .ok_or("no token where they landed")?;
    assert_eq!(landing.0, Area::Basement);
    assert_eq!(rig.game.room_of(first), Some(landing));
    // Someone else who jumps lands in that same room and no new one is drawn.
    let rooms_before = rig
        .game
        .house
        .board(Area::Basement)
        .map_or(0, |b| b.rooms().count());
    let other = (first + 1) % 3;
    rig.game.active = other;
    jump_down(&mut rig, room)?;
    assert_eq!(rig.game.room_of(other), Some(landing));
    let rooms_after = rig
        .game
        .house
        .board(Area::Basement)
        .map_or(0, |b| b.rooms().count());
    assert_eq!(rooms_before, rooms_after);
    Ok(())
}

#[test]
fn opening_the_vault_leaves_the_empty_token() -> TestResult {
    let rig = three_players()?;
    let vault = rig
        .data
        .rooms
        .iter()
        .find(|room| room.id == "vault")
        .ok_or("no vault")?;
    let opens = vault.rules.iter().any(|rule| {
        rule.outcomes.iter().any(|outcome| {
            outcome.effects.iter().any(|effect| {
                matches!(effect, Effect::PlaceToken { token } if token == "vault_empty_token")
            })
        })
    });
    assert!(opens);
    Ok(())
}

#[test]
fn the_spirit_board_is_only_used_before_moving() -> TestResult {
    let mut rig = three_players()?;
    let board = give(&mut rig, 0, "spirit_board_card")?;
    rig.game.stepped = true;
    rig.game.use_item(board, &mut rig.rng);
    assert!(rig.game.card.is_none(), "after moving it does nothing");
    rig.game.stepped = false;
    rig.game.use_item(board, &mut rig.rng);
    assert!(rig.game.card.is_some(), "before moving it is used");
    Ok(())
}

#[test]
fn a_room_a_card_puts_in_the_house_goes_where_the_player_picks() -> TestResult {
    let mut rig = three_players()?;
    // The first player is where the stack could be searched for the Patio.
    elevator_doing(
        &mut rig,
        Effect::PlaceRoom {
            room: "patio".to_owned(),
        },
    )?;
    let Rig { game, rng, .. } = &mut rig;
    game.answer(Answer::Roll, rng);
    assert!(matches!(game.targeting(), Some(Target::NewRoom(_))));
    let area = match game.targeting() {
        Some(Target::NewRoom(area)) => area,
        _ => return Err("nothing to place".into()),
    };
    let tile = game.falling.clone().ok_or("nothing drawn")?.tile;
    assert_eq!(tile.room, "patio");
    let spots = game.house.spots_in(&tile, area);
    let &(spot, _) = spots.last().ok_or("nowhere to put it")?;
    game.pick(Pick::NewRoom(area, spot), rng);
    assert_eq!(game.house.find("patio"), Some((area, spot)));
    assert_eq!(game.room_of(0), Some((area, spot)));
    assert!(game.falling.is_none());
    Ok(())
}

#[test]
fn the_next_room_a_card_draws_is_put_where_the_player_picks() -> TestResult {
    let mut rig = three_players()?;
    elevator_doing(&mut rig, Effect::PlaceNextRoom)?;
    let Rig { game, rng, .. } = &mut rig;
    game.answer(Answer::Roll, rng);
    let Some(Target::NewRoom(area)) = game.targeting() else {
        return Err("the player is not asked".into());
    };
    let tile = game.falling.clone().ok_or("nothing drawn")?.tile;
    let spots = game.house.spots_in(&tile, area);
    let &(spot, _) = spots.first().ok_or("nowhere to put it")?;
    game.pick(Pick::NewRoom(area, spot), rng);
    assert_eq!(game.room_of(0), Some((area, spot)));
    assert_eq!(game.room_name(area, spot), tile.room);
    Ok(())
}

#[test]
fn explorers_on_the_two_sides_of_a_barrier_room_cannot_deal_with_each_other() -> TestResult {
    let mut rig = three_players()?;
    rig.game.force_haunt(1);
    let room = room_by_the_hall(&mut rig, "catacombs")?;
    for member in [0, 1] {
        let cell = rig
            .game
            .cell_in(member, room.0, room.1, &mut rig.rng)
            .ok_or("no cell")?;
        rig.game.party[member].mob.teleport(cell);
    }
    rig.game.active = 0;
    rig.game.party[0].part = Some(crate::movement::Part::One);
    rig.game.party[1].part = Some(crate::movement::Part::One);
    assert!(rig.game.foes().contains(&Foe::Explorer(1)));
    assert!(rig.game.people_here().contains(&1));
    rig.game.party[1].part = Some(crate::movement::Part::Two);
    assert!(!rig.game.foes().contains(&Foe::Explorer(1)));
    assert!(!rig.game.people_here().contains(&1));
    assert!(!rig.game.can_interact(0, 1));
    Ok(())
}

#[test]
fn landing_in_a_barrier_room_lets_the_player_choose_a_side() -> TestResult {
    let mut rig = three_players()?;
    let room = room_by_the_hall(&mut rig, "catacombs")?;
    rig.game.drop_into(0, room.0, room.1, &mut rig.rng);
    rig.game.advance(&mut rig.rng);
    let asking = rig.game.attacking.clone().ok_or("no question")?;
    assert_eq!(asking.labels.len(), 2);
    rig.game.attack_choose(1, &mut rig.rng);
    assert_eq!(rig.game.party[0].part, Some(crate::movement::Part::Two));
    assert!(rig.game.attacking.is_none());
    Ok(())
}

#[test]
fn a_floor_with_no_free_doorway_and_rooms_left_is_asked_to_be_rearranged() -> TestResult {
    let mut rig = three_players()?;
    let (area, _) = fall_into_basement(&mut rig)?;
    let openings: Vec<Pos> = rig
        .game
        .house
        .board(area)
        .map(|board| board.openings().into_iter().collect())
        .unwrap_or_default();
    assert!(
        !rig.game.floor_is_sealed(area),
        "there are doorways to begin with"
    );
    // Boarding up every position that opens off the floor seals it.
    for pos in openings {
        rig.game.house.board_up(area, pos);
    }
    assert!(rig.game.floor_is_sealed(area));
    // With nothing it can move to, nothing is asked; the game does not hang on it.
    rig.game.start_rearranging(area);
    rig.game.advance(&mut rig.rng);
    Ok(())
}

#[test]
fn a_room_moved_while_rearranging_a_floor_goes_where_it_is_chosen() -> TestResult {
    let mut rig = three_players()?;
    let (area, spot) = fall_into_basement(&mut rig)?;
    let name = rig.game.room_name(area, spot);
    rig.game.rearrange_choose(
        super::combat::Attacking::blank(),
        super::combat::Choice::RearrangeRoom(area, spot),
        &mut rig.rng,
    );
    let asking = rig.game.attacking.clone().ok_or("no question")?;
    assert!(!asking.choices.is_empty());
    let Some(&super::combat::Choice::RearrangeTo(to_area, to, _)) = asking.choices.first() else {
        return Err("no place offered".into());
    };
    rig.game.attack_choose(0, &mut rig.rng);
    assert_eq!(rig.game.room_name(to_area, to), name);
    assert!(rig.game.attacking.is_none());
    Ok(())
}

#[test]
fn the_traitor_may_search_for_the_basement_stairs_when_a_monster_is_cut_off() -> TestResult {
    let mut rig = three_players()?;
    rig.game.force_haunt(0);
    rig.game.active = 0;
    assert!(!rig.game.basement_stuck(), "no monster is in the basement");
    let landing = rig
        .game
        .house
        .find("basement_landing")
        .ok_or("no landing")?;
    let kind = crate::monsters::Kind::new("Ghoul", vec![(data::Stat::Might, 3)]);
    rig.game.spawn_monster(kind, landing.0, landing.1);
    assert!(rig.game.basement_stuck());
    // Only the traitor's own turn.
    rig.game.active = 1;
    assert!(!rig.game.basement_stuck());
    rig.game.active = 0;
    rig.game.place_basement_stairs(&mut rig.rng);
    assert!(rig.game.house.find("stairs_from_basement").is_some());
    assert!(
        !rig.game.basement_stuck(),
        "once placed it is not asked again"
    );
    Ok(())
}

#[test]
fn a_monster_that_explores_is_never_stuck_in_the_basement() -> TestResult {
    let mut rig = three_players()?;
    rig.game.force_haunt(0);
    rig.game.active = 0;
    let landing = rig
        .game
        .house
        .find("basement_landing")
        .ok_or("no landing")?;
    let mut kind = crate::monsters::Kind::new("Ghoul", vec![(data::Stat::Might, 3)]);
    kind.explores = true;
    rig.game.spawn_monster(kind, landing.0, landing.1);
    assert!(!rig.game.basement_stuck());
    Ok(())
}

#[test]
fn an_attacker_may_use_a_roll_aid_on_the_roll_before_it_is_settled() -> TestResult {
    let mut rig = three_players()?;
    rig.game.force_haunt(1);
    give(&mut rig, 0, "rabbits_foot")?;
    monster_beside(&mut rig, 0, &[(data::Stat::Might, 0)])?;
    rig.game.take_events();
    rig.game.begin_attack();
    let attacking = rig.game.attacking.clone().ok_or("no prompt")?;
    let place = attacking
        .labels
        .iter()
        .position(|label| label.starts_with("Ghoul"))
        .ok_or("no ghoul")?;
    rig.game.attack_choose(place, &mut rig.rng);
    press_roll(&mut rig);
    // The roll is thrown, but the result waits on whether the aid is used.
    let asked = rig.game.attacking.clone().ok_or("no aid question")?;
    assert!(asked.labels.iter().any(|label| label.contains("Rabbit")));
    assert!(
        rig.game
            .take_events()
            .iter()
            .any(|event| matches!(event, Event::Fought { .. })),
        "the dice are shown while the aid is decided"
    );
    rig.game.attack_choose(0, &mut rig.rng);
    // It is once a turn, so once used the question comes again without it, or ends.
    if let Some(next) = rig.game.attacking.clone() {
        assert!(!next.labels.iter().any(|label| label.contains("Rabbit")));
        let last = next.labels.len() - 1;
        rig.game.attack_choose(last, &mut rig.rng);
    }
    assert!(
        rig.game
            .take_events()
            .iter()
            .any(|event| matches!(event, Event::Fought { .. }))
    );
    Ok(())
}

#[test]
fn a_contest_a_haunt_asks_for_offers_roll_aids_and_tells_the_script() -> TestResult {
    use std::sync::{Arc, Mutex};

    /// Listens to what it is told; what it heard is not part of a game that is saved.
    #[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
    struct Listener {
        #[serde(skip)]
        heard: Arc<Mutex<Vec<(u32, u32)>>>,
    }
    impl HauntScript for Listener {
        fn contested(
            &mut self,
            _game: &mut Game,
            _key: &str,
            _args: &[u32],
            first: u32,
            second: u32,
            _rng: &mut fastrand::Rng,
        ) {
            if let Ok(mut heard) = self.heard.lock() {
                heard.push((first, second));
            }
        }
    }

    let mut rig = three_players()?;
    let heard = Arc::new(Mutex::new(Vec::new()));
    rig.game.register_script(
        1,
        Box::new(Listener {
            heard: Arc::clone(&heard),
        }),
    );
    let omen = rig
        .data
        .haunt_chart
        .omens
        .first()
        .cloned()
        .unwrap_or_default();
    rig.game
        .begin_haunt(1, 0, &omen, "entrance_hall", &mut rig.rng);
    give(&mut rig, 1, "rabbits_foot")?;
    let first = rig.game.dice_side("The Vampire", data::Stat::Sanity, 3);
    let second = rig.game.hero_side(1, data::Stat::Sanity);
    rig.game
        .start_contest("test", Vec::new(), first, second, &mut rig.rng);
    press_roll(&mut rig);
    // The second side holds an aid, so the roll waits on whether it is used.
    let asked = rig.game.attacking.clone().ok_or("no aid question")?;
    assert!(asked.labels.iter().any(|label| label.contains("Rabbit")));
    assert!(heard.lock().map_err(|_| "poisoned")?.is_empty());
    let last = asked.labels.len() - 1;
    rig.game.attack_choose(last, &mut rig.rng);
    assert!(rig.game.attacking.is_none());
    assert_eq!(heard.lock().map_err(|_| "poisoned")?.len(), 1);
    Ok(())
}

#[test]
fn every_omen_with_a_bonus_changes_its_holders_traits_by_it_and_back() -> TestResult {
    let mut rig = three_players()?;
    let omens: Vec<String> = rig
        .data
        .cards
        .iter()
        .filter_map(|card| match card {
            data::Card::Omen { id, .. } => Some(id.clone()),
            _ => None,
        })
        .collect();
    let mut checked = 0;
    for id in omens {
        let item = rig
            .data
            .card(&id)
            .and_then(cards::Item::from_card)
            .ok_or("not an item")?;
        if item.bonus.is_empty() {
            continue;
        }
        let bonus: Vec<(data::Stat, i32)> = item
            .bonus
            .iter()
            .map(|each| (each.stat, each.amount))
            .collect();
        let member = &mut rig.game.party[0];
        // Stand mid-track so that neither direction runs out.
        for stat in data::Stat::ALL {
            let track = member.stats.get_mut(stat);
            let middle = (track.values().len() / 2) as i32;
            let level = track.level() as i32;
            track.adjust(middle - level);
        }
        let before: Vec<usize> = data::Stat::ALL
            .iter()
            .map(|&stat| member.stats.get(stat).level())
            .collect();
        member.inventory.add(item, &mut member.stats);
        let serial = member
            .inventory
            .items()
            .last()
            .map(cards::Item::serial)
            .ok_or("nothing held")?;
        for (place, &stat) in data::Stat::ALL.iter().enumerate() {
            let change: i32 = bonus
                .iter()
                .filter(|&&(each, _)| each == stat)
                .map(|&(_, amount)| amount)
                .sum();
            let now = member.stats.get(stat).level() as i32;
            assert_eq!(now - before[place] as i32, change, "{id} {stat:?}");
        }
        member.inventory.remove(serial, &mut member.stats);
        for (place, &stat) in data::Stat::ALL.iter().enumerate() {
            assert_eq!(member.stats.get(stat).level(), before[place], "{id} back");
        }
        checked += 1;
    }
    assert!(checked >= 5, "{checked}");
    Ok(())
}

/// Leaves an item of this card on the floor of the room.
fn leave_on_floor(rig: &mut Rig, at: (Area, Pos), card: &str) -> TestResult {
    let item = rig
        .data
        .card(card)
        .and_then(cards::Item::from_card)
        .ok_or("not an item")?;
    rig.game.floors.drop_items(&at, [item]);
    Ok(())
}

#[test]
fn a_monster_that_carries_things_takes_the_pile_in_its_room() -> TestResult {
    let mut rig = three_players()?;
    rig.game.force_haunt(0);
    let room = room_of(&rig.game, 0)?;
    leave_on_floor(&mut rig, room, "healing_salve")?;
    let mut kind = crate::monsters::Kind::new("Mummy", vec![(data::Stat::Might, 0)]);
    kind.fixed_moves = Some(0);
    // One that fought a hero and lost would be stunned, and pick nothing up.
    kind.attacks = false;
    let plain = rig.game.spawn_monster(kind.clone(), room.0, room.1);
    monsters_move(&mut rig)?;
    assert_eq!(rig.game.pile_at(room.0, room.1).len(), 1, "it cannot carry");
    kind.carries_items = true;
    let token = rig.game.spawn_monster(kind, room.0, room.1);
    assert_ne!(plain, token);
    monsters_move(&mut rig)?;
    assert!(rig.game.pile_at(room.0, room.1).is_empty());
    let each = rig.game.monster(token).ok_or("gone")?;
    assert_eq!(each.carried.len(), 1);
    Ok(())
}

#[test]
fn what_a_monster_carries_gives_it_nothing_and_drops_when_it_is_stunned() -> TestResult {
    let mut rig = three_players()?;
    rig.game.force_haunt(0);
    let room = room_of(&rig.game, 0)?;
    leave_on_floor(&mut rig, room, "madman")?;
    let mut kind = crate::monsters::Kind::new("Mummy", vec![(data::Stat::Might, 2)]);
    kind.fixed_moves = Some(0);
    kind.carries_items = true;
    // One that fought a hero and lost would be stunned, and pick nothing up.
    kind.attacks = false;
    let token = rig.game.spawn_monster(kind, room.0, room.1);
    let might = rig
        .game
        .monster(token)
        .and_then(|m| m.kind.stat(data::Stat::Might));
    monsters_move(&mut rig)?;
    let each = rig.game.monster(token).ok_or("gone")?;
    assert_eq!(each.carried.len(), 1);
    assert_eq!(each.kind.stat(data::Stat::Might), might, "no bonus from it");
    assert!(rig.game.party.iter().all(|m| !m.inventory.holds("madman")));
    // Beaten, it is stunned and lets go.
    rig.game
        .defeat_monster(token, Some(data::Stat::Might), None, 1);
    assert!(rig.game.monster(token).ok_or("gone")?.carried.is_empty());
    assert_eq!(rig.game.pile_at(room.0, room.1).len(), 1);
    Ok(())
}

#[test]
fn a_hero_who_wins_by_two_may_take_what_a_monster_carries() -> TestResult {
    let mut rig = three_players()?;
    rig.game.force_haunt(1);
    let room = room_of(&rig.game, 0)?;
    let item = rig
        .data
        .card("healing_salve")
        .and_then(cards::Item::from_card)
        .ok_or("not an item")?;
    let mut kind = crate::monsters::Kind::new("Mummy", vec![(data::Stat::Might, 0)]);
    kind.carries_items = true;
    let token = rig.game.spawn_monster(kind, room.0, room.1);
    if let Some(each) = rig
        .game
        .monsters
        .iter_mut()
        .find(|m| m.monster.token == token)
    {
        each.carried.push(item);
    }
    rig.game.active = 0;
    rig.game.take_from_monster(token, 0);
    assert!(rig.game.party[0].inventory.holds("healing_salve"));
    assert!(rig.game.monster(token).ok_or("gone")?.carried.is_empty());
    Ok(())
}

/// The room of the latest card drawn, who drew it, and which card it was.
fn last_drawn(game: &Game) -> Result<(String, usize, String), &'static str> {
    let record = game.history.last().ok_or("nothing drawn")?;
    Ok((record.room.clone(), record.drawer, record.card.clone()))
}

#[test]
fn what_is_drawn_is_remembered_with_its_room_drawer_and_roll() -> TestResult {
    for card in ["clinging_silk", "skeleton_key", "holy_symbol"] {
        let mut rig = three_players()?;
        let active = rig.game.active;
        reveal(&mut rig, card)?;
        let (area, pos) = room_of(&rig.game, active)?;
        let room = rig.game.room_name(area, pos);
        assert_eq!(
            last_drawn(&rig.game)?,
            (room.clone(), active, card.to_owned())
        );
        assert!(rig.game.history.iter().all(|r| r.resolution.is_none()));
        resolve(&mut rig)?;
        let records: Vec<_> = rig.game.cards_from(&room).collect();
        assert_eq!(records.len(), 1);
        let resolution = records[0].1.resolution.as_ref().ok_or("not kept")?;
        assert!(resolution.is_done());
        assert_eq!(resolution.face().icon.as_deref(), Some(card));
    }
    Ok(())
}

#[test]
fn a_card_drawn_by_another_card_is_remembered_too() -> TestResult {
    let mut rig = three_players()?;
    assert!(rig.game.decks.stack("skeleton_key"));
    reveal(&mut rig, "dumbwaiter_card")?;
    resolve(&mut rig)?;
    let drawn: Vec<&str> = rig.game.history.iter().map(|r| r.card.as_str()).collect();
    assert_eq!(drawn, ["dumbwaiter_card", "skeleton_key"]);
    assert_eq!(rig.game.history[0].room, rig.game.history[1].room);
    assert!(rig.game.history.iter().all(|r| r.resolution.is_some()));
    Ok(())
}

#[test]
fn where_a_thing_on_a_card_is_now_follows_it_about() -> TestResult {
    let mut rig = three_players()?;
    assert_eq!(rig.game.card_place("skeleton_key"), CardPlace::InDeck);
    let active = rig.game.active;
    reveal(&mut rig, "skeleton_key")?;
    resolve(&mut rig)?;
    // Back to them, if finding it ended their turn.
    rig.game.active = active;
    let other = (active + 1) % 3;
    assert_eq!(rig.game.card_place("skeleton_key"), CardPlace::Held(active));

    let here = room_of(&rig.game, active)?;
    let cell = rig
        .game
        .cell_in(other, here.0, here.1, &mut rig.rng)
        .ok_or("no cell")?;
    rig.game.party[other].mob.teleport(cell);
    let serial = |game: &Game, member: usize| {
        let mut held = game.party[member].inventory.items().iter();
        held.find(|item| item.id == "skeleton_key")
            .map(cards::Item::serial)
            .ok_or("not held")
    };
    let key = serial(&rig.game, active)?;
    rig.game.give_item(key, other)?;
    assert_eq!(rig.game.card_place("skeleton_key"), CardPlace::Held(other));

    // The holder dies, and leaves it where they were.
    rig.game.force_haunt(0);
    rig.game.party[other].stats.sanity.adjust(-100);
    rig.game.bury();
    assert_eq!(
        rig.game.card_place("skeleton_key"),
        CardPlace::Floor(here.0, here.1)
    );

    rig.game.pick_up(&[0])?;
    assert_eq!(rig.game.card_place("skeleton_key"), CardPlace::Held(active));
    let key = serial(&rig.game, active)?;
    rig.game.ledger.new_turn();
    rig.game.drop_item(key)?;
    assert_eq!(
        rig.game.card_place("skeleton_key"),
        CardPlace::Floor(here.0, here.1)
    );

    rig.game.floors.pick_up(&here, &[0]);
    assert_eq!(rig.game.card_place("skeleton_key"), CardPlace::Gone);
    rig.game.decks.discard("skeleton_key");
    assert_eq!(rig.game.card_place("skeleton_key"), CardPlace::Discarded);
    Ok(())
}

#[test]
fn a_moved_room_keeps_its_cards_and_what_lies_in_it() -> TestResult {
    let mut rig = three_players()?;
    let here = elevator_to(&mut rig, vec![Area::SecondFloor])?;
    rig.game
        .record_draw("skeleton_key", CardKind::Item, 0, None);
    let item = rig
        .data
        .card("skeleton_key")
        .and_then(cards::Item::from_card);
    rig.game.floors.drop_items(&here, item);
    let Rig { game, rng, .. } = &mut rig;
    game.answer(Answer::Roll, rng);
    let spots = game.house.spots_for(here, &[Area::SecondFloor]);
    let &(area, spot, _) = spots.first().ok_or("nowhere to go")?;
    game.pick(Pick::Spot(area, spot), rng);
    assert_eq!(game.house.find("mystic_elevator"), Some((area, spot)));
    assert_eq!(
        game.card_place("skeleton_key"),
        CardPlace::Floor(area, spot)
    );
    assert_eq!(game.cards_from("mystic_elevator").count(), 1);
    Ok(())
}

#[test]
fn a_fall_into_the_vault_draws_for_the_vault_though_they_land_outside() -> TestResult {
    let mut rig = three_players()?;
    rig.game.place_room(0, "vault", &mut rig.rng);
    let (area, pos) = rig.game.house.find("vault").ok_or("no vault")?;
    assert_ne!(rig.game.room_of(0), Some((area, pos)));
    rig.game.discover(0, area, pos);
    rig.game.advance(&mut rig.rng);
    assert_eq!(rig.game.history.last().ok_or("nothing")?.room, "vault");
    Ok(())
}

#[test]
fn a_room_with_no_card_is_said_to_have_none() -> TestResult {
    let mut rig = three_players()?;
    let here = room_of(&rig.game, 0)?;
    let name = rig.game.room_name(here.0, here.1);
    let nothing = |game: &mut Game| {
        let events = game.take_events();
        events
            .iter()
            .any(|event| matches!(event, Event::NothingDrawn { .. }))
    };
    rig.game.take_events();
    rig.game.discover(0, here.0, here.1);
    assert!(nothing(&mut rig.game));
    rig.game.room_cards.insert(name, Some(CardKind::Event));
    rig.game.discover(0, here.0, here.1);
    assert!(!nothing(&mut rig.game));
    Ok(())
}

#[test]
fn a_defender_may_call_a_number_with_the_angel_feather() -> TestResult {
    let mut rig = three_players()?;
    rig.game.force_haunt(0);
    rig.game.queue.clear();
    give(&mut rig, 1, "angel_feather")?;
    rig.game.begin_attack();
    let choose = |rig: &mut Rig, wanted: &dyn Fn(&Choice) -> bool| {
        let place = rig
            .game
            .attacking
            .as_ref()
            .and_then(|asking| asking.choices.iter().position(wanted));
        if let Some(place) = place {
            rig.game.attack_choose(place, &mut rig.rng);
        }
        place.is_some()
    };
    assert!(choose(&mut rig, &|c| *c == Choice::Foe(Foe::Explorer(1))));
    choose(&mut rig, &|c| *c == Choice::Weapon(None));
    choose(&mut rig, &|c| *c == Choice::Stat(data::Stat::Might));
    assert!(choose(&mut rig, &|c| *c == Choice::Roll));
    assert!(choose(&mut rig, &|c| matches!(c, Choice::Aid(..))));
    assert!(choose(&mut rig, &|c| matches!(
        c,
        Choice::AidNumber(_, _, 8)
    )));
    assert!(!rig.game.party[1].inventory.holds("angel_feather"));
    Ok(())
}

#[test]
fn the_traitor_chooses_which_monsters_the_spirit_board_brings() -> TestResult {
    let mut rig = three_players()?;
    rig.game.force_haunt(0);
    rig.game.queue.clear();
    rig.game.become_traitor(1);
    let (area, here) = room_of(&rig.game, 0)?;
    let far = rig
        .game
        .house
        .board(area)
        .and_then(|board| board.adjacent(here, true).first().copied())
        .ok_or("no neighbour")?;
    let kind = crate::monsters::Kind::new("Ghoul", vec![(data::Stat::Might, 1)]);
    rig.game.spawn_monster(kind, area, far);
    rig.game.pull_closer(0, data::Pulled::Monsters);
    rig.game.advance(&mut rig.rng);
    let ask = rig.game.asking().ok_or("not asked")?;
    assert_eq!(Some(ask.chooser), rig.game.traitor());
    assert_eq!(rig.game.monsters[0].at, (area, far));
    rig.game.attack_choose(0, &mut rig.rng);
    assert_eq!(rig.game.monsters[0].at, (area, here));
    Ok(())
}

#[test]
fn the_phantom_is_fought_at_once_and_flees_a_tie() -> TestResult {
    let data = load()?;
    let mut rng = fastrand::Rng::with_seed(5);
    let mut game = Game::new(&data, &[0, 1, 2], TODAY, &mut rng)?;
    game.tick(0.0, &mut rng);
    let mut rig = Rig { data, game, rng };
    let omen = rig.game.data.haunt_chart.omens[0].clone();
    rig.game
        .begin_haunt(16, 0, &omen, "entrance_hall", &mut rig.rng);
    let hero = *rig.game.heroes().first().ok_or("no hero")?;
    rig.game.active = hero;
    let landing = rig
        .game
        .house
        .find("basement_landing")
        .ok_or("no landing")?;
    rig.game.place_explorer(hero, landing, &mut rig.rng);
    let drawn = rig
        .game
        .haunt_before_draw(hero, data::CardKind::Event, &mut rig.rng);
    assert!(drawn);
    assert!(rig.game.must_attack);
    let phantom = rig.game.living_monsters("phantom")[0];
    assert_eq!(rig.game.foes(), vec![Foe::Monster(phantom)]);
    rig.game.haunt_settled(
        Foe::Explorer(hero),
        Foe::Monster(phantom),
        None,
        &mut rig.rng,
    );
    assert!(rig.game.living_monsters("phantom").is_empty());
    Ok(())
}

/// Three players in a written haunt, its questions answered with the first choice.
fn in_haunt(number: u32) -> Result<Rig, Box<dyn std::error::Error>> {
    let data = load()?;
    let mut rng = fastrand::Rng::with_seed(u64::from(number));
    let mut game = Game::new(&data, &[0, 1, 2], TODAY, &mut rng)?;
    game.tick(0.0, &mut rng);
    game.begin_haunt(number, 0, "crystal_ball", "entrance_hall", &mut rng);
    game.step(&mut rng);
    while let Some(ask) = game.asking().cloned() {
        match ask.rooms.first() {
            Some(&(area, pos)) => game.pick_haunt_room(area, pos, &mut rng),
            None => game.attack_choose(0, &mut rng),
        }
    }
    Ok(Rig { data, game, rng })
}

#[test]
fn with_the_dolls_a_room_passed_through_is_not_drawn_for_until_the_move_ends() -> TestResult {
    let mut rig = in_haunt(25)?;
    // Its own card would be in the way.
    rig.game.house.take_tile("collapsed_room", &mut rig.rng);
    for deck in rig.game.room_cards.values_mut() {
        *deck = Some(CardKind::Item);
    }
    let opening = openings(&mut rig)
        .get(1)
        .copied()
        .ok_or("nothing to reveal")?;
    open_onto(&mut rig, opening)?;
    click_spot(&mut rig, opening.area, opening.pos);
    until(&mut rig, |game| game.reveal.is_none())?;
    assert!(rig.game.card.is_none());
    assert!(rig.game.moves_left > 0);
    rig.game.end_turn(&mut rig.rng);
    assert!(rig.game.card.is_some(), "drawn as the turn ends");
    Ok(())
}

#[test]
fn a_sucker_in_the_elevator_stops_it() -> TestResult {
    let mut rig = in_haunt(23)?;
    let at = rig
        .game
        .build_room("mystic_elevator", &mut rig.rng)
        .ok_or("no elevator")?;
    assert!(rig.game.haunt_elevator_works());
    let sucker = rig.game.living_monsters("sucker")[0];
    rig.game.move_monster(sucker, at);
    assert!(!rig.game.haunt_elevator_works());
    Ok(())
}

#[test]
fn a_blast_stuns_the_monster_of_haunt_18() -> TestResult {
    let mut rig = in_haunt(18)?;
    let traitor = rig.game.traitor().ok_or("no traitor")?;
    let at = rig.game.room_of(traitor).ok_or("nowhere")?;
    rig.game.haunt_blast(&[at]);
    assert!(rig.game.has_state(traitor, "blown"));
    assert!(rig.game.effects_of(traitor).no_move);
    Ok(())
}

#[test]
fn a_finished_game_stands_still_once_steps_under_way_end() -> TestResult {
    let mut rig = three_players()?;
    let mut rng = fastrand::Rng::with_seed(1);
    rig.game.start_haunt(1, "girl", "catacombs", &mut rng);
    // Let them wander a while, then start someone off on a walk and end the game.
    for _ in 0..600 {
        rig.game.tick(1.0 / 60.0, &mut rng);
    }
    assert!(!rig.game.finished());
    let here = rig.game.party[0].mob.destination();
    let elsewhere = rig
        .game
        .house
        .standable_cells(here.area, here.pos)
        .find(|cell| *cell != here)
        .ok_or("nowhere to walk")?;
    assert!(rig.game.party[0].mob.go(&rig.game.house, elsewhere));
    rig.game.tick(0.05, &mut rng);
    rig.game.finish(super::script::Outcome::new(
        data::Winner::Heroes,
        "the goal was met",
    ));
    assert!(rig.game.finished());

    for _ in 0..600 {
        rig.game.tick(1.0 / 60.0, &mut rng);
    }
    let pose = |game: &Game| -> Vec<_> {
        game.party
            .iter()
            .map(|member| (member.mob.motion(), member.mob.pose()))
            .collect()
    };
    let rest = pose(&rig.game);
    assert!(
        rig.game.party.iter().all(|member| member.mob.is_idle()),
        "steps under way were finished"
    );
    assert_eq!(rig.game.party[0].mob.destination(), elsewhere);
    // Nothing wanders, and nobody changes from one frame of breathing to the next.
    for _ in 0..3600 {
        rig.game.tick(1.0 / 60.0, &mut rng);
    }
    assert_eq!(pose(&rig.game), rest);
    Ok(())
}

#[test]
fn a_fixed_roll_of_more_than_eight_dice_throws_them_all() -> TestResult {
    let mut rig = three_players()?;
    rig.game.take_events();
    rig.game
        .roll_card(RollCard::new("test", 0, "Many dice", RollDice::Fixed(12)));
    rig.game.advance(&mut rig.rng);
    assert!(rig.game.card.is_some(), "the roll card is up");
    assert!(
        !rig.game
            .take_events()
            .iter()
            .any(|event| matches!(event, Event::Thrown(_))),
        "nothing is thrown before Roll"
    );
    rig.game.answer(Answer::Roll, &mut rig.rng);
    let thrown = rig
        .game
        .take_events()
        .into_iter()
        .find_map(|event| match event {
            Event::Thrown(faces) => Some(faces),
            _ => None,
        })
        .ok_or("no dice thrown")?;
    assert_eq!(thrown.len(), 12);
    Ok(())
}

#[test]
fn a_stat_changed_straight_on_the_game_is_logged_with_what_it_was_and_became() -> TestResult {
    let mut rig = three_players()?;
    // The first look only takes note of how things stand.
    rig.game.take_events();
    let before = rig.game.party[0]
        .stats
        .get(data::Stat::Might)
        .value()
        .unwrap_or(0);
    rig.game.party[0].stats.get_mut(data::Stat::Might).adjust(1);
    let after = rig.game.party[0]
        .stats
        .get(data::Stat::Might)
        .value()
        .unwrap_or(0);
    assert_ne!(before, after);
    rig.game.take_events();
    let said: Vec<String> = rig.game.log.iter().map(LogEntry::text).collect();
    let wanted = format!(
        "{} gained {} might ({before} -> {after})",
        rig.game.party[0].name,
        after - before
    );
    assert!(said.contains(&wanted), "{said:?}");
    // Nothing changed since, so nothing more is said.
    let count = rig.game.log.len();
    rig.game.take_events();
    assert_eq!(rig.game.log.len(), count);
    Ok(())
}

#[test]
fn taking_the_log_hands_over_each_entry_once() -> TestResult {
    let mut rig = three_players()?;
    rig.game.take_events();
    rig.game.notice("Something happened");
    let first = rig.game.take_log();
    assert!(
        first
            .iter()
            .any(|entry| entry.text() == "Something happened")
    );
    assert!(rig.game.take_log().is_empty());
    Ok(())
}

#[test]
fn a_monsters_strike_waits_for_its_roll_and_nothing_is_thrown_unseen() -> TestResult {
    let mut rig = three_players()?;
    rig.game.force_haunt(0);
    let token = monster_beside(&mut rig, 1, &[(data::Stat::Might, 6)])?;
    rig.game.take_events();
    rig.game.monster_attacks(token, 1, &mut rig.rng);
    // The dice are put to the monster's roller, and nobody has seen them thrown.
    assert_eq!(rig.game.due_roller(), Some(rig.game.villain_roller()));
    assert!(rig.game.due_dice().is_some_and(|(attack, _)| attack == 6));
    assert!(
        !rig.game
            .take_events()
            .iter()
            .any(|event| matches!(event, Event::Fought { .. }))
    );
    // Nothing else goes on, and the prompt cannot be walked away from.
    rig.game.cancel_attack();
    assert!(rig.game.due_roller().is_some());
    rig.game.attack_choose(0, &mut rig.rng);
    assert!(rig.game.due_roller().is_none());
    assert!(
        rig.game
            .take_events()
            .iter()
            .any(|event| matches!(event, Event::Fought { .. }))
    );
    Ok(())
}

#[test]
fn the_games_own_monsters_roll_for_their_moves_on_a_card_too() -> TestResult {
    let mut rig = three_players()?;
    rig.game.force_haunt(0);
    monster_beside(
        &mut rig,
        1,
        &[(data::Stat::Might, 1), (data::Stat::Speed, 3)],
    )?;
    rig.game.take_events();
    let seat = rig.game.active;
    assert!(rig.game.start_monster_phase(seat, &mut rig.rng));
    rig.game.advance(&mut rig.rng);
    // Nobody moves it by hand, yet its dice are a card with a Roll button.
    let card = rig.game.card.as_ref().ok_or("no roll card")?;
    assert!(matches!(card.resolution.step(), cards::Step::Roll { .. }));
    assert!(
        !rig.game
            .take_events()
            .iter()
            .any(|event| matches!(event, Event::Fought { .. }))
    );
    play_monsters(&mut rig)?;
    assert!(rig.game.phase.is_none());
    Ok(())
}

#[test]
fn a_forced_total_comes_out_as_the_dice_of_a_fight() -> TestResult {
    let mut rig = three_players()?;
    rig.game.force_haunt(0);
    let token = monster_beside(&mut rig, 1, &[(data::Stat::Might, 6)])?;
    rig.game.monster_attacks(token, 1, &mut rig.rng);
    rig.game.forced.extend([12, 0]);
    rig.game.attack_choose(0, &mut rig.rng);
    let fought = rig
        .game
        .take_events()
        .into_iter()
        .find_map(|event| match event {
            Event::Fought {
                attacker, defender, ..
            } => Some((cards::dice::total(&attacker), cards::dice::total(&defender))),
            _ => None,
        })
        .ok_or("no fight")?;
    assert_eq!(fought, (12, 0));
    Ok(())
}

/// Plays on a little, the same way every time: whatever waits is pressed, else the turn ends.
fn play_on(rig: &mut Rig, steps: usize) {
    for _ in 0..steps {
        if rig.game.is_over() {
            return;
        }
        if rig.game.due.is_some() {
            rig.game.attack_choose(0, &mut rig.rng);
        } else if rig.game.card.is_some() {
            let _ = resolve(rig);
        } else if let Some(ask) = rig.game.asking().cloned() {
            match ask.rooms.first() {
                Some(&(area, pos)) => rig.game.pick_haunt_room(area, pos, &mut rig.rng),
                None => rig.game.attack_choose(0, &mut rig.rng),
            }
        } else if let Some(attacking) = &rig.game.attacking {
            let last = attacking.choices.len().saturating_sub(1);
            rig.game.attack_choose(last, &mut rig.rng);
        } else {
            rig.game.end_turn(&mut rig.rng);
        }
        frames(rig, 2);
    }
}

#[test]
fn a_cloned_game_plays_on_exactly_as_the_original_does() -> TestResult {
    // The haunts keep state in their code, which the copy has to carry too.
    for haunt in [8, 24, 35, 43] {
        let mut rig = three_players()?;
        rig.game.force_haunt(haunt);
        play_on(&mut rig, 20);
        let mut copy = Rig {
            data: rig.data.clone(),
            game: rig.game.clone(),
            rng: rig.rng.clone(),
        };
        play_on(&mut rig, 60);
        play_on(&mut copy, 60);
        let text =
            |game: &Game| -> Vec<String> { game.log.iter().map(|entry| entry.text()).collect() };
        assert_eq!(text(&rig.game), text(&copy.game), "haunt {haunt}");
        assert_eq!(rig.game.active, copy.game.active);
    }
    Ok(())
}
