//! Haunt 1, The Mummy Walks.

use data::{CardKind, Stat};

use super::{by_distance, far_room, heroes_win, traitor_wins};
use crate::game::{FightReport, Foe, Game, HauntOption, HauntScript, Outcome};
use crate::haunt::Role;

const GIRL: &str = "girl";
const BOOK: &str = "book";
const SARCOPHAGUS: &str = "sarcophagus_token";
/// What the traitor can hand to the Mummy.
const GIFTS: [&str; 3] = [GIRL, "ring", "holy_symbol"];
const GIVE: &str = "give_mummy";
/// The rooms where the true name can be found, besides that of the Sarcophagus.
const STUDIES: [&str; 2] = ["research_laboratory", "library"];

pub(super) struct Mummy;

impl Mummy {
    fn sarcophagus(game: &Game) -> Option<super::Room> {
        game.tokens
            .iter()
            .find(|(_, tokens)| tokens.iter().any(|token| token == SARCOPHAGUS))
            .map(|(&at, _)| at)
    }

    fn mummy(game: &Game) -> Option<u32> {
        game.living_monsters("mummy").first().copied()
    }

    fn mummy_holds(game: &Game, id: &str) -> bool {
        game.monsters
            .iter()
            .any(|each| each.carried.iter().any(|item| item.id == id))
    }

    fn gifts(game: &Game, member: usize) -> bool {
        game.role(member) != Role::Hero
            && Self::mummy(game)
                .is_some_and(|token| game.monster_room(token) == game.room_of(member))
            && GIFTS.iter().any(|&id| game.held(member, id) > 0)
    }
}

impl HauntScript for Mummy {
    fn step(&mut self, game: &mut Game, id: &str, member: usize, rng: &mut fastrand::Rng) {
        match id {
            // The Girl goes to a far room of the floor the haunt began on.
            "the_girl" => {
                for each in 0..game.party.len() {
                    game.take_item(each, GIRL);
                }
                let Some(start) = Self::sarcophagus(game) else {
                    return;
                };
                let rooms = by_distance(game, start, Some(start.0));
                if let Some(at) = far_room(&rooms, 5, rng) {
                    game.drop_at(at, GIRL);
                }
            }
            GIVE if Self::gifts(game, member) => {
                for id in GIFTS {
                    if game.take_item(member, id)
                        && let Some(item) = game.make_item(id)
                        && let Some(mummy) = game
                            .monsters
                            .iter_mut()
                            .find(|each| each.kind.def.as_deref() == Some("mummy"))
                    {
                        mummy.carried.push(item);
                    }
                }
                game.notice("The Mummy takes what it is given");
            }
            _ => {}
        }
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        if Self::gifts(game, member) {
            vec![HauntOption::new(GIVE, "Give it to the Mummy")]
        } else {
            Vec::new()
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
            // Banished: a Sanity attack with the Book, once the spell is known.
            (Foe::Explorer(hero), Foe::Monster(_))
                if fight.stat == Stat::Sanity
                    && game.role(hero) == Role::Hero
                    && game.held(hero, BOOK) > 0
                    && game.counter("spell") > 0 =>
            {
                game.finish(heroes_win("the Mummy is banished"));
                true
            }
            // It takes an item or the Girl, or drains Speed before Might.
            (Foe::Monster(token), Foe::Explorer(victim)) => {
                if fight.margin >= 2 {
                    for id in GIFTS {
                        if game.take_item(victim, id) {
                            let item = game.make_item(id);
                            if let (Some(item), Some(mummy)) = (
                                item,
                                game.monsters
                                    .iter_mut()
                                    .find(|each| each.monster.token == token),
                            ) {
                                mummy.carried.push(item);
                            }
                            game.notice("The Mummy takes it");
                            return true;
                        }
                    }
                }
                let margin = i32::try_from(fight.margin).unwrap_or(i32::MAX);
                let Some(explorer) = game.party.get(victim) else {
                    return false;
                };
                let slowed = explorer.stats.get(Stat::Speed).at_lowest();
                if slowed {
                    game.change_trait(victim, Stat::Might, -margin);
                } else {
                    game.party[victim]
                        .stats
                        .get_mut(Stat::Speed)
                        .adjust_alive(-margin);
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
