//! The players: one legal move at a time, picked at random with a lean towards what gets
//! a game somewhere. Everything goes through the public `Game` API, as the screen does.

use cards::{Answer, Step};
use data::{Area, GameData, ItemUse};
use house::Pos;
use rules::game::{Game, Opening, Pick, Reveal};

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
pub(crate) fn settle(game: &mut Game, rng: &mut fastrand::Rng) {
    for _ in 0..12 {
        game.tick(2.0, rng);
        game.step(rng);
        if game.walk.is_none() && matches!(game.reveal, None | Some(Reveal::Turning(..))) {
            break;
        }
    }
}

/// Answers what the open card is waiting for.
fn answer_card(game: &mut Game, rng: &mut fastrand::Rng) -> String {
    let Some(card) = &game.card else {
        return String::new();
    };
    let card_name = card.resolution.face().name.clone();
    let who = card
        .resolution
        .member()
        .map_or_else(|| name(game, game.active), |member| name(game, member));
    let step = card.resolution.step().clone();
    if game.can_decline() && rng.u8(0..5) == 0 {
        game.decline_card(rng);
        return format!("{who} ignores {card_name}");
    }
    match step {
        Step::Roll { dice, stat } => {
            game.answer(Answer::Roll, rng);
            let with = stat.map_or_else(String::new, |stat| format!(" of {}", stat.name()));
            format!("{who} rolls {dice} dice{with} for {card_name}")
        }
        Step::Offer => {
            game.answer(Answer::Accept, rng);
            format!("{who} takes up {card_name}")
        }
        Step::Done => {
            let mut said: Vec<String> = card.resolution.notes().to_vec();
            said.extend(
                card.resolution
                    .log()
                    .iter()
                    .map(|(member, text)| format!("{}: {text}", name(game, *member))),
            );
            game.dismiss(rng);
            if said.is_empty() {
                format!("{card_name} is put away")
            } else {
                format!("{card_name} is put away: {}", said.join("; "))
            }
        }
        Step::Split { amount, .. } => {
            let first = rng.u32(0..=amount);
            game.answer(Answer::Split(first), rng);
            format!(
                "{who} splits {amount} damage, {first} and {}",
                amount - first
            )
        }
        Step::Choose { prompt, options } => {
            let place = rng.usize(0..options.len().max(1));
            game.answer(Answer::Option(place), rng);
            let picked = options.get(place).map_or("", String::as_str);
            format!("{who}: {prompt} -> {picked}")
        }
        Step::ChooseStat(stats) => match any(rng, &stats) {
            Some(stat) => {
                game.answer(Answer::Stat(stat), rng);
                format!("{who} picks {} for {card_name}", stat.name())
            }
            None => String::new(),
        },
        Step::PickStat { options, amount } => match any(rng, &options) {
            Some(stat) => {
                game.answer(Answer::Stat(stat), rng);
                format!("{who} moves {} by {amount}", stat.name())
            }
            None => String::new(),
        },
        Step::Target(_) => pick_target(game, &card_name, rng),
    }
}

