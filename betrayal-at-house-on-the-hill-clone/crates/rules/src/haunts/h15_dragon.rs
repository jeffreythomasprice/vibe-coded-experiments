//! Haunt 15, Here There Be Dragons.

use data::{DamageKind, Stat};

use super::{Room, heroes_win};
use crate::game::{
    AttackInfo, AttackMods, DefeatResult, Foe, Game, HauntOption, HauntScript, Hit, Outcome,
    RollCard, RollDice,
};
use crate::haunt::Role;

/// The heroes' gear, and the two rooms each may lie in.
const GEAR: [(&str, [&str; 2]); 2] = [
    ("shield", ["chasm", "crypt"]),
    ("antique_armor", ["catacombs", "underground_lake"]),
];

const ARMOR: &str = "antique_armor";
const GEAR_KEY: &str = "put_gear:";
const ARMORED: &str = "armored";
/// The question put to someone burning: `burn:<damage left>`.
const BURN: &str = "burn:";
const DODGE: &str = "breath_dodge:";
const FLAMES: &str = "breath_flames:";
const DON: &str = "don_armor";
const DOFF: &str = "doff_armor";
const PASS: &str = "pass_armor:";

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Dragon {
    /// The gear not yet put down.
    waiting: Vec<usize>,
    begun: bool,
}

impl Dragon {
    fn put_down(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        let traitor = game.traitor();
        let mut asks = Vec::new();
        self.waiting.retain(|&gear| {
            let (item, rooms) = GEAR[gear];
            let found = game.found(&rooms);
            match (found.len(), traitor) {
                (0, _) => true,
                // Both rooms are in the house: the traitor says which.
                (2.., Some(traitor)) => {
                    asks.push((traitor, gear, found));
                    false
                }
                _ => {
                    if let Some(at) = rng.choice(found) {
                        game.drop_at(at, item);
                    }
                    false
                }
            }
        });
        for (traitor, gear, rooms) in asks {
            let prompt = format!("Where does the {} lie?", GEAR[gear].0.replace('_', " "));
            game.ask_room(
                traitor,
                &format!("{GEAR_KEY}{gear}"),
                &prompt,
                rooms,
                Vec::new(),
            );
        }
    }

    fn dragon(game: &Game) -> Option<u32> {
        game.living_monsters("dragon").first().copied()
    }

    /// Fire in the Dragon's room and the rooms its doors open on.
    fn breathe(game: &mut Game, at: Room) {
        let near = game.rooms_beside(at, false);
        let shielded: Vec<Room> = (0..game.party.len())
            .filter(|&member| game.held(member, "shield") > 0)
            .filter_map(|member| game.room_of(member))
            .collect();
        for member in 0..game.party.len() {
            let Some(room) = game.room_of(member) else {
                continue;
            };
            if game.party[member].dead
                || shielded.contains(&room)
                || (room != at && !near.contains(&room))
            {
                continue;
            }
            let dice = if room == at { 4 } else { 2 };
            game.roll_card(
                RollCard::new(
                    format!("{DODGE}{member}:{dice}"),
                    member,
                    "Dodge the flames",
                    RollDice::Trait(Stat::Speed, 0),
                )
                .text(format!(
                    "The Dragon breathes fire. A Speed roll of 4+ gets out of the way; less takes {dice} dice of physical damage."
                ))
                .pass(4, "You dodge the flames", "The flames catch you"),
            );
        }
    }

    /// The items the member could throw to the flames.
    fn fodder(game: &Game, member: usize) -> Vec<(String, String)> {
        game.party[member]
            .inventory
            .items()
            .iter()
            .filter(|item| item.droppable && !item.companion && !item.omen)
            .filter(|item| !GEAR.iter().any(|gear| gear.0 == item.id))
            .map(|item| (item.id.clone(), item.name.clone()))
            .collect()
    }

    /// The fire's damage, less 2 for each item they choose to give up.
    fn burn(game: &mut Game, member: usize, damage: u32) {
        let fodder = Self::fodder(game, member);
        if damage == 0 || fodder.is_empty() {
            game.damage(member, DamageKind::Physical, damage);
            return;
        }
        let mut options: Vec<String> = fodder
            .iter()
            .map(|(_, name)| format!("Lose the {name}: 2 less"))
            .collect();
        options.push("Take it".to_owned());
        let prompt = format!("{}: {damage} points of fire", game.name_of(member));
        game.ask(member, &format!("{BURN}{damage}"), &prompt, options);
    }

    /// Whether the member has their whole turn still before them.
    fn fresh(game: &Game) -> bool {
        !game.stepped && !game.attacked
    }
}

impl HauntScript for Dragon {
    fn setup(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        self.begun = true;
        self.waiting = vec![0, 1];
        self.put_down(game, rng);
    }

    fn picked(
        &mut self,
        game: &mut Game,
        key: &str,
        at: Room,
        _member: usize,
        _rng: &mut fastrand::Rng,
    ) {
        if let Some(gear) = key
            .strip_prefix(GEAR_KEY)
            .and_then(|gear| gear.parse::<usize>().ok())
            && let Some(&(item, _)) = GEAR.get(gear)
        {
            game.drop_at(at, item);
        }
    }

    fn on_room_discovered(
        &mut self,
        game: &mut Game,
        _area: data::Area,
        _pos: house::Pos,
        rng: &mut fastrand::Rng,
    ) {
        self.put_down(game, rng);
    }

