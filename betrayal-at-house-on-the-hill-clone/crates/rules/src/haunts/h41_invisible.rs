//! Haunt 41, Invisible Traitor. The screen hides the traitor's figure.

use data::{Area, CardKind, DamageKind, Stat};
use house::Pos;

use crate::game::{Foe, Game, HauntOption, HauntScript};
use crate::haunt::Role;

const UNSEEN: &str = "invisible";
const SNEAK: &str = "sneak:";
const PILFER: &str = "pilfer:";
const GROPE: &str = "grope";
const ARMED: &str = "grope:";
const FIRE: &str = "fire:";
const SKULL: &str = "track_skull";
const BOARD: &str = "track_board";
const NEVER_MIND: &str = "Never mind";

#[derive(Default)]
pub(super) struct Invisible {
    /// Those a sneak attack has hit this turn, and where.
    hit: Vec<(usize, (Area, Pos))>,
}

impl Invisible {
    fn beside(game: &Game, member: usize) -> Vec<usize> {
        game.heroes()
            .into_iter()
            .filter(|&hero| game.room_of(hero) == game.room_of(member))
            .collect()
    }

    /// The living traitor, if they are in this room.
    fn lurking(game: &Game, at: Option<(Area, Pos)>) -> Option<usize> {
        game.traitor()
            .filter(|&traitor| !game.party[traitor].dead && game.room_of(traitor) == at)
    }

    /// What a hero can do to find the traitor or strike at them.
    fn hunting(game: &Game, member: usize) -> Vec<HauntOption> {
        let mut actions = Vec::new();
        if !game.has_moved() {
            if game.held(member, "skull_card") > 0 && !game.acted(SKULL) {
                actions.push(HauntOption::new(SKULL, "Ask the Skull (Sanity 4+)"));
            }
            if game.held(member, "spirit_board_card") > 0 && !game.acted(BOARD) {
                actions.push(HauntOption::new(
                    BOARD,
                    "Ask the Spirit Board (Knowledge 4+)",
                ));
            }
        }
        if game.attacked {
            return actions;
        }
        actions.push(HauntOption::new(GROPE, "Grope for the traitor (Might)"));
        for item in game.ready_weapons(member) {
            let serial = item.serial();
            actions.push(HauntOption::new(
                format!("{ARMED}{serial}"),
                format!("Grope with the {}", item.name),
            ));
            if item.weapon.as_ref().is_some_and(|weapon| weapon.ranged) {
                actions.push(HauntOption::new(
                    format!("{FIRE}{serial}"),
                    format!("Fire the {} into a room", item.name),
                ));
            }
        }
        actions
    }

    fn track(game: &mut Game, id: &str, member: usize, rng: &mut fastrand::Rng) {
        let stat = if id == SKULL {
            Stat::Sanity
        } else {
            Stat::Knowledge
        };
        if game.trait_roll(member, stat, 0, rng) < 4 {
            game.notice("Nothing answers");
            return;
        }
        let Some(traitor) = game.traitor() else {
            return;
        };
        if id == SKULL {
            if let Some((area, _)) = game.room_of(traitor) {
                let floor = match area {
                    Area::Basement => "in the basement",
                    Area::GroundFloor => "on the ground floor",
                    Area::SecondFloor => "on the second floor",
                };
                game.notice(format!("The traitor is {floor}"));
            }
        } else {
            let symbol = match game.room_cards.get(&game.room_id_of(traitor)) {
                Some(Some(CardKind::Event)) => "a room with an event symbol",
                Some(Some(CardKind::Item)) => "a room with an item symbol",
                Some(Some(CardKind::Omen)) => "a room with an omen symbol",
                _ => "a room with no symbol",
            };
            game.notice(format!("The traitor is in {symbol}"));
        }
    }

    fn sneak(&mut self, game: &mut Game, victim: usize, rng: &mut fastrand::Rng) {
        let began = game.rt.as_ref().map_or(0, |rt| rt.heroes_at_start);
        let harm = game.dice_roll(u32::try_from(began.div_ceil(2)).unwrap_or(1), rng);
        game.damage(victim, DamageKind::Physical, harm);
        if let Some(at) = game.room_of(victim) {
            self.hit.push((victim, at));
        }
    }
}

impl HauntScript for Invisible {
    fn setup(&mut self, game: &mut Game, _rng: &mut fastrand::Rng) {
        if let Some(traitor) = game.traitor() {
            game.add_state(traitor, UNSEEN);
        }
    }

