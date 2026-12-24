//! Attacks between explorers and monsters, stunning, and the monsters' turn.

use std::collections::HashMap;

use cards::Item;
use data::{Area, DamageKind, Effect, RollKind, Stat};
use house::Pos;

use super::script::AttackInfo;
use super::{Event, Game, Origin, Source};
use crate::combat::{self, Attack, Fighter, Side};
use crate::monsters::{self, Kind, Monster};
use crate::movement::{self, Camp, Present};
use crate::roll::{self, Pool};

/// A monster on the board.
#[derive(Debug, Clone)]
pub struct MonsterToken {
    pub monster: Monster,
    pub kind: Kind,
    pub at: (Area, Pos),
}

/// Who or what is attacked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Foe {
    Explorer(usize),
    /// A monster, by its token number.
    Monster(u32),
}

/// One answer to the attack prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Foe(Foe),
    /// A weapon by its serial, or none.
    Weapon(Option<u32>),
    Stat(Stat),
    /// Deal the damage.
    Damage,
    /// Take this item instead of dealing the damage.
    Steal(u32),
    Cancel,
}

/// An attack by the active character being made, a question at a time.
#[derive(Debug, Clone)]
pub struct Attacking {
    pub prompt: String,
    pub choices: Vec<Choice>,
    pub labels: Vec<String>,
    foe: Option<Foe>,
    weapon: Option<u32>,
    /// What a won fight comes to, while a steal is being chosen.
    won: Option<(Foe, DamageKind, u32)>,
}

impl Attacking {
    /// Takes away the way out of the prompt: the attack has to be made.
    pub fn forced(&mut self) {
        while let Some(place) = self.choices.iter().position(|each| *each == Choice::Cancel) {
            self.choices.remove(place);
            self.labels.remove(place);
        }
    }

    fn ask(&mut self, prompt: &str, options: Vec<(Choice, String)>) {
        self.prompt = prompt.to_owned();
        (self.choices, self.labels) = options.into_iter().unzip();
    }
}

impl Game {
    /// What the foe is called.
    pub fn foe_name(&self, foe: Foe) -> String {
        match foe {
            Foe::Explorer(index) => self
                .party
                .get(index)
                .map_or_else(String::new, |member| member.name.clone()),
            Foe::Monster(token) => self
                .monsters
                .iter()
                .find(|each| each.monster.token == token)
                .map_or_else(String::new, |each| {
                    format!("{} {}", each.kind.name, each.monster.token)
                }),
        }
    }

    fn monster(&self, token: u32) -> Option<&MonsterToken> {
        self.monsters
            .iter()
            .find(|each| each.monster.token == token && !each.monster.dead)
    }

    /// Puts a monster of this kind on the room, and says which token it is.
    pub fn spawn_monster(&mut self, kind: Kind, area: Area, pos: Pos) -> u32 {
        let mut monster = Monster::new(0);
        monster.hp = kind.hp;
        let token = self
            .monsters
            .iter()
            .map(|each| each.monster.token)
            .max()
            .unwrap_or(0)
            + 1;
        monster.token = token;
        self.monsters.push(MonsterToken {
            monster,
            kind,
            at: (area, pos),
        });
        self.events.push(Event::MonstersChanged);
        token
    }

    /// Those the active character could attack: those in their room, and with a distance
    /// weapon those in line of sight.
    pub fn foes(&self) -> Vec<Foe> {
        let Some(here) = self.room_of(self.active) else {
            return Vec::new();
        };
        let mut rooms = vec![here];
        if self.has_ranged_weapon(self.active) {
            let blocks = |pos: Pos| {
                self.tokens
                    .get(&(here.0, pos))
                    .is_some_and(|tokens| tokens.iter().any(|id| self.blocks_sight(id)))
            };
            if let Some(board) = self.house.board(here.0) {
                rooms.extend(
                    board
                        .line_of_sight(here.1, blocks)
                        .into_iter()
                        .map(|pos| (here.0, pos)),
                );
            }
        }
        let explorers = (0..self.party.len())
            .filter(|&other| other != self.active && !self.party[other].dead)
            .filter(|&other| self.room_of(other).is_some_and(|at| rooms.contains(&at)))
            .map(Foe::Explorer);
        let monsters = self
            .monsters
            .iter()
            .filter(|each| !each.monster.dead && rooms.contains(&each.at))
            .map(|each| Foe::Monster(each.monster.token));
        explorers.chain(monsters).collect()
    }

