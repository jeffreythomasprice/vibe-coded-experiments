//! Every written haunt, played with random legal moves through the public `Game` API: it
//! must not panic, stall or ask something that cannot be answered.

use cards::{Answer, Step};
use data::{Area, GameData};
use house::Pos;
use rules::game::{Game, Pick};

type TestResult = Result<(), Box<dyn std::error::Error>>;

const MOVES: usize = 700;
/// How many of the same state in a row count as being stuck.
const STUCK: usize = 80;

fn data() -> Result<GameData, Box<dyn std::error::Error>> {
    Ok(include_str!("../../../data.toml").parse()?)
}

fn any<T: Copy>(rng: &mut fastrand::Rng, items: &[T]) -> Option<T> {
    rng.choice(items.iter().copied())
}

fn rooms(game: &Game) -> Vec<(Area, Pos)> {
    game.house
        .boards()
        .iter()
        .flat_map(|board| board.rooms().map(|(pos, _)| (board.area(), pos)))
        .collect()
}

/// Lets walks finish.
fn settle(game: &mut Game, rng: &mut fastrand::Rng) {
    for _ in 0..12 {
        game.tick(2.0, rng);
        game.step(rng);
    }
}

fn answer_card(game: &mut Game, rng: &mut fastrand::Rng) {
    let Some(card) = &game.card else {
        return;
    };
    match card.resolution.step().clone() {
        Step::Roll { .. } => game.answer(Answer::Roll, rng),
        Step::Offer => game.answer(Answer::Accept, rng),
        Step::Done => game.dismiss(rng),
        Step::Split { amount, .. } => game.answer(Answer::Split(rng.u32(0..=amount)), rng),
        Step::Choose { options, .. } => {
            game.answer(Answer::Option(rng.usize(0..options.len().max(1))), rng);
        }
        Step::ChooseStat(stats) => {
            if let Some(stat) = any(rng, &stats) {
                game.answer(Answer::Stat(stat), rng);
            }
        }
        Step::PickStat { options, .. } => {
            if let Some(stat) = any(rng, &options) {
                game.answer(Answer::Stat(stat), rng);
            }
        }
        Step::Target(_) => {
            let mut places = rooms(game);
            for board in game.house.boards() {
                places.extend(board.openings().into_iter().map(|pos| (board.area(), pos)));
            }
            rng.shuffle(&mut places);
            let waiting = format!("{:?}", game.card);
            for (area, pos) in places {
                for pick in [
                    Pick::Room(area, pos),
                    Pick::NewRoom(area, pos),
                    Pick::Spot(area, pos),
                ] {
                    game.pick_by(game.who_picks().unwrap_or(game.active), pick, rng);
                    if format!("{:?}", game.card) != waiting {
                        return;
                    }
                }
            }
            for side in [
                rooms::Side::North,
                rooms::Side::East,
                rooms::Side::South,
                rooms::Side::West,
            ] {
                game.pick_by(
                    game.who_picks().unwrap_or(game.active),
                    Pick::Doorway(side),
                    rng,
                );
                if format!("{:?}", game.card) != waiting {
                    return;
                }
            }
            game.answer(Answer::Nowhere, rng);
            if format!("{:?}", game.card) == waiting {
                game.answer(Answer::Cancel, rng);
            }
        }
    }
}

/// One random thing that could be done now.
fn act(game: &mut Game, rng: &mut fastrand::Rng) {
    if game.card.is_some() {
        answer_card(game, rng);
        return;
    }
    if let Some(ask) = game.asking().cloned() {
        if !ask.rooms.is_empty() && (ask.options.is_empty() || rng.u8(0..4) > 0) {
            if let Some((area, pos)) = any(rng, &ask.rooms) {
                game.pick_haunt_room(area, pos, rng);
            }
        } else {
            game.attack_choose(rng.usize(0..ask.options.len().max(1)), rng);
        }
        return;
    }
    if let Some(attacking) = &game.attacking {
        let count = attacking.labels.len().max(1);
        game.attack_choose(rng.usize(0..count), rng);
        return;
    }
    if game.falling.is_some() {
        let mut places = rooms(game);
        for board in game.house.boards() {
            places.extend(board.openings().into_iter().map(|pos| (board.area(), pos)));
        }
        rng.shuffle(&mut places);
        for (area, pos) in places {
            game.pick_by(
                game.who_picks().unwrap_or(game.active),
                Pick::NewRoom(area, pos),
                rng,
            );
            game.pick_by(
                game.who_picks().unwrap_or(game.active),
                Pick::Room(area, pos),
                rng,
            );
            if game.falling.is_none() {
                break;
            }
        }
        return;
    }
    if game.reveal.is_some() {
        game.turn_drawn(rng.u8(0..4));
        game.place_drawn();
        return;
    }
    let actions = game.haunt_actions();
    let openings = game.openings();
    let reachable = game.reachable_rooms();
    match rng.u8(0..10) {
        0..=2 if !actions.is_empty() => {
            if let Some(action) = rng.choice(&actions) {
                game.do_haunt_action(&action.id.clone(), rng);
            }
        }
        3 if game.can_attack() => game.begin_attack(),
        4..=5 => {
            if let Some(opening) = any(rng, &openings) {
                game.begin_reveal(opening, rng);
            }
        }
        6..=8 => {
            if let Some((area, pos)) = any(rng, &reachable) {
                game.move_to(area, pos, rng);
            }
        }
        _ => game.end_turn(rng),
    }
}