    fn monster_turn(&mut self, game: &mut Game, token: u32, _rng: &mut fastrand::Rng) {
        if let Some(at) = game.monster_room(token) {
            Self::breathe(game, at);
        }
    }

    fn may_attack(
        &self,
        game: &Game,
        attacker: Foe,
        defender: Foe,
        stat: Option<Stat>,
        _weapon: Option<&str>,
    ) -> bool {
        match (attacker, defender) {
            (Foe::Explorer(hero), Foe::Monster(_)) if stat == Some(Stat::Sanity) => {
                game.held(hero, "ring") > 0
            }
            _ => true,
        }
    }

    fn attack_modifiers(&mut self, game: &Game, attack: &AttackInfo) -> AttackMods {
        let mut mods = AttackMods::default();
        if attack.stat == Stat::Might {
            match (attack.attacker, attack.defender) {
                (Foe::Explorer(hero), Foe::Monster(_)) if game.held(hero, "spear") > 0 => {
                    mods.attacker_total = 4;
                }
                (Foe::Monster(_), Foe::Explorer(hero)) if game.held(hero, "spear") > 0 => {
                    mods.defender_total = 4;
                }
                _ => {}
            }
        }
        mods
    }

    /// Its hide takes two from every wound.
    fn defeat_result(&mut self, _game: &Game, hit: &Hit) -> Option<DefeatResult> {
        if hit.stat == Some(Stat::Speed) {
            return None;
        }
        Some(match hit.margin.saturating_sub(2) {
            0 => DefeatResult::NoEffect,
            wound => DefeatResult::Damage(wound),
        })
    }

    /// The Antique Armor takes 5 from a physical blow, the other Armor's share included.
    fn reduce_attack(&self, game: &Game, victim: usize, kind: DamageKind, amount: u32) -> u32 {
        if kind != DamageKind::Physical || !game.has_state(victim, ARMORED) {
            return amount;
        }
        let other = game.party[victim].inventory.damage_reduction(kind);
        amount.saturating_sub(5_u32.saturating_sub(other))
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        let mut actions = Vec::new();
        if game.held(member, ARMOR) == 0 || !Self::fresh(game) {
            return actions;
        }
        let armored = game.has_state(member, ARMORED);
        if armored {
            actions.push(HauntOption::new(DOFF, "Take off the armor (your turn)"));
        } else if game.held(member, "armor") == 0 {
            actions.push(HauntOption::new(DON, "Put on the armor (your turn)"));
        }
        for other in game.heroes() {
            let near = other != member && game.room_of(other) == game.room_of(member);
            if game.role(member) == Role::Hero && near {
                actions.push(HauntOption::new(
                    format!("{PASS}{other}"),
                    format!("Give {} the armor (your turn)", game.name_of(other)),
                ));
            }
        }
        actions
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, _rng: &mut fastrand::Rng) {
        if id == DON {
            game.add_state(member, ARMORED);
        } else if id == DOFF {
            game.remove_state(member, ARMORED);
        } else if let Some(to) = id.strip_prefix(PASS).and_then(|s| s.parse().ok()) {
            if !game.take_item(member, ARMOR) {
                return;
            }
            game.remove_state(member, ARMORED);
            game.grant(to, ARMOR);
        } else {
            return;
        }
        // It takes the whole turn.
        game.moves_left = 0;
        game.attacked = true;
        game.end_turn_soon();
    }

    fn rolled(
        &mut self,
        game: &mut Game,
        key: &str,
        row: usize,
        total: u32,
        _member: usize,
        _rng: &mut fastrand::Rng,
    ) {
        if let Some(rest) = key.strip_prefix(DODGE) {
            if row == 0 {
                return;
            }
            let mut parts = rest.split(':');
            let member = parts.next().and_then(|part| part.parse::<usize>().ok());
            let dice = parts.next().and_then(|part| part.parse::<u32>().ok());
            if let (Some(member), Some(dice)) = (member, dice) {
                let roller = game.villain_roller();
                game.roll_card(
                    RollCard::new(
                        format!("{FLAMES}{member}"),
                        roller,
                        "Burned by the flames",
                        RollDice::Fixed(dice),
                    )
                    .text(format!(
                        "{} takes the total as physical damage.",
                        game.name_of(member)
                    ))
                    .total(),
                );
            }
        } else if let Some(member) = key
            .strip_prefix(FLAMES)
            .and_then(|part| part.parse::<usize>().ok())
        {
            Self::burn(game, member, total);
        }
    }

    fn chose(
        &mut self,
        game: &mut Game,
        key: &str,
        option: usize,
        member: usize,
        _rng: &mut fastrand::Rng,
    ) {
        let Some(damage) = key.strip_prefix(BURN).and_then(|s| s.parse::<u32>().ok()) else {
            return;
        };
        match Self::fodder(game, member).get(option) {
            Some((id, name)) => {
                game.notice(format!("The {name} burns instead"));
                game.take_item(member, id);
                Self::burn(game, member, damage.saturating_sub(2));
            }
            None => game.damage(member, DamageKind::Physical, damage),
        }
    }

    fn check_win(&mut self, game: &Game) -> Option<Outcome> {
        (self.begun && Self::dragon(game).is_none()).then(|| heroes_win("the Dragon is slain"))
    }
}