    fn blocks_sight(&self, token: &str) -> bool {
        self.data
            .token(token)
            .is_some_and(|token| token.blocks_sight)
    }

    fn has_ranged_weapon(&self, member: usize) -> bool {
        self.party.get(member).is_some_and(|member| {
            member
                .inventory
                .weapons()
                .any(|item| item.weapon.as_ref().is_some_and(|weapon| weapon.ranged))
        })
    }

    /// Whether the active character can start an attack now.
    pub fn can_attack(&self) -> bool {
        self.haunt_started()
            && (!self.attacked || self.has_free_attack(self.active))
            && self.idle()
            && self.attacking.is_none()
            && !self.everyone_dead()
            && !self.prevented_from_acting(self.active)
            && self
                .party
                .get(self.active)
                .is_some_and(|member| !member.dead)
            && !self.foes().is_empty()
    }

    /// Starts an attack by the active character, asking whom.
    pub fn begin_attack(&mut self) {
        if !self.can_attack() {
            return;
        }
        let mut attacking = Attacking {
            prompt: String::new(),
            choices: Vec::new(),
            labels: Vec::new(),
            foe: None,
            weapon: None,
            won: None,
        };
        let mut options: Vec<(Choice, String)> = self
            .foes()
            .into_iter()
            .map(|foe| (Choice::Foe(foe), self.foe_name(foe)))
            .collect();
        options.push((Choice::Cancel, "Never mind".to_owned()));
        attacking.ask("Attack whom?", options);
        self.attacking = Some(attacking);
    }

    /// Gives up on the attack being made, if it is not yet rolled.
    pub fn cancel_attack(&mut self) {
        if self
            .attacking
            .as_ref()
            .is_some_and(|each| each.won.is_none())
        {
            self.attacking = None;
        }
    }

    /// The stats the foe can be attacked with: the ones it has.
    fn defence_stats(&self, foe: Foe) -> Vec<Stat> {
        match foe {
            Foe::Explorer(_) => Stat::ALL.to_vec(),
            Foe::Monster(token) => self
                .monster(token)
                .map_or_else(Vec::new, |each| each.kind.has()),
        }
    }

