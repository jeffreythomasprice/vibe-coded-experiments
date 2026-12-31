//! Haunt 42, Comes the Hero. The woken Statue is a monster, so that the traitor fights it
//! as they would any other, though its token is what is seen. Only the traitor carries the
//! body.

use data::{Area, Stat};

use super::{Room, heroes_win, traitor_wins};
use crate::game::{
    DefeatResult, FightReport, Foe, Game, HauntOption, HauntScript, Hit, Outcome, RollCard,
    RollDice,
};
use crate::haunt::Role;

const GATE: &str = "hero_gate";
const REACH: &str = "hero_reach";
const STATUE: &str = "statue_token";
const REMAINS: &str = "remains";
const GATES: [&str; 3] = ["catacombs", "chasm", "pentagram_chamber"];
const OPEN_SANITY: &str = "gate_sanity";
const OPEN_MIND: &str = "gate_knowledge";
const GIVE: &str = "give_statue:";
const MOVE_SANITY: &str = "move_statue_sanity";
const MOVE_MIND: &str = "move_statue_knowledge";
const MONSTER: &str = "statue";
const WALK: &str = "walk_statue";
/// What wakes it, and the trait it then wears down.
const OFFERINGS: [(&str, &str, Stat); 4] = [
    ("holy_symbol", "Judge", Stat::Speed),
    ("axe", "Warrior", Stat::Might),
    ("crystal_ball", "Seer", Stat::Sanity),
    ("book", "Wizard", Stat::Knowledge),
];

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Hero {
    statue: Option<Room>,
    /// The hero the traitor's weapon has just caught: if they die of it, their body is
    /// the sacrifice.
    struck: Option<usize>,
    begun: bool,
}

impl Hero {
    fn awake(game: &Game) -> Option<(&'static str, &'static str, Stat)> {
        usize::try_from(game.counter("form") - 1)
            .ok()
            .and_then(|place| OFFERINGS.get(place).copied())
    }

    fn move_statue(&mut self, game: &mut Game, to: Room) {
        for tokens in game.tokens.values_mut() {
            tokens.retain(|token| token != STATUE);
        }
        game.tokens.entry(to).or_default().push(STATUE.to_owned());
        self.statue = Some(to);
        for token in game.living_monsters(MONSTER) {
            game.move_monster(token, to);
        }
    }
}

impl HauntScript for Hero {
    fn setup(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        let room = game.haunt.as_ref().map(|haunt| haunt.room.clone());
        if let Some(at) = room.and_then(|room| game.house.find(&room)) {
            self.move_statue(game, at);
        }
        if let Some(traitor) = game.traitor() {
            for stat in Stat::ALL {
                game.party[traitor].stats.get_mut(stat).heal();
            }
            game.add_state(traitor, "undefeatable");
            let armed = game.party[traitor]
                .inventory
                .items()
                .iter()
                .any(|item| item.weapon.is_some());
            if !armed {
                let taken = [
                    "revolver",
                    "axe",
                    "blood_dagger",
                    "sacrificial_dagger",
                    "spear",
                ]
                .iter()
                .any(|weapon| game.take_card(traitor, weapon, rng));
                if !taken {
                    tracing::debug!("no weapon is left for the traitor");
                }
            }
        }
        self.begun = true;
    }

    fn may_attack(
        &self,
        game: &Game,
        attacker: Foe,
        defender: Foe,
        _stat: Option<Stat>,
        _weapon: Option<&str>,
    ) -> bool {
        let traitor = game.traitor().map(Foe::Explorer);
        // Only the traitor goes for the Statue.
        let statue = matches!(defender, Foe::Monster(token)
            if game.living_monsters(MONSTER).contains(&token));
        traitor != Some(defender) && (!statue || traitor == Some(attacker))
    }

    /// A beaten Statue is not stunned, but wears nothing down at its next chance.
    fn fought(&mut self, game: &mut Game, fight: &FightReport, _rng: &mut fastrand::Rng) -> bool {
        let traitor = game.traitor().map(Foe::Explorer);
        if Some(fight.attacker) != traitor || fight.winner != fight.attacker {
            return false;
        }
        match fight.loser {
            Foe::Explorer(victim) => {
                self.struck = fight.weapon.as_ref().map(|_| victim);
                false
            }
            Foe::Monster(token) if game.living_monsters(MONSTER).contains(&token) => {
                game.set_counter("dazed", 1);
                true
            }
            Foe::Monster(_) => false,
        }
    }

    /// Nothing else touches the Statue.
    fn defeat_result(&mut self, game: &Game, hit: &Hit) -> Option<DefeatResult> {
        game.living_monsters(MONSTER)
            .contains(&hit.token)
            .then_some(DefeatResult::NoEffect)
    }

    fn may_take(&self, game: &Game, member: usize, item: &str) -> bool {
        item != REMAINS || game.role(member) != Role::Hero
    }