    /// The unseen are never offered as a target: heroes go for them by the actions below,
    /// which name the trait. The unseen are offered targets only with a weapon in hand,
    /// their bare hands being for sneak attacks.
    fn may_attack(
        &self,
        game: &Game,
        attacker: Foe,
        defender: Foe,
        stat: Option<Stat>,
        _weapon: Option<&str>,
    ) -> bool {
        let unseen = |each| game.has_state(each, UNSEEN);
        match (attacker, defender) {
            (_, Foe::Explorer(other)) if unseen(other) => stat.is_some(),
            (Foe::Explorer(member), Foe::Explorer(_)) if unseen(member) => {
                stat.is_some() || !game.ready_weapons(member).is_empty()
            }
            _ => true,
        }
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        let mut actions = Vec::new();
        if game.role(member) == Role::Hero {
            return Self::hunting(game, member);
        }
        for hero in Self::beside(game, member) {
            let name = game.name_of(hero);
            if !game.attacked {
                actions.push(HauntOption::new(
                    format!("{SNEAK}{hero}"),
                    format!("Sneak attack {name}"),
                ));
            }
            let pilfered = (0..game.party.len()).any(|each| game.acted(&format!("{PILFER}{each}")));
            if !pilfered && !game.party[hero].inventory.items().is_empty() {
                actions.push(HauntOption::new(
                    format!("{PILFER}{hero}"),
                    format!("Steal from {name} (Speed 4+)"),
                ));
            }
        }
        actions
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, rng: &mut fastrand::Rng) {
        if let Some(victim) = id.strip_prefix(SNEAK).and_then(|s| s.parse::<usize>().ok()) {
            game.attacked = true;
            self.sneak(game, victim, rng);
        } else if let Some(victim) = id
            .strip_prefix(PILFER)
            .and_then(|s| s.parse::<usize>().ok())
        {
            let rolled = game.trait_roll(member, Stat::Speed, 0, rng);
            if rolled >= 4 {
                let item = game.party[victim]
                    .inventory
                    .items()
                    .iter()
                    .find(|item| item.stealable)
                    .map(|item| item.id.clone());
                if let Some(item) = item
                    && game.take_item(victim, &item)
                {
                    game.grant(member, &item);
                }
            } else if rolled == 0 {
                game.notice(format!("A hand fumbles at {}", game.name_of(victim)));
            }
        } else if id == SKULL || id == BOARD {
            Self::track(game, id, member, rng);
        } else if let Some(serial) = id.strip_prefix(FIRE).and_then(|s| s.parse::<u32>().ok()) {
            if let Some(here) = game.room_of(member) {
                game.ask_room(
                    member,
                    id,
                    "Fire into which room?",
                    game.sight_rooms(here),
                    vec![NEVER_MIND.to_owned()],
                );
                tracing::debug!(serial, "a shot is being aimed");
            }
        } else if id == GROPE || id.starts_with(ARMED) {
            let weapon = id.strip_prefix(ARMED).and_then(|s| s.parse::<u32>().ok());
            match Self::lurking(game, game.room_of(member)) {
                Some(traitor) => game.strike_unoffered(Foe::Explorer(traitor), weapon, rng),
                None => game.strike_nothing(weapon),
            }
        }
    }

    fn picked(
        &mut self,
        game: &mut Game,
        key: &str,
        at: (Area, Pos),
        member: usize,
        rng: &mut fastrand::Rng,
    ) {
        let Some(serial) = key.strip_prefix(FIRE).and_then(|s| s.parse::<u32>().ok()) else {
            return;
        };
        if member != game.active {
            return;
        }
        match Self::lurking(game, Some(at)) {
            Some(traitor) => game.strike_unoffered(Foe::Explorer(traitor), Some(serial), rng),
            None => game.strike_nothing(Some(serial)),
        }
    }

    /// Survivors may work out where the blow came from.
    fn turn_end(&mut self, game: &mut Game, member: usize, _role: Role, rng: &mut fastrand::Rng) {
        if game.traitor() != Some(member) {
            return;
        }
        for (hero, at) in std::mem::take(&mut self.hit) {
            if game.party[hero].dead {
                continue;
            }
            match game.trait_roll(hero, Stat::Knowledge, 0, rng) {
                3 | 4 => {
                    let room = game.room_title(at.0, at.1);
                    if game.room_of(member) == Some(at) {
                        game.notice(format!("The traitor is still in the {room}"));
                    } else if let Some(way) = game.way_to(at, member) {
                        let next = game.room_title(way.0, way.1);
                        game.notice(format!("The traitor left the {room} toward the {next}"));
                    }
                }
                5.. => {
                    if let Some((area, pos)) = game.room_of(member) {
                        let room = game.room_name(area, pos);
                        game.notice(format!("The traitor is in the {}", room.replace('_', " ")));
                    }
                }
                _ => {}
            }
        }
    }
}