    /// Takes the choice at this place in the attack prompt.
    pub fn attack_choose(&mut self, place: usize, rng: &mut fastrand::Rng) {
        let Some(attacking) = self.attacking.clone() else {
            return;
        };
        let Some(&choice) = attacking.choices.get(place) else {
            return;
        };
        let mut next = attacking;
        match choice {
            Choice::Cancel => {
                self.attacking = None;
            }
            Choice::Foe(foe) => {
                next.foe = Some(foe);
                let here = self.room_of(self.active);
                let near = match foe {
                    Foe::Explorer(index) => self.room_of(index) == here,
                    Foe::Monster(token) => self.monster(token).map(|each| each.at) == here,
                };
                let mut options = vec![(Choice::Weapon(None), "No weapon".to_owned())];
                if let Some(member) = self.party.get(self.active) {
                    for item in member.inventory.weapons() {
                        let ranged = item.weapon.as_ref().is_some_and(|weapon| weapon.ranged);
                        // Only a distance weapon reaches another room.
                        if near || ranged {
                            options.push((Choice::Weapon(Some(item.serial())), item.name.clone()));
                        }
                    }
                }
                if !near {
                    options.remove(0);
                }
                if options.len() == 1 {
                    // Nothing to choose between.
                    let only = options[0].0;
                    next.ask("", vec![(only, String::new())]);
                    self.attacking = Some(next);
                    self.attack_choose(0, rng);
                    return;
                }
                options.push((Choice::Cancel, "Never mind".to_owned()));
                next.ask("Attack with which weapon?", options);
                self.attacking = Some(next);
            }
            Choice::Weapon(weapon) => {
                next.weapon = weapon;
                let stats = next
                    .foe
                    .map(|foe| self.defence_stats(foe))
                    .unwrap_or_default();
                if let [only] = stats[..] {
                    next.ask("", vec![(Choice::Stat(only), String::new())]);
                    self.attacking = Some(next);
                    self.attack_choose(0, rng);
                    return;
                }
                let mut options: Vec<(Choice, String)> = stats
                    .into_iter()
                    .map(|stat| (Choice::Stat(stat), stat.name().to_owned()))
                    .collect();
                options.push((Choice::Cancel, "Never mind".to_owned()));
                next.ask("Attack with which trait?", options);
                self.attacking = Some(next);
            }
            Choice::Stat(stat) => {
                let (Some(foe), weapon) = (next.foe, next.weapon) else {
                    return;
                };
                self.attacking = None;
                self.make_attack(foe, stat, weapon, rng);
            }
            Choice::Damage => {
                if let Some((foe, kind, margin)) = next.won {
                    self.attacking = None;
                    self.hurt(foe, kind, margin);
                    self.advance(rng);
                }
            }
            Choice::Steal(serial) => {
                if let Some((Foe::Explorer(victim), _, _)) = next.won {
                    self.attacking = None;
                    self.steal(victim, serial);
                    self.advance(rng);
                }
            }
        }
    }

    /// The dice of an explorer's roll with a stat, with whatever adds to it.
    pub(super) fn explorer_pool(
        &self,
        index: usize,
        stat: Stat,
        weapon_dice: u32,
        kind: RollKind,
    ) -> Pool {
        let Some(member) = self.party.get(index) else {
            return Pool::new(0);
        };
        let value = member.stats.get(stat).value().unwrap_or(0);
        let items = member.inventory.extra_dice(stat, kind);
        let tokens: i32 = self
            .dice_mods_all()
            .get(index)
            .into_iter()
            .flatten()
            .filter(|each| each.kinds.contains(&kind))
            .map(|each| each.dice)
            .sum();
        combat::attack_pool(value, weapon_dice + items).with(tokens)
    }

    fn fighter_of(&self, foe: Foe) -> Fighter {
        match foe {
            Foe::Explorer(_) => Fighter::EXPLORER,
            Foe::Monster(token) => Fighter {
                monster: true,
                stunned: self.monster(token).is_some_and(|each| each.monster.stunned),
            },
        }
    }