/// Picks a place on the map for the open card, by trying them until one is taken.
fn pick_target(game: &mut Game, card: &str, rng: &mut fastrand::Rng) -> String {
    let waiting = format!("{:?}", game.card);
    let chooser = game.who_picks().unwrap_or(game.active);
    // Those that the board says are open go first.
    let mut listed = game.target_rooms();
    rng.shuffle(&mut listed);
    for (area, pos) in listed.into_iter().chain(places(game, rng)) {
        for pick in [
            Pick::Room(area, pos),
            Pick::NewRoom(area, pos),
            Pick::Spot(area, pos),
        ] {
            game.pick_by(chooser, pick, rng);
            if format!("{:?}", game.card) != waiting {
                return format!(
                    "{} picks {} for {card}",
                    name(game, chooser),
                    room_at(game, area, pos)
                );
            }
        }
    }
    for side in rooms::Side::ALL {
        game.pick_by(chooser, Pick::Doorway(side), rng);
        if format!("{:?}", game.card) != waiting {
            return format!("{} picks a door for {card}", name(game, chooser));
        }
    }
    game.answer(Answer::Nowhere, rng);
    if format!("{:?}", game.card) == waiting {
        game.answer(Answer::Cancel, rng);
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

fn make(game: &mut Game, chosen: Move, rng: &mut fastrand::Rng) -> String {
    let who = name(game, game.active);
    let refused = |what: String, error: &dyn std::fmt::Display| format!("{what}: {error}");
    match chosen {
        Move::Haunt(id, label) => {
            game.do_haunt_action(&id, rng);
            format!("{who}: {label}")
        }
        Move::Attack => {
            game.begin_attack();
            format!("{who} attacks")
        }
        Move::Reveal(opening) => {
            game.begin_reveal(opening, rng);
            format!("{who} opens a door on the {}", opening.area.title())
        }
        Move::Walk(area, pos) => {
            let to = room_at(game, area, pos);
            game.move_to(area, pos, rng);
            format!("{who} makes for the {to}")
        }
        Move::End => {
            game.end_turn(rng);
            format!("{who} ends the turn")
        }
        Move::Fixture(id, what) => {
            game.use_fixture(id, rng);
            format!("{who} tries the {what}")
        }
        Move::UseItem(serial, what) => {
            game.use_item(serial, rng);
            format!("{who} uses the {what}")
        }
        Move::Drop(serial, what) => match game.drop_item(serial) {
            Ok(()) => format!("{who} drops the {what}"),
            Err(error) => refused(format!("{who} cannot drop the {what}"), &error),
        },
        Move::Give(serial, to, what) => {
            let to_name = name(game, to);
            match game.give_item(serial, to) {
                Ok(()) => format!("{who} gives the {what} to {to_name}"),
                Err(error) => refused(format!("{who} cannot give the {what}"), &error),
            }
        }
        Move::PickUp(place, what) => match game.pick_up(&[place]) {
            Ok(()) => format!("{who} picks up the {what}"),
            Err(error) => refused(format!("{who} cannot pick up the {what}"), &error),
        },
        Move::Link(place) => {
            game.take_link(place, rng);
            format!("{who} takes a secret way")
        }
        Move::Free(victim, id, what) => {
            let victim_name = name(game, victim);
            game.free_other(victim, id, rng);
            format!("{who} tries to free {victim_name} of {what}")
        }
        Move::BasementStairs => {
            game.place_basement_stairs(rng);
            format!("{who} searches for the basement stairs")
        }
        Move::RevealTraitor => match game.reveal_traitor(game.active) {
            Ok(()) => format!("{who} turns out to be the traitor"),
            Err(error) => refused(format!("{who} cannot reveal"), &error),
        },
        Move::Exchange(with) => {
            let other = name(game, with);
            match game.exchange_tokens(with, rng) {
                Ok(()) => format!("{who} trades tokens with {other}"),
                Err(error) => refused(format!("{who} cannot trade tokens"), &error),
            }
        }
    }
}

/// Makes one random move, and says what it was.
pub(crate) fn act(game: &mut Game, rng: &mut fastrand::Rng) -> String {
    if game.card.is_some() {
        return answer_card(game, rng);
    }
    if let Some(ask) = game.asking().cloned() {
        let chooser = name(game, ask.chooser);
        if !ask.rooms.is_empty()
            && (ask.options.is_empty() || rng.u8(0..4) > 0)
            && let Some((area, pos)) = any(rng, &ask.rooms)
        {
            let to = room_at(game, area, pos);
            game.pick_haunt_room(area, pos, rng);
            return format!("{chooser}: {} -> {to}", ask.prompt);
        }
        let place = rng.usize(0..ask.options.len().max(1));
        game.attack_choose(place, rng);
        let picked = ask.options.get(place).map_or("", String::as_str);
        return format!("{chooser}: {} -> {picked}", ask.prompt);
    }
    if let Some(attacking) = &game.attacking {
        let place = rng.usize(0..attacking.labels.len().max(1));
        let line = format!(
            "{}: {} -> {}",
            name(game, game.active),
            attacking.prompt,
            attacking.labels.get(place).map_or("", String::as_str)
        );
        game.attack_choose(place, rng);
        return line;
    }
    if game.falling.is_some() {
        let chooser = game.who_picks().unwrap_or(game.active);
        for (area, pos) in places(game, rng) {
            game.pick_by(chooser, Pick::NewRoom(area, pos), rng);
            game.pick_by(chooser, Pick::Room(area, pos), rng);
            if game.falling.is_none() {
                return format!(
                    "{} puts the fall at {}",
                    name(game, chooser),
                    room_at(game, area, pos)
                );
            }
        }
        return format!("{} finds nowhere to fall", name(game, chooser));
    }
    if game.reveal.is_some() {
        game.turn_drawn(rng.u8(0..4));
        game.place_drawn();
        return format!("{} puts the room down", name(game, game.active));
    }
    let chosen = choose(moves(game), rng);
    make(game, chosen, rng)
}