/// What tells one state of the game from the next.
fn fingerprint(game: &Game) -> String {
    format!(
        "{} {} {} {:?} {:?} {} {:?}",
        game.active,
        game.moves_left,
        game.turns,
        game.card
            .as_ref()
            .map(|card| format!("{:?}", card.resolution.step())),
        game.asking().map(|ask| ask.prompt.clone()),
        game.history.len(),
        // With one explorer left, only this shows that a turn has passed.
        game.rt.as_ref().map(|rt| rt.rounds),
    )
}

/// Plays one game: `before` moves of exploring, then the haunt, until it ends or the moves
/// run out.
fn play(data: &GameData, number: u32, players: usize, seed: u64) -> TestResult {
    let mut rng = fastrand::Rng::with_seed(seed);
    let mut cast: Vec<usize> = (0..data.characters.len()).collect();
    rng.shuffle(&mut cast);
    cast.truncate(players);
    let mut game = Game::new(data, &cast, 1, &mut rng)?;
    game.manual_monsters = seed.is_multiple_of(2);
    game.tick(0.0, &mut rng);

    // Build some of the house first.
    for _ in 0..rng.usize(40..200) {
        // No haunt of the house's own making.
        game.omens_drawn = 0;
        act(&mut game, &mut rng);
        settle(&mut game, &mut rng);
    }
    for _ in 0..30 {
        if game.card.is_none() && game.reveal.is_none() && game.attacking.is_none() {
            break;
        }
        game.omens_drawn = 0;
        act(&mut game, &mut rng);
        settle(&mut game, &mut rng);
    }
    if game.haunt_started() {
        return Ok(());
    }

    let entry = data.haunt_chart.omens.first().cloned().unwrap_or_default();
    let room = any(&mut rng, &rooms(&game))
        .map(|(area, pos)| game.room_name(area, pos))
        .unwrap_or_default();
    let revealer = game.active;
    game.begin_haunt(number, revealer, &entry, &room, &mut rng);
    game.step(&mut rng);

    let mut last = String::new();
    let mut same = 0;
    let mut recent = Vec::new();
    for _ in 0..MOVES {
        if game.is_over() {
            return Ok(());
        }
        act(&mut game, &mut rng);
        settle(&mut game, &mut rng);
        game.take_events();
        let now = fingerprint(&game);
        same = if now == last { same + 1 } else { 0 };
        recent.push(now.clone());
        last = now;
        if same >= STUCK {
            return Err(format!(
                "haunt {number}, {players} players, seed {seed}: stuck at {last}; reveal {:?}, \
                 queue {}, attacking {:?}, monsters moving {}, turn over {}, active dead {}, \
                 walking {}, party {:?}, grant due {}, phase {:?}",
                game.reveal.is_some(),
                game.queue.len(),
                game.attacking,
                game.moving_monsters(),
                game.turn_over,
                game.party[game.active].dead,
                game.walk.is_some(),
                game.party
                    .iter()
                    .enumerate()
                    .map(|(index, member)| (
                        member.dead,
                        game.role(index),
                        member.states.clone(),
                        member
                            .conditions
                            .iter()
                            .map(|c| c.rule.prevents.clone())
                            .collect::<Vec<_>>(),
                        member.conditions.len(),
                        member.stats.is_dead(),
                    ))
                    .collect::<Vec<_>>(),
                game.grant_due,
                game.current_monster()
            )
            .into());
        }
    }
    Ok(())
}

/// Plays the haunts whose number leaves this remainder, at every player count.
fn part(remainder: u32) -> TestResult {
    let data = data()?;
    let mut failures = Vec::new();
    for def in data
        .haunt_defs
        .iter()
        .filter(|def| def.number % 8 == remainder)
    {
        for players in 3..=6 {
            for seed in 0..2 {
                let seed = u64::from(def.number) * 100 + players as u64 * 10 + seed;
                let number = def.number;
                let outcome = std::panic::catch_unwind(|| {
                    play(&data, number, players, seed).map_err(|error| error.to_string())
                });
                match outcome {
                    Ok(Ok(())) => {}
                    Ok(Err(error)) => failures.push(error),
                    Err(_) => failures.push(format!(
                        "haunt {number}, {players} players, seed {seed}: panic"
                    )),
                }
                if failures.len() > 5 {
                    return Err(failures.join("\n").into());
                }
            }
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("\n").into())
    }
}

#[test]
fn random_play_first_eighth() -> TestResult {
    part(0)
}

#[test]
fn random_play_second_eighth() -> TestResult {
    part(1)
}

#[test]
fn random_play_third_eighth() -> TestResult {
    part(2)
}

#[test]
fn random_play_fourth_eighth() -> TestResult {
    part(3)
}

#[test]
fn random_play_fifth_eighth() -> TestResult {
    part(4)
}

#[test]
fn random_play_sixth_eighth() -> TestResult {
    part(5)
}

#[test]
fn random_play_seventh_eighth() -> TestResult {
    part(6)
}

#[test]
fn random_play_eighth_eighth() -> TestResult {
    part(7)
}