    /// The active character attacks the foe. Both roll the stat; the loser takes the
    /// difference, or if the winner may and chooses, loses an item.
    fn make_attack(&mut self, foe: Foe, stat: Stat, weapon: Option<u32>, rng: &mut fastrand::Rng) {
        let attacker = self.active;
        let here = self.room_of(attacker);
        let foe_at = match foe {
            Foe::Explorer(index) => self.room_of(index),
            Foe::Monster(token) => self.monster(token).map(|each| each.at),
        };
        let weapon_item: Option<Item> = weapon.and_then(|serial| {
            self.party
                .get(attacker)
                .and_then(|member| member.inventory.get(serial))
                .cloned()
        });
        let attack = Attack {
            stat,
            distance: here != foe_at,
        };
        let has = self.defence_stats(foe);
        // A free attack is made when the usual one has been.
        let free = self.attacked && self.has_free_attack(attacker);
        let checked = combat::may_attack(
            self.haunt_started(),
            self.attacked && !free,
            Fighter::EXPLORER,
            attack,
            &has,
            here == foe_at,
        );
        if let Err(refused) = checked {
            self.events.push(Event::Notice(refused.to_string()));
            return;
        }
        if free {
            if let Some(rt) = &mut self.rt {
                rt.free_attack = None;
            }
        } else {
            self.attacked = true;
        }
        let weapon_dice = weapon_item
            .as_ref()
            .and_then(|item| item.weapon.as_ref())
            .map_or(0, |weapon| weapon.extra_dice);
        let attack_pool = self.explorer_pool(attacker, stat, weapon_dice, RollKind::Combat);
        let defence_pool = match foe {
            Foe::Explorer(index) => {
                let pool = self.explorer_pool(index, stat, 0, RollKind::Combat);
                combat::defence_pool(pool.base).with(pool.change)
            }
            Foe::Monster(token) => combat::defence_pool(
                self.monster(token)
                    .and_then(|each| each.kind.stat(stat))
                    .unwrap_or(0),
            ),
        };
        let weapon_id = weapon_item.as_ref().map(|item| item.id.clone());
        let mods = self.haunt_attack_mods(&AttackInfo {
            attacker: Foe::Explorer(attacker),
            defender: foe,
            stat,
            weapon: weapon_id.clone(),
        });
        let attack_pool = attack_pool.with(mods.attacker_dice);
        let defence_pool = defence_pool.with(mods.defender_dice);
        let attack_roll = roll::Roll::throw(roll::Kind::Attack(stat), attack_pool, rng);
        let defence_roll = roll::Roll::throw(roll::Kind::Defend(stat), defence_pool, rng);
        self.events.push(Event::Fought {
            attacker: attack_roll.faces().to_vec(),
            defender: defence_roll.faces().to_vec(),
        });
        let outcome = combat::resolve(
            Fighter::EXPLORER,
            self.fighter_of(foe),
            attack,
            attack_roll.total(),
            defence_roll.total(),
        );
        let attacker_name = self.foe_name(Foe::Explorer(attacker));
        let foe_name = self.foe_name(foe);
        self.events.push(Event::Notice(format!(
            "{attacker_name} attacks {foe_name} with {}: {} against {}",
            stat.name(),
            attack_roll.total(),
            defence_roll.total()
        )));
        if let Some(side) = outcome.stunned {
            if side == Side::Defender
                && let Foe::Monster(token) = foe
            {
                self.defeat_monster(token, stat, weapon_id, outcome.margin);
            }
            self.advance(rng);
            return;
        }
        match outcome.hurt {
            Some((Side::Defender, margin)) => {
                // A physical blow of 2 or more may take an item instead.
                let items = match foe {
                    Foe::Explorer(index) => self.stealable_items(index),
                    Foe::Monster(_) => Vec::new(),
                };
                if outcome.may_steal && !items.is_empty() {
                    let mut options = vec![(Choice::Damage, format!("Deal {margin} damage"))];
                    options.extend(
                        items
                            .into_iter()
                            .map(|(serial, name)| (Choice::Steal(serial), format!("Take {name}"))),
                    );
                    let mut prompt = Attacking {
                        prompt: String::new(),
                        choices: Vec::new(),
                        labels: Vec::new(),
                        foe: Some(foe),
                        weapon: None,
                        won: Some((foe, outcome.kind, margin)),
                    };
                    prompt.ask(
                        "You won: deal the damage, or take an item instead?",
                        options,
                    );
                    self.attacking = Some(prompt);
                } else {
                    self.hurt(foe, outcome.kind, margin);
                }
            }
            Some((Side::Attacker, margin)) => {
                self.hurt(Foe::Explorer(attacker), outcome.kind, margin);
            }
            _ => {
                self.events
                    .push(Event::Notice("A tie: nobody is hurt".to_owned()));
            }
        }
        self.advance(rng);
    }

    /// The items of an explorer that can be stolen, by serial.
    fn stealable_items(&self, index: usize) -> Vec<(u32, String)> {
        self.party.get(index).map_or_else(Vec::new, |member| {
            member
                .inventory
                .items()
                .iter()
                .filter(|item| item.tradable && item.stealable)
                .map(|item| (item.serial(), item.name.clone()))
                .collect()
        })
    }

