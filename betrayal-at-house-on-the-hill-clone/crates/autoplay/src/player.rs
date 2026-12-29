//! The players: one legal move at a time, picked at random with a lean towards what gets
//! a game somewhere. They see the copy of the game that the server sends and ask for
//! their moves with commands, as the screen does.

use cards::{Answer, Step};
use data::{Area, GameData, ItemUse};
use house::Pos;
use protocol::Command;
use rules::game::{Game, Opening, Pick, Reveal};

use crate::play::Play;

/// Asks for something that cannot be refused for being out of turn.
fn go(play: &mut Play, command: Command) {
    if let Err(reason) = play.send(command) {
        tracing::warn!(reason, "a move was refused");
    }
}

/// The name of the room with this id.
pub(crate) fn title(data: &GameData, id: &str) -> String {
    data.rooms
        .iter()
        .find(|room| room.id == id)
        .map_or_else(|| id.to_owned(), |room| room.name.clone())
}

pub(crate) fn room_at(game: &Game, area: Area, pos: Pos) -> String {
    let id = game.room_name(area, pos);
    if id.is_empty() {
        format!("{} ({}, {})", area.title(), pos.x, pos.y)
    } else {
        title(&game.data, &id)
    }
}

pub(crate) fn name(game: &Game, member: usize) -> String {
    game.party
        .get(member)
        .map_or_else(|| "Someone".to_owned(), |member| member.name.clone())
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

/// Every place on the map a pick could be of, in a random order.
fn places(game: &Game, rng: &mut fastrand::Rng) -> Vec<(Area, Pos)> {
    let mut places = rooms(game);
    for board in game.house.boards() {
        places.extend(board.openings().into_iter().map(|pos| (board.area(), pos)));
    }
    rng.shuffle(&mut places);
    places
}

/// Lets walks finish. Only walks and putting a room down take time; the rules go by where
/// someone is heading, so nothing else waits for the figures to get there.
pub(crate) fn settle(play: &mut Play) {
    for _ in 0..12 {
        play.tick(2.0);
        let game = &play.client;
        if game.walk.is_none() && matches!(game.reveal, None | Some(Reveal::Turning(..))) {
            break;
        }
    }
}

/// Answers what the open card is waiting for.
fn answer_card(play: &mut Play) -> String {
    let game: &Game = &play.client;
    let Some(card) = &game.card else {
        return String::new();
    };
    let card_name = card.resolution.face().name.clone();
    let who = card
        .resolution
        .member()
        .map_or_else(|| name(game, game.active), |member| name(game, member));
    let step = card.resolution.step().clone();
    let done = if matches!(step, Step::Done) {
        let mut said: Vec<String> = card.resolution.notes().to_vec();
        said.extend(
            card.resolution
                .log()
                .iter()
                .map(|(member, text)| format!("{}: {text}", name(game, *member))),
        );
        said
    } else {
        Vec::new()
    };
    if game.can_decline() && play.rng.u8(0..5) == 0 {
        go(play, Command::DeclineCard);
        return format!("{who} ignores {card_name}");
    }
    match step {
        Step::Roll { dice, stat } => {
            go(play, Command::Answer(Answer::Roll));
            let with = stat.map_or_else(String::new, |stat| format!(" of {}", stat.name()));
            format!("{who} rolls {dice} dice{with} for {card_name}")
        }
        Step::Offer => {
            go(play, Command::Answer(Answer::Accept));
            format!("{who} takes up {card_name}")
        }
        Step::Done => {
            go(play, Command::Dismiss);
            if done.is_empty() {
                format!("{card_name} is put away")
            } else {
                format!("{card_name} is put away: {}", done.join("; "))
            }
        }
        Step::Split { amount, .. } => {
            let first = play.rng.u32(0..=amount);
            go(play, Command::Answer(Answer::Split(first)));
            format!(
                "{who} splits {amount} damage, {first} and {}",
                amount - first
            )
        }
        Step::Choose { prompt, options } => {
            let place = play.rng.usize(0..options.len().max(1));
            go(play, Command::Answer(Answer::Option(place)));
            let picked = options.get(place).map_or("", String::as_str);
            format!("{who}: {prompt} -> {picked}")
        }
        Step::ChooseStat(stats) => match any(&mut play.rng, &stats) {
            Some(stat) => {
                go(play, Command::Answer(Answer::Stat(stat)));
                format!("{who} picks {} for {card_name}", stat.name())
            }
            None => String::new(),
        },
        Step::PickStat { options, amount } => match any(&mut play.rng, &options) {
            Some(stat) => {
                go(play, Command::Answer(Answer::Stat(stat)));
                format!("{who} moves {} by {amount}", stat.name())
            }
            None => String::new(),
        },
        Step::Target(_) => pick_target(play, &card_name),
    }
}

/// Picks a place on the map for the open card, by trying them until one is taken.
fn pick_target(play: &mut Play, card: &str) -> String {
    let waiting = format!("{:?}", play.client.card);
    let chooser = play.client.who_picks().unwrap_or(play.client.active);
    // Those that the board says are open go first.
    let mut listed = play.client.target_rooms();
    play.rng.shuffle(&mut listed);
    let all = places(&play.client, &mut play.rng);
    for (area, pos) in listed.into_iter().chain(all) {
        for pick in [
            Pick::Room(area, pos),
            Pick::NewRoom(area, pos),
            Pick::Spot(area, pos),
        ] {
            go(play, Command::Pick(pick));
            if format!("{:?}", play.client.card) != waiting {
                return format!(
                    "{} picks {} for {card}",
                    name(&play.client, chooser),
                    room_at(&play.client, area, pos)
                );
            }
        }
    }
    for side in rooms::Side::ALL {
        go(play, Command::Pick(Pick::Doorway(side)));
        if format!("{:?}", play.client.card) != waiting {
            return format!("{} picks a door for {card}", name(&play.client, chooser));
        }
    }
    go(play, Command::Answer(Answer::Nowhere));
    if format!("{:?}", play.client.card) == waiting {
        go(play, Command::Answer(Answer::Cancel));
    }
    format!("there is nowhere to pick for {card}")
}

/// Something that could be done on a turn with nothing open.
#[derive(Debug, Clone)]
enum Move {
    Haunt(String, String),
    Attack,
    Reveal(Opening),
    Walk(Area, Pos),
    End,
    Fixture(u32, String),
    UseItem(u32, String),
    Drop(u32, String),
    Give(u32, usize, String),
    PickUp(usize, String),
    Link(usize),
    Free(usize, u32, String),
    BasementStairs,
    RevealTraitor,
    Exchange(usize),
}

/// What can be done now, each kind with its weight, which is shared among its choices.
fn moves(game: &Game) -> Vec<(u32, Vec<Move>)> {
    let walks: Vec<Move> = game
        .reachable_rooms()
        .into_iter()
        .map(|(area, pos)| Move::Walk(area, pos))
        .collect();
    let mut all = vec![(8, vec![Move::End])];
    if game.moving_monsters() {
        all.push((30, walks));
        return all;
    }
    let active = game.active;
    let haunt = game
        .haunt_actions()
        .into_iter()
        .map(|action| Move::Haunt(action.id, action.label))
        .collect();
    all.push((30, haunt));
    all.push((30, walks));
    all.push((20, game.openings().into_iter().map(Move::Reveal).collect()));
    if game.can_attack() {
        all.push((12, vec![Move::Attack]));
    }
    let fixtures = game
        .usable_fixtures()
        .into_iter()
        .map(|fixture| Move::Fixture(fixture.id, fixture.name.clone()))
        .collect();
    all.push((6, fixtures));
    if let Some(member) = game.party.get(active)
        && !member.dead
    {
        let items = member.inventory.items();
        let usable = items
            .iter()
            .filter(|item| item.use_ != ItemUse::Passive && game.can_use(item))
            .map(|item| Move::UseItem(item.serial(), item.name.clone()))
            .collect();
        all.push((5, usable));
        let dropped = items
            .iter()
            .filter(|item| item.can_drop())
            .map(|item| Move::Drop(item.serial(), item.name.clone()))
            .collect();
        all.push((1, dropped));
        let given = items
            .iter()
            .filter(|item| game.can_give(item.serial()).is_ok())
            .flat_map(|item| {
                game.people_here()
                    .into_iter()
                    .map(|to| Move::Give(item.serial(), to, item.name.clone()))
            })
            .collect();
        all.push((2, given));
    }
    if game.can_pick_up() {
        let pile = game
            .pile_here()
            .iter()
            .enumerate()
            .map(|(place, item)| Move::PickUp(place, item.name.clone()))
            .collect();
        all.push((8, pile));
    }
    if game.idle() {
        let links = game.links_here().into_iter();
        all.push((3, links.map(|(place, _)| Move::Link(place)).collect()));
        if game.can_free() {
            let held = game
                .freeable_here()
                .into_iter()
                .map(|(victim, id, what)| Move::Free(victim, id, what))
                .collect();
            all.push((10, held));
        }
    }
    if game.basement_stuck() {
        all.push((10, vec![Move::BasementStairs]));
    }
    if game.can_reveal_traitor(active) {
        all.push((1, vec![Move::RevealTraitor]));
    }
    let partners = game.exchange_partners().into_iter();
    all.push((2, partners.map(Move::Exchange).collect()));
    all
}

/// One of them, by weight.
fn choose(mut all: Vec<(u32, Vec<Move>)>, rng: &mut fastrand::Rng) -> Move {
    all.retain(|(_, choices)| !choices.is_empty());
    let total: u32 = all.iter().map(|(weight, _)| weight).sum();
    let mut roll = rng.u32(0..total.max(1));
    for (weight, choices) in all {
        if roll < weight {
            return rng.choice(choices).unwrap_or(Move::End);
        }
        roll -= weight;
    }
    Move::End
}

fn make(play: &mut Play, chosen: Move) -> String {
    let game: &Game = &play.client;
    let who = name(game, game.active);
    let refused = |what: String, error: &dyn std::fmt::Display| format!("{what}: {error}");
    match chosen {
        Move::Haunt(id, label) => {
            go(play, Command::HauntAction { id });
            format!("{who}: {label}")
        }
        Move::Attack => {
            go(play, Command::BeginAttack);
            format!("{who} attacks")
        }
        Move::Reveal(opening) => {
            go(play, Command::BeginReveal(opening));
            format!("{who} opens a door on the {}", opening.area.title())
        }
        Move::Walk(area, pos) => {
            let to = room_at(game, area, pos);
            go(play, Command::MoveTo { area, pos });
            format!("{who} makes for the {to}")
        }
        Move::End => {
            go(play, Command::EndTurn);
            format!("{who} ends the turn")
        }
        Move::Fixture(id, what) => {
            go(play, Command::UseFixture { id });
            format!("{who} tries the {what}")
        }
        Move::UseItem(serial, what) => {
            go(play, Command::UseItem { serial });
            format!("{who} uses the {what}")
        }
        Move::Drop(serial, what) => match play.send(Command::DropItem { serial }) {
            Ok(()) => format!("{who} drops the {what}"),
            Err(error) => refused(format!("{who} cannot drop the {what}"), &error),
        },
        Move::Give(serial, to, what) => {
            let to_name = name(game, to);
            match play.send(Command::GiveItem { serial, to }) {
                Ok(()) => format!("{who} gives the {what} to {to_name}"),
                Err(error) => refused(format!("{who} cannot give the {what}"), &error),
            }
        }
        Move::PickUp(place, what) => match play.send(Command::PickUp { place }) {
            Ok(()) => format!("{who} picks up the {what}"),
            Err(error) => refused(format!("{who} cannot pick up the {what}"), &error),
        },
        Move::Link(place) => {
            go(play, Command::TakeLink { place });
            format!("{who} takes a secret way")
        }
        Move::Free(victim, condition, what) => {
            let victim_name = name(game, victim);
            go(play, Command::FreeOther { victim, condition });
            format!("{who} tries to free {victim_name} of {what}")
        }
        Move::BasementStairs => {
            go(play, Command::PlaceBasementStairs);
            format!("{who} searches for the basement stairs")
        }
        Move::RevealTraitor => match play.send(Command::RevealTraitor) {
            Ok(()) => format!("{who} turns out to be the traitor"),
            Err(error) => refused(format!("{who} cannot reveal"), &error),
        },
        Move::Exchange(with) => {
            let other = name(game, with);
            match play.send(Command::ExchangeTokens { with }) {
                Ok(()) => format!("{who} trades tokens with {other}"),
                Err(error) => refused(format!("{who} cannot trade tokens"), &error),
            }
        }
    }
}

/// Makes one random move, and says what it was.
pub(crate) fn act(play: &mut Play) -> String {
    let game: &Game = &play.client;
    if game.card.is_some() {
        return answer_card(play);
    }
    if let Some(ask) = game.asking().cloned() {
        let chooser = name(game, ask.chooser);
        if !ask.rooms.is_empty()
            && (ask.options.is_empty() || play.rng.u8(0..4) > 0)
            && let Some((area, pos)) = any(&mut play.rng, &ask.rooms)
        {
            let to = room_at(game, area, pos);
            if ask.placing.is_some() {
                let quarter_turns = play.rng.u8(0..4);
                go(
                    play,
                    Command::Turn {
                        quarter_turns,
                        hovered: Some((area, pos)),
                    },
                );
            }
            go(play, Command::PickHauntRoom { area, pos });
            return format!("{chooser}: {} -> {to}", ask.prompt);
        }
        let place = play.rng.usize(0..ask.options.len().max(1));
        go(play, Command::AttackChoose { place });
        let picked = ask.options.get(place).map_or("", String::as_str);
        return format!("{chooser}: {} -> {picked}", ask.prompt);
    }
    if let Some(attacking) = &game.attacking {
        let place = play.rng.usize(0..attacking.labels.len().max(1));
        let line = format!(
            "{}: {} -> {}",
            name(game, game.active),
            attacking.prompt,
            attacking.labels.get(place).map_or("", String::as_str)
        );
        go(play, Command::AttackChoose { place });
        return line;
    }
    if game.falling.is_some() {
        let chooser = game.who_picks().unwrap_or(game.active);
        let all = places(game, &mut play.rng);
        for (area, pos) in all {
            go(play, Command::Pick(Pick::NewRoom(area, pos)));
            go(play, Command::Pick(Pick::Room(area, pos)));
            if play.client.falling.is_none() {
                return format!(
                    "{} puts the fall at {}",
                    name(&play.client, chooser),
                    room_at(&play.client, area, pos)
                );
            }
        }
        return format!("{} finds nowhere to fall", name(&play.client, chooser));
    }
    if game.reveal.is_some() {
        let quarter_turns = play.rng.u8(0..4);
        go(
            play,
            Command::Turn {
                quarter_turns,
                hovered: None,
            },
        );
        go(play, Command::PlaceDrawn);
        return format!(
            "{} puts the room down",
            name(&play.client, play.client.active)
        );
    }
    let chosen = choose(moves(game), &mut play.rng);
    make(play, chosen)
}
