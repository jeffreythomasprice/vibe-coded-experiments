//! Haunt 41, Invisible Traitor. The screen hides the traitor's figure.

use data::{Area, CardKind, DamageKind, Stat};
use house::Pos;

use crate::game::{Foe, Game, HauntOption, HauntScript, RollCard, RollDice};
use crate::haunt::Role;

const UNSEEN: &str = "invisible";
const SNEAK: &str = "sneak:";
const PILFER: &str = "pilfer:";
const GROPE: &str = "grope";
const ARMED: &str = "grope:";
const FIRE: &str = "fire:";
const TRACE: &str = "trace:";
const SKULL: &str = "track_skull";
const BOARD: &str = "track_board";
const NEVER_MIND: &str = "Never mind";

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Invisible {
    /// Those a sneak attack has hit this turn, and where.
    hit: Vec<(usize, (Area, Pos))>,
    /// Those who are rolling to work out where a blow came from, and where it landed.
    tracing: Vec<(usize, (Area, Pos))>,
    /// Where a shot is aimed, between the pick of the room and its roll.
    aim: Option<(Area, Pos)>,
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

    /// The Skull or the Spirit Board is asked: a roll, and then what it says.
    fn ask_oracle(game: &mut Game, id: &str, member: usize) {
        let (stat, title) = if id == SKULL {
            (Stat::Sanity, "Ask the Skull")
        } else {
            (Stat::Knowledge, "Ask the Spirit Board")
        };
        game.roll_card(
            RollCard::new(id, member, title, RollDice::Trait(stat, 0))
                .text("A roll of 4+ makes it tell you about the traitor.")
                .pass(4, "It answers", "Nothing answers"),
        );
    }

    /// The oracle has been rolled for.
    fn answer(game: &mut Game, id: &str, row: usize) {
        if row != 0 {
            game.note_card("Nothing answers");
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
                game.note_card(format!("The traitor is {floor}"));
            }
        } else {
            let symbol = match game.room_cards.get(&game.room_id_of(traitor)) {
                Some(Some(CardKind::Event)) => "a room with an event symbol",
                Some(Some(CardKind::Item)) => "a room with an item symbol",
                Some(Some(CardKind::Omen)) => "a room with an omen symbol",
                _ => "a room with no symbol",
            };
            game.note_card(format!("The traitor is in {symbol}"));
        }
    }

    /// A hero gropes about, with a weapon or bare hands, for something that may not be there.
    fn grope(game: &mut Game, key: String, weapon: Option<u32>, member: usize) {
        let (stat, extra) = game.strike_with(weapon);
        game.roll_card(
            RollCard::new(
                key,
                member,
                "Grope for the traitor",
                RollDice::Trait(stat, extra),
            )
            .text("You strike out at whatever is here. The dice are your attack, if anyone is.")
            .row(0, "You lash out"),
        );
    }

    /// The groping roll is made: they hit someone, or nothing.
    fn groped(game: &mut Game, at: Option<(Area, Pos)>, weapon: Option<u32>) {
        match Self::lurking(game, at) {
            Some(traitor) => game.strike_after_roll(Foe::Explorer(traitor), weapon),
            None => {
                game.strike_nothing(weapon);
                game.note_card("Your hands close on nothing");
            }
        }
    }

    /// The traitor strikes a hero unseen: the damage is rolled on a card.
    fn sneak(game: &mut Game, victim: usize, member: usize) {
        let began = game.rt.as_ref().map_or(0, |rt| rt.heroes_at_start);
        let dice = u32::try_from(began.div_ceil(2)).unwrap_or(1);
        let name = game.name_of(victim);
        game.roll_card(
            RollCard::new(
                format!("{SNEAK}{victim}"),
                member,
                "Sneak attack",
                RollDice::Fixed(dice),
            )
            .text(format!("{name} takes the total as physical damage."))
            .total(),
        );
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

    fn step(&mut self, game: &mut Game, id: &str, member: usize, _rng: &mut fastrand::Rng) {
        if let Some(victim) = id.strip_prefix(SNEAK).and_then(|s| s.parse::<usize>().ok()) {
            game.attacked = true;
            Self::sneak(game, victim, member);
        } else if let Some(victim) = id
            .strip_prefix(PILFER)
            .and_then(|s| s.parse::<usize>().ok())
        {
            let name = game.name_of(victim);
            game.roll_card(
                RollCard::new(
                    id,
                    member,
                    "Steal from a hero",
                    RollDice::Trait(Stat::Speed, 0),
                )
                .text(format!("A roll of 4+ takes something from {name}."))
                .pass(4, "A hand slips into a pack", "Nothing comes of it"),
            );
        } else if id == SKULL || id == BOARD {
            Self::ask_oracle(game, id, member);
        } else if id
            .strip_prefix(FIRE)
            .is_some_and(|s| s.parse::<u32>().is_ok())
        {
            if let Some(here) = game.room_of(member) {
                game.ask_room(
                    member,
                    id,
                    "Fire into which room?",
                    game.sight_rooms(here),
                    vec![NEVER_MIND.to_owned()],
                );
            }
        } else if id == GROPE || id.starts_with(ARMED) {
            let weapon = id.strip_prefix(ARMED).and_then(|s| s.parse::<u32>().ok());
            Self::grope(game, id.to_owned(), weapon, member);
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
        if let Some(victim) = key
            .strip_prefix(SNEAK)
            .and_then(|s| s.parse::<usize>().ok())
        {
            game.damage(victim, DamageKind::Physical, total);
            if let Some(at) = game.room_of(victim) {
                self.hit.push((victim, at));
            }
        } else if let Some(victim) = key
            .strip_prefix(PILFER)
            .and_then(|s| s.parse::<usize>().ok())
        {
            if row == 0 {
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
                    game.note_card(format!("You take {}", item.replace('_', " ")));
                } else {
                    game.note_card("There is nothing to take");
                }
            } else if total == 0 {
                game.note_card(format!("A hand fumbles at {}", game.name_of(victim)));
            }
        } else if key == SKULL || key == BOARD {
            Self::answer(game, key, row);
        } else if key == GROPE || key.starts_with(ARMED) {
            let weapon = key.strip_prefix(ARMED).and_then(|s| s.parse::<u32>().ok());
            Self::groped(game, game.room_of(member), weapon);
        } else if key.starts_with(FIRE) {
            let weapon = key.strip_prefix(FIRE).and_then(|s| s.parse::<u32>().ok());
            Self::groped(game, self.aim.take(), weapon);
        } else if let Some(hero) = key
            .strip_prefix(TRACE)
            .and_then(|s| s.parse::<usize>().ok())
        {
            self.traced(game, hero, row);
        }
    }

    fn picked(
        &mut self,
        game: &mut Game,
        key: &str,
        at: (Area, Pos),
        member: usize,
        _rng: &mut fastrand::Rng,
    ) {
        let Some(serial) = key.strip_prefix(FIRE).and_then(|s| s.parse::<u32>().ok()) else {
            return;
        };
        if member != game.active {
            return;
        }
        self.aim = Some(at);
        Self::grope(game, key.to_owned(), Some(serial), member);
    }

    /// Survivors may work out where the blow came from.
    fn turn_end(&mut self, game: &mut Game, member: usize, _role: Role, _rng: &mut fastrand::Rng) {
        if game.traitor() != Some(member) {
            return;
        }
        for (hero, at) in std::mem::take(&mut self.hit) {
            if game.party[hero].dead {
                continue;
            }
            self.tracing.push((hero, at));
            let room = game.room_title(at.0, at.1);
            game.roll_card(
                RollCard::new(
                    format!("{TRACE}{hero}"),
                    hero,
                    "Where did that come from?",
                    RollDice::Trait(Stat::Knowledge, 0),
                )
                .text(format!("You were struck in the {room}."))
                .row(5, "You know where the traitor is")
                .row(3, "You know which way the traitor went")
                .row(0, "You can tell nothing"),
            );
        }
    }
}

impl Invisible {
    /// A survivor has rolled to work out where the blow came from.
    fn traced(&mut self, game: &mut Game, hero: usize, row: usize) {
        let Some(place) = self.tracing.iter().position(|(each, _)| *each == hero) else {
            return;
        };
        let (_, at) = self.tracing.remove(place);
        let Some(traitor) = game.traitor() else {
            return;
        };
        match row {
            0 => {
                if let Some((area, pos)) = game.room_of(traitor) {
                    let room = game.room_name(area, pos);
                    game.note_card(format!("The traitor is in the {}", room.replace('_', " ")));
                }
            }
            1 => {
                let room = game.room_title(at.0, at.1);
                if game.room_of(traitor) == Some(at) {
                    game.note_card(format!("The traitor is still in the {room}"));
                } else if let Some(way) = game.way_to(at, traitor) {
                    let next = game.room_title(way.0, way.1);
                    game.note_card(format!("The traitor left the {room} toward the {next}"));
                }
            }
            _ => {}
        }
    }
}
