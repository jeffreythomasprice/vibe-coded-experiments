//! Haunt 31, Airborne. Nobody is the traitor, and each hero who gets out has won.

use data::{Area, CardKind, Stat};
use house::Pos;

use super::{Room, heroes_win};
use crate::game::{Game, HauntOption, HauntScript, Outcome, RollCard, RollDice};

const LIFT: &str = "mystic_elevator";
const PACK: &str = "parachute";
const SPENT: &str = "spent_token";
const SEARCH_MIND: &str = "search_parachute_knowledge";
const SEARCH_LEGS: &str = "search_parachute_speed";
const JUMP_MIND: &str = "jump_knowledge";
const JUMP_NERVE: &str = "jump_sanity";
const WRESTLE: &str = "wrestle:";
const TRICK: &str = "trick:";
const FOUND: &str = "airborne:search";
const LEAP: &str = "airborne:jump";
const FIRST: &str = "airborne:first:";
const SECOND: &str = "airborne:second:";
const EXITS: [&str; 5] = [
    "entrance_hall",
    "balcony",
    "tower",
    "coal_chute",
    "collapsed_room",
];

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Airborne {
    /// Parachutes not yet found.
    hidden: usize,
    begun: bool,
    /// The grabber's total, and who, while the other rolls against it.
    contest: Option<(usize, u32)>,
}

impl Airborne {
    fn omen_room(game: &Game, member: usize) -> bool {
        game.room_cards
            .get(&game.room_id_of(member))
            .copied()
            .flatten()
            == Some(CardKind::Omen)
    }

    fn searched(game: &Game, at: Room) -> bool {
        game.tokens
            .get(&at)
            .is_some_and(|tokens| tokens.iter().any(|token| token == SPENT))
    }
}

impl Airborne {
    /// Everyone in the basement is put in the lift (or the foyer, with none), and the
    /// basement is gone.
    fn evacuate(game: &mut Game, lift: Option<(Area, Pos)>, rng: &mut fastrand::Rng) {
        let refuge = lift.or_else(|| game.house.find("foyer"));
        for member in 0..game.party.len() {
            if game
                .room_of(member)
                .is_some_and(|at| at.0 == Area::Basement)
                && let Some(to) = refuge
            {
                game.place_explorer(member, to, rng);
            }
        }
        for (_, area, pos) in game.open_rooms() {
            if area == Area::Basement {
                game.close_room((area, pos), "is gone");
            }
        }
    }
}

impl HauntScript for Airborne {
    fn setup(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        self.hidden = game.party.len() / 2;
        self.begun = true;
        let lift = game.house.find(LIFT).filter(|at| at.0 != Area::Basement);
        if lift.is_none() {
            // The revealer searches the stack for it and puts it on the ground or upper floor.
            let revealer = game.haunt.as_ref().map_or(0, |haunt| haunt.revealer);
            let mut places = game.places_for_room(LIFT, rng);
            places.retain(|at| at.0 != Area::Basement);
            if game.ask_build(
                revealer,
                LIFT,
                "Where does the Mystic Elevator go?",
                LIFT,
                Some(places),
                rng,
            ) {
                return;
            }
        }
        let lift = lift.or_else(|| game.build_room(LIFT, rng));
        Self::evacuate(game, lift, rng);
    }

    fn picked(
        &mut self,
        game: &mut Game,
        key: &str,
        at: (Area, Pos),
        _member: usize,
        rng: &mut fastrand::Rng,
    ) {
        if key == LIFT && game.build_room_at(LIFT, at, rng) {
            Self::evacuate(game, Some(at), rng);
        }
    }

    /// Heroes slow each other as monsters would.
    fn step_surcharge(&self, game: &Game, member: usize, at: (Area, Pos)) -> u32 {
        let others = game
            .heroes()
            .into_iter()
            .filter(|&other| other != member && game.room_of(other) == Some(at));
        u32::try_from(others.count()).unwrap_or(0)
    }

    /// Nobody can carry two Parachutes.
    fn may_take(&self, game: &Game, member: usize, item: &str) -> bool {
        item != PACK || game.held(member, PACK) == 0
    }

    fn area_open(&self, _game: &Game, area: Area) -> bool {
        area != Area::Basement
    }

    /// The ways down go nowhere now.
    fn ignores_room(&self, _game: &Game, _member: usize, room: &str) -> bool {
        ["collapsed_room", "coal_chute"].contains(&room)
    }

