//! Haunt 1, The Mummy Walks.

use data::{Area, CardKind, Stat};
use house::Pos;

use super::{by_distance, far_room, heroes_win, traitor_wins};
use crate::game::{FightReport, Foe, Game, HauntOption, HauntScript, Outcome};
use crate::haunt::Role;

const GIRL: &str = "girl";
const BOOK: &str = "book";
const SARCOPHAGUS: &str = "sarcophagus_token";
const GIRL_TOKEN: &str = "girl_token";
const PUT_GIRL: &str = "put_girl";
const GIVE: &str = "give_mummy:";
/// The question of what the Mummy does with a blow of 2 or more: `rob:<victim>:<margin>`.
const ROB: &str = "rob:";
/// The rooms where the true name can be found, besides that of the Sarcophagus.
const STUDIES: [&str; 2] = ["research_laboratory", "library"];

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct Mummy;

impl Mummy {
    fn sarcophagus(game: &Game) -> Option<super::Room> {
        game.tokens
            .iter()
            .find(|(_, tokens)| tokens.iter().any(|token| token == SARCOPHAGUS))
            .map(|(&at, _)| at)
    }

    /// The rooms at least `at_least` away, or else the farthest ones.
    fn far_rooms(rooms: &[(u32, super::Room)], at_least: u32) -> Vec<super::Room> {
        let Some(farthest) = rooms.first().map(|first| first.0) else {
            return Vec::new();
        };
        let wanted = at_least.min(farthest);
        rooms
            .iter()
            .filter(|&&(distance, _)| distance >= wanted)
            .map(|&(_, room)| room)
            .collect()
    }

    fn mummy(game: &Game) -> Option<u32> {
        game.living_monsters("mummy").first().copied()
    }

    fn mummy_holds(game: &Game, id: &str) -> bool {
        game.monsters
            .iter()
            .any(|each| each.carried.iter().any(|item| item.id == id))
    }

    /// What the traitor, beside the Mummy, can hand to it.
    fn gifts(game: &Game, member: usize) -> Vec<(String, String)> {
        let beside = game.role(member) != Role::Hero
            && Self::mummy(game)
                .is_some_and(|token| game.monster_room(token) == game.room_of(member));
        if !beside {
            return Vec::new();
        }
        let mut gifts: Vec<(String, String)> = game.party[member]
            .inventory
            .items()
            .iter()
            .filter(|item| item.tradable || item.id == GIRL)
            .map(|item| (item.id.clone(), item.name.clone()))
            .collect();
        gifts.dedup();
        gifts
    }

    /// What the Mummy can take from someone it has beaten soundly.
    fn loot(game: &Game, victim: usize) -> Vec<(String, String)> {
        game.party.get(victim).map_or_else(Vec::new, |victim| {
            victim
                .inventory
                .items()
                .iter()
                .filter(|item| item.stealable || item.id == GIRL)
                .map(|item| (item.id.clone(), item.name.clone()))
                .collect()
        })
    }

    /// Moves an item from an explorer into the Mummy's keeping.
    fn hand_over(game: &mut Game, from: usize, id: &str) {
        let Some(token) = Self::mummy(game) else {
            return;
        };
        if game.take_item(from, id)
            && let Some(item) = game.make_item(id)
            && let Some(mummy) = game
                .monsters
                .iter_mut()
                .find(|each| each.monster.token == token)
        {
            mummy.carried.push(item);
        }
    }

    /// The Mummy's touch: Speed until that is at its lowest, and Might after.
    fn drain(game: &mut Game, victim: usize, margin: u32) {
        let margin = i32::try_from(margin).unwrap_or(i32::MAX);
        let Some(explorer) = game.party.get_mut(victim) else {
            return;
        };
        if explorer.stats.get(Stat::Speed).at_lowest() {
            game.change_trait(victim, Stat::Might, -margin);
        } else {
            explorer.stats.get_mut(Stat::Speed).adjust_alive(-margin);
        }
    }
}

impl HauntScript for Mummy {
    fn step(&mut self, game: &mut Game, id: &str, member: usize, rng: &mut fastrand::Rng) {
        // The Girl goes to a far room of the floor the haunt began on.
        if id == "the_girl" {
            for each in 0..game.party.len() {
                game.take_item(each, GIRL);
            }
            // Nobody draws a second one.
            if game.decks.search(GIRL, rng) {
                game.decks.draw(CardKind::Omen, rng);
            }
            let Some(start) = Self::sarcophagus(game) else {
                return;
            };
            let rooms = by_distance(game, start, Some(start.0));
            let far = Self::far_rooms(&rooms, 5);
            match game.traitor().filter(|_| !far.is_empty()) {
                Some(traitor) => {
                    game.ask_room(
                        traitor,
                        PUT_GIRL,
                        "Where does the Girl wait?",
                        far,
                        Vec::new(),
                    );
                }
                None => {
                    if let Some(at) = far_room(&rooms, 5, rng) {
                        game.place_token(at, GIRL_TOKEN);
                    }
                }
            }
        } else if let Some(gift) = id.strip_prefix(GIVE)
            && Self::gifts(game, member).iter().any(|each| each.0 == gift)
        {
            Self::hand_over(game, member, gift);
            game.notice("The Mummy takes what it is given");
        }
    }