    fn on_death(&mut self, game: &mut Game, member: usize) {
        if self.begun
            && self.struck == Some(member)
            && game.role(member) == Role::Hero
            && let Some(at) = game.room_of(member)
        {
            game.drop_at(at, REMAINS);
        }
    }

    /// The woken Statue wears the traitor down.
    fn turn_start(
        &mut self,
        game: &mut Game,
        member: usize,
        _role: Role,
        _rng: &mut fastrand::Rng,
    ) {
        self.struck = None;
        if game.traitor() != Some(member) {
            return;
        }
        let Some((_, _, stat)) = Self::awake(game) else {
            return;
        };
        if game.counter("dazed") > 0 {
            game.set_counter("dazed", 0);
        } else if game.room_of(member) == self.statue {
            game.party[member].stats.get_mut(stat).force(-1);
            game.bury();
        }
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        let mut actions = Vec::new();
        let here = game.room_of(member);
        if game.role(member) != Role::Hero {
            let body = game.held(member, REMAINS) > 0;
            if body
                && GATES.contains(&game.room_id_of(member).as_str())
                && !game.acted(OPEN_SANITY)
                && !game.acted(OPEN_MIND)
            {
                actions.push(HauntOption::new(OPEN_SANITY, "Open the gate (Sanity 4+)"));
                actions.push(HauntOption::new(OPEN_MIND, "Open the gate (Knowledge 4+)"));
            }
        } else if here == self.statue {
            if Self::awake(game).is_none() {
                for (item, form, _) in OFFERINGS {
                    if game.held(member, item) > 0 {
                        actions.push(HauntOption::new(
                            format!("{GIVE}{item}"),
                            format!("Give the Statue the {} ({form})", item.replace('_', " ")),
                        ));
                    }
                }
            } else if !game.acted(MOVE_SANITY) && !game.acted(MOVE_MIND) {
                actions.push(HauntOption::new(MOVE_SANITY, "Will the Statue (Sanity)"));
                actions.push(HauntOption::new(MOVE_MIND, "Will the Statue (Knowledge)"));
            }
        }
        actions
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, _rng: &mut fastrand::Rng) {
        match id {
            OPEN_SANITY | OPEN_MIND => {
                let stat = if id == OPEN_SANITY {
                    Stat::Sanity
                } else {
                    Stat::Knowledge
                };
                game.roll_card(
                    RollCard::new(GATE, member, "Open the gate", RollDice::Trait(stat, 0))
                        .text(format!("{} 4+ opens the gate to Hell.", stat.name()))
                        .pass(4, "The gate to Hell opens", "The gate holds"),
                );
            }
            MOVE_SANITY | MOVE_MIND => {
                let stat = if id == MOVE_SANITY {
                    Stat::Sanity
                } else {
                    Stat::Knowledge
                };
                game.roll_card(
                    RollCard::new(REACH, member, "Will the Statue", RollDice::Trait(stat, 0))
                        .text(format!(
                            "The Statue can be moved to a room that many rooms away, as far as the {} roll."
                            , stat.name()
                        ))
                        .total(),
                );
            }
            _ => {
                if let Some(item) = id.strip_prefix(GIVE)
                    && let Some(place) = OFFERINGS.iter().position(|each| each.0 == item)
                    && game.take_item(member, item)
                {
                    game.set_counter("form", i64::try_from(place).unwrap_or(0) + 1);
                    game.notice(format!("The Statue wakes as the {}", OFFERINGS[place].1));
                    if let Some((area, pos)) = self.statue {
                        game.spawn_haunt_monster(MONSTER, area, pos, 1);
                    }
                }
            }
        }
    }

    fn rolled(
        &mut self,
        game: &mut Game,
        key: &str,
        row: usize,
        reach: u32,
        member: usize,
        _rng: &mut fastrand::Rng,
    ) {
        if key == GATE {
            if row == 0 {
                game.finish(traitor_wins("the gate to Hell is open"));
            }
        } else if key == REACH {
            let Some(from) = self.statue else {
                return;
            };
            let rooms: Vec<(Area, house::Pos)> = game
                .open_rooms()
                .into_iter()
                .map(|room| (room.1, room.2))
                .filter(|&room| {
                    room != from
                        && game
                            .rooms_between(from, room)
                            .is_some_and(|distance| distance <= reach)
                })
                .collect();
            if !rooms.is_empty() {
                game.ask_room(member, WALK, "Where does the Statue go?", rooms, Vec::new());
            }
        }
    }

    fn picked(
        &mut self,
        game: &mut Game,
        key: &str,
        at: Room,
        _member: usize,
        _rng: &mut fastrand::Rng,
    ) {
        if key == WALK {
            self.move_statue(game, at);
        }
    }

    fn check_win(&mut self, game: &Game) -> Option<Outcome> {
        game.traitor()
            .filter(|&traitor| self.begun && game.party[traitor].dead)
            .map(|_| heroes_win("the Undefeatable is defeated"))
    }
}