    /// Takes an item from another explorer for the active character.
    fn steal(&mut self, victim: usize, serial: u32) {
        let thief = self.active;
        let Some(member) = self.party.get_mut(victim) else {
            return;
        };
        let Some(item) = member.inventory.steal(serial, &mut member.stats) else {
            return;
        };
        let name = item.name.clone();
        if let Some(thief_member) = self.party.get_mut(thief) {
            thief_member.inventory.add(item, &mut thief_member.stats);
        }
        self.events.push(Event::Notice(format!("Took the {name}")));
        self.bury();
    }

    /// Damages the foe: an explorer takes it as a card that asks how it is split; a
    /// monster is stunned instead.
    pub(super) fn hurt(&mut self, foe: Foe, kind: DamageKind, amount: u32) {
        match foe {
            Foe::Explorer(index) => {
                let face = cards::combat_face(
                    "Attack",
                    &format!("{amount} points of {kind:?} damage."),
                    vec![Effect::Damage {
                        amount: Some(amount),
                        dice: None,
                        kind,
                    }],
                );
                self.queue.push_front(Source::Face {
                    face: Box::new(face),
                    member: index,
                    origin: Origin::Other,
                });
            }
            Foe::Monster(token) => self.stun_monster(token),
        }
    }

    fn stun_monster(&mut self, token: u32) {
        if let Some(each) = self
            .monsters
            .iter_mut()
            .find(|each| each.monster.token == token)
        {
            each.monster.defeat(&each.kind);
            self.events.push(Event::MonstersChanged);
        }
    }

    /// An anonymous or scripted attack by a monster, with its stat.
    fn monster_attacks(&mut self, token: u32, victim: usize, rng: &mut fastrand::Rng) {
        let Some(each) = self.monster(token).cloned() else {
            return;
        };
        let Some(&(stat, strength)) = each.kind.stats.first() else {
            return;
        };
        let attack = Attack {
            stat,
            distance: false,
        };
        let mods = self.haunt_attack_mods(&AttackInfo {
            attacker: Foe::Monster(token),
            defender: Foe::Explorer(victim),
            stat,
            weapon: None,
        });
        let attacker_roll = roll::Roll::throw(
            roll::Kind::Attack(stat),
            Pool::new(strength).with(mods.attacker_dice),
            rng,
        );
        let defence = self.explorer_pool(victim, stat, 0, RollKind::Combat);
        let defence_roll = roll::Roll::throw(
            roll::Kind::Defend(stat),
            combat::defence_pool(defence.base)
                .with(defence.change)
                .with(mods.defender_dice),
            rng,
        );
        self.events.push(Event::Fought {
            attacker: attacker_roll.faces().to_vec(),
            defender: defence_roll.faces().to_vec(),
        });
        let outcome = combat::resolve(
            Fighter {
                monster: true,
                stunned: false,
            },
            Fighter::EXPLORER,
            attack,
            attacker_roll.total(),
            defence_roll.total(),
        );
        let name = self.foe_name(Foe::Monster(token));
        let victim_name = self.foe_name(Foe::Explorer(victim));
        self.events.push(Event::Notice(format!(
            "{name} attacks {victim_name} with {}: {} against {}",
            stat.name(),
            attacker_roll.total(),
            defence_roll.total()
        )));
        if let Some((Side::Defender, margin)) = outcome.hurt {
            self.hurt(Foe::Explorer(victim), outcome.kind, margin);
        }
    }