    fn on_enter_room(
        &mut self,
        game: &mut Game,
        member: usize,
        area: Area,
        pos: Pos,
        _rng: &mut fastrand::Rng,
    ) {
        let waiting = game
            .tokens
            .get(&(area, pos))
            .is_some_and(|tokens| tokens.iter().any(|token| token == GIRL_TOKEN));
        if waiting && game.grant(member, GIRL) {
            game.remove_token((area, pos), GIRL_TOKEN);
            game.notice(format!("{} takes in the Girl", game.name_of(member)));
        }
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        Self::gifts(game, member)
            .into_iter()
            .map(|(id, name)| {
                HauntOption::new(
                    format!("{GIVE}{id}"),
                    format!("Give the {name} to the Mummy"),
                )
            })
            .collect()
    }

    /// On a 0 or a 1 the Mummy slips through a secret passage.
    fn passage(&self, game: &Game, token: u32, moves: u32) -> bool {
        moves <= 1 && Self::mummy(game) == Some(token)
    }

    fn picked(
        &mut self,
        game: &mut Game,
        key: &str,
        at: (Area, Pos),
        _member: usize,
        _rng: &mut fastrand::Rng,
    ) {
        if key == PUT_GIRL {
            game.place_token(at, GIRL_TOKEN);
        }
    }

    fn chose(
        &mut self,
        game: &mut Game,
        key: &str,
        option: usize,
        _member: usize,
        _rng: &mut fastrand::Rng,
    ) {
        let Some((victim, margin)) = key
            .strip_prefix(ROB)
            .and_then(|rest| rest.split_once(':'))
            .and_then(|(victim, margin)| Some((victim.parse().ok()?, margin.parse().ok()?)))
        else {
            return;
        };
        match Self::loot(game, victim).get(option) {
            Some((id, _)) => {
                Self::hand_over(game, victim, id);
                game.notice("The Mummy takes it");
            }
            None => Self::drain(game, victim, margin),
        }
    }

    fn before_draw(
        &mut self,
        game: &mut Game,
        member: usize,
        kind: CardKind,
        rng: &mut fastrand::Rng,
    ) -> bool {
        if kind != CardKind::Omen {
            return false;
        }
        if game.role(member) == Role::Hero {
            return !game.in_play(BOOK) && game.take_card(member, BOOK, rng);
        }
        !game.in_play("ring")
            && !game.in_play("holy_symbol")
            && (game.take_card(member, "ring", rng) || game.take_card(member, "holy_symbol", rng))
    }

    fn fought(&mut self, game: &mut Game, fight: &FightReport, _rng: &mut fastrand::Rng) -> bool {
        match (fight.winner, fight.loser) {
            // Banished: a Sanity attack once the spell is known, with the Book in the room.
            (Foe::Explorer(hero), Foe::Monster(_))
                if fight.stat == Stat::Sanity
                    && game.role(hero) == Role::Hero
                    && game
                        .holder_of(BOOK)
                        .is_some_and(|holder| game.room_of(holder) == game.room_of(hero))
                    && game.counter("spell") > 0 =>
            {
                game.finish(heroes_win("the Mummy is banished"));
                true
            }
            // Its own blows rob, or drain Speed before Might.
            (Foe::Monster(_), Foe::Explorer(victim)) if fight.attacker == fight.winner => {
                let loot = Self::loot(game, victim);
                match game.traitor() {
                    Some(traitor) if fight.margin >= 2 && !loot.is_empty() => {
                        let mut options: Vec<String> = loot
                            .iter()
                            .map(|(_, name)| format!("Take the {name}"))
                            .collect();
                        options.push("Deal the damage".to_owned());
                        game.ask(
                            traitor,
                            &format!("{ROB}{victim}:{}", fight.margin),
                            "The Mummy has the better of them",
                            options,
                        );
                    }
                    _ => Self::drain(game, victim, fight.margin),
                }
                true
            }
            _ => false,
        }
    }

    fn check_win(&mut self, game: &Game) -> Option<Outcome> {
        let home =
            Self::mummy(game).and_then(|token| game.monster_room(token)) == Self::sarcophagus(game);
        (home
            && Self::mummy_holds(game, GIRL)
            && (Self::mummy_holds(game, "ring") || Self::mummy_holds(game, "holy_symbol")))
        .then(|| traitor_wins("the Mummy takes its bride"))
    }

    fn may_use(&self, game: &Game, member: usize, id: &str) -> bool {
        if id != "find_name" {
            return true;
        }
        let here = game.room_of(member);
        here == Self::sarcophagus(game)
            || STUDIES.iter().any(|room| game.room_id_of(member) == *room)
    }
}