    /// Nothing below ground is left.
    fn may_enter(&self, _game: &Game, _member: Option<usize>, room: (Area, Pos)) -> bool {
        room.0 != Area::Basement
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        let mut actions = Vec::new();
        let Some(here) = game.room_of(member) else {
            return actions;
        };
        if game.held(member, PACK) == 0 {
            if self.hidden > 0
                && Self::omen_room(game, member)
                && !Self::searched(game, here)
                && !game.acted(SEARCH_MIND)
                && !game.acted(SEARCH_LEGS)
            {
                actions.push(HauntOption::new(SEARCH_MIND, "Search (Knowledge 4+)"));
                actions.push(HauntOption::new(SEARCH_LEGS, "Search (Speed 4+)"));
            }
            if !game.attacked {
                for other in game.heroes() {
                    if other != member
                        && game.room_of(other) == Some(here)
                        && game.held(other, PACK) > 0
                    {
                        let name = game.name_of(other);
                        actions.push(HauntOption::new(
                            format!("{WRESTLE}{other}"),
                            format!("Wrestle {name} for the Parachute (Might)"),
                        ));
                        actions.push(HauntOption::new(
                            format!("{TRICK}{other}"),
                            format!("Trick {name} out of it (Knowledge)"),
                        ));
                    }
                }
            }
        } else if EXITS.contains(&game.room_id_of(member).as_str())
            && game.moves_left > 0
            && !game.acted(JUMP_MIND)
            && !game.acted(JUMP_NERVE)
        {
            actions.push(HauntOption::new(JUMP_MIND, "Jump (Knowledge 4+)"));
            actions.push(HauntOption::new(JUMP_NERVE, "Jump (Sanity 4+)"));
        }
        actions
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, _rng: &mut fastrand::Rng) {
        match id {
            SEARCH_MIND | SEARCH_LEGS => {
                let stat = if id == SEARCH_MIND {
                    Stat::Knowledge
                } else {
                    Stat::Speed
                };
                let card = RollCard::new(
                    FOUND,
                    member,
                    "Search for a parachute",
                    RollDice::Trait(stat, 0),
                )
                .text(format!("Roll {}: 4 or more finds a Parachute", stat.name()))
                .pass(4, "A Parachute", "Nothing here");
                game.roll_card(card);
            }
            JUMP_MIND | JUMP_NERVE => {
                let stat = if id == JUMP_MIND {
                    Stat::Knowledge
                } else {
                    Stat::Sanity
                };
                game.moves_left = game.moves_left.saturating_sub(1);
                let card = RollCard::new(LEAP, member, "Jump", RollDice::Trait(stat, 0))
                    .text(format!(
                        "Roll {}: 4 or more and you float away",
                        stat.name()
                    ))
                    .pass(4, "You get out", "You hold back");
                game.roll_card(card);
            }
            _ => {
                let (stat, other) = if let Some(other) = id.strip_prefix(WRESTLE) {
                    (Stat::Might, other)
                } else if let Some(other) = id.strip_prefix(TRICK) {
                    (Stat::Knowledge, other)
                } else {
                    return;
                };
                let Ok(other) = other.parse::<usize>() else {
                    return;
                };
                game.attacked = true;
                let name = game.name_of(other);
                let first = RollCard::new(
                    format!("{FIRST}{other}"),
                    member,
                    "Take the Parachute",
                    RollDice::Trait(stat, 0),
                )
                .text(format!(
                    "Roll {} against {name}'s: the higher wins",
                    stat.name()
                ))
                .total();
                let second = RollCard::new(
                    format!("{SECOND}{member}:{other}"),
                    other,
                    "Hold the Parachute",
                    RollDice::Trait(stat, 0),
                )
                .text(format!(
                    "Roll {} against the one who grabs: the higher wins",
                    stat.name()
                ))
                .total();
                game.roll_card(first);
                game.roll_card(second);
                game.end_turn_soon();
            }
        }
    }

    fn rolled(
        &mut self,
        game: &mut Game,
        key: &str,
        row: usize,
        total: u32,
        member: usize,
        _rng: &mut fastrand::Rng,
    ) {
        if key == FOUND {
            if row == 0
                && let Some(at) = game.room_of(member)
            {
                game.tokens.entry(at).or_default().push(SPENT.to_owned());
                self.hidden = self.hidden.saturating_sub(1);
                game.grant(member, PACK);
                game.moves_left = 0;
            }
        } else if key == LEAP {
            if row == 0 {
                game.escape(member);
            }
        } else if key.starts_with(FIRST) {
            self.contest = Some((member, total));
        } else if let Some(rest) = key.strip_prefix(SECOND) {
            let grabber = rest
                .split(':')
                .next()
                .and_then(|part| part.parse::<usize>().ok());
            if let (Some((who, theirs)), Some(grabber)) = (self.contest.take(), grabber)
                && who == grabber
                && theirs > total
                && game.take_item(member, PACK)
            {
                game.grant(grabber, PACK);
                game.note_card("The Parachute changes hands");
            }
        }
    }

    fn check_win(&mut self, game: &Game) -> Option<Outcome> {
        if !self.begun {
            return None;
        }
        let out = game.escaped();
        let spent = out.len() >= game.party.len() / 2;
        (!out.is_empty() && (spent || game.heroes().is_empty())).then(|| {
            let names: Vec<String> = out.iter().map(|&each| game.name_of(each)).collect();
            heroes_win(&format!("{} got out", names.join(" and ")))
        })
    }
}