    /// The monsters' turn: each that is not stunned moves, rolling its Speed once for each
    /// kind, towards the nearest explorer, and makes one attack on someone in its room.
    pub(super) fn monsters_take_turns(&mut self, rng: &mut fastrand::Rng) {
        let mut moves: HashMap<String, u32> = HashMap::new();
        for index in 0..self.monsters.len() {
            let ready = {
                let each = &mut self.monsters[index];
                let ready = each.monster.begin_turn();
                if !ready {
                    each.monster.end_turn();
                }
                ready
            };
            if !ready {
                continue;
            }
            let token = self.monsters[index].monster.token;
            self.haunt_monster_turn(token, rng);
            if self.monsters[index].monster.dead {
                continue;
            }
            let kind = self.monsters[index].kind.clone();
            let speed = kind.stat(Stat::Speed).unwrap_or(0);
            let steps = match kind.fixed_moves {
                Some(steps) => steps,
                None if kind.group_moves => *moves
                    .entry(kind.def.clone().unwrap_or_else(|| kind.name.clone()))
                    .or_insert_with(|| monsters::group_moves(speed, rng)),
                None => monsters::group_moves(speed, rng),
            };
            for _ in 0..steps {
                let at = self.monsters[index].at;
                // Heroes slow a monster leaving a room as it slows them.
                if self.victims_in(at).is_empty()
                    && let Some(to) =
                        self.step_towards_with(at, &self.explorer_rooms(), kind.passes_walls)
                {
                    self.monsters[index].at = to;
                }
            }
            let at = self.monsters[index].at;
            let token = self.monsters[index].monster.token;
            if let Some(&victim) = self.victims_in(at).first() {
                self.monster_attacks(token, victim, rng);
            }
            self.monsters[index].monster.end_turn();
        }
        self.villains.new_round();
        self.events.push(Event::MonstersChanged);
        self.bury();
    }

    /// The living explorers in a room.
    fn victims_in(&self, at: (Area, Pos)) -> Vec<usize> {
        (0..self.party.len())
            .filter(|&index| !self.party[index].dead && self.room_of(index) == Some(at))
            .collect()
    }

    /// The room next to this one, by doors, that is closest to one of these rooms on the
    /// same floor.
    pub(super) fn step_towards(
        &self,
        at: (Area, Pos),
        targets: &[(Area, Pos)],
    ) -> Option<(Area, Pos)> {
        self.step_towards_with(at, targets, false)
    }

    /// As [`Self::step_towards`], for a monster that may go through walls.
    pub(super) fn step_towards_with(
        &self,
        at: (Area, Pos),
        targets: &[(Area, Pos)],
        through_walls: bool,
    ) -> Option<(Area, Pos)> {
        let board = self.house.board(at.0)?;
        let near = |pos: Pos| {
            targets
                .iter()
                .filter(|&&(area, _)| area == at.0)
                .map(|&(_, target)| pos.distance(target))
                .min()
        };
        let here = near(at.1)?;
        board
            .adjacent(at.1, !through_walls)
            .into_iter()
            .filter_map(|pos| near(pos).map(|distance| (pos, distance)))
            .filter(|&(_, distance)| distance < here)
            .min_by_key(|&(_, distance)| distance)
            .map(|(pos, _)| (at.0, pos))
    }

    /// Where the living explorers are.
    fn explorer_rooms(&self) -> Vec<(Area, Pos)> {
        (0..self.party.len())
            .filter(|&index| !self.party[index].dead)
            .filter_map(|index| self.room_of(index))
            .collect()
    }

    /// How many extra rooms of movement leaving the room costs the active character: one
    /// for each opponent in it once the haunt has begun.
    pub fn leaving_surcharge(&self, at: (Area, Pos)) -> u32 {
        if !self.haunt_started() {
            return 0;
        }
        let mover = if self.is_traitor(self.active) {
            Camp::Villain
        } else {
            Camp::Hero
        };
        let mut others: Vec<Present> = (0..self.party.len())
            .filter(|&index| index != self.active && !self.party[index].dead)
            .filter(|&index| self.room_of(index) == Some(at))
            .map(|index| Present {
                camp: if self.is_traitor(index) {
                    Camp::Villain
                } else {
                    Camp::Hero
                },
                stunned: false,
                slows: true,
            })
            .collect();
        others.extend(
            self.monsters
                .iter()
                .filter(|each| each.at == at && !each.monster.dead)
                .map(|each| Present {
                    camp: Camp::Villain,
                    stunned: each.monster.stunned,
                    slows: each.kind.slows,
                }),
        );
        movement::slowed_by(mover, true, &others)
    }
}
