//! Attacks between explorers and monsters, stunning, and the monsters' turn.

use cards::Item;
use data::{Area, DamageKind, Effect, RollKind, Stat};
use house::Pos;

use super::script::{AttackInfo, FightReport};
use super::{Event, Game, Origin, Source};
use crate::combat::{self, Attack, Fighter, Side};
use crate::monsters::{Kind, Monster};
use crate::movement::{self, Camp, Present};
use crate::piles::Act;
use crate::roll::{self, Pool};

/// A monster on the board.
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct MonsterToken {
    pub monster: Monster,
    pub kind: Kind,
    pub at: (Area, Pos),
    /// What it carries, when its kind can. These are not in an inventory, so they give it
    /// no bonuses and no abilities.
    pub carried: Vec<Item>,
    /// The character it is the double of, to be drawn as they are.
    pub twin_of: Option<String>,
    /// The figure that walks about the room it is in; made on the first tick.
    pub mob: Option<mobs::Mob>,
}

/// Who or what is attacked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Foe {
    Explorer(usize),
    /// A monster, by its token number.
    Monster(u32),
}

/// One answer to the attack prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub enum Choice {
    Foe(Foe),
    /// A weapon by its serial, or none.
    Weapon(Option<u32>),
    Stat(Stat),
    /// Deal the damage.
    Damage,
    /// Take this item instead of dealing the damage.
    Steal(u32),
    /// The Dog's errand: the room to run to.
    ErrandRoom(Area, Pos),
    /// The Dog's errand: carry this held item (by serial) to the room and leave it there.
    ErrandLeave(u32),
    /// The Dog's errand: bring back this place of the pile there.
    ErrandFetch(usize),
    /// The Dog's errand: come back with nothing.
    ErrandNothing,
    /// Take this place of what a monster carries instead of dealing the damage.
    TakeFromMonster(usize),
    /// The side of a barrier room to land on.
    Part(crate::movement::Part),
    /// Rearranging a floor: the room to move.
    RearrangeRoom(Area, Pos),
    /// Rearranging a floor: where it goes, and turned this many quarters.
    RearrangeTo(Area, Pos, u8),
    /// A stack effect: this place of the options.
    StackPick(usize),
    /// A stack effect: the next page of options.
    StackMore,
    /// A roll aid to use on the attacker's roll: its item's serial and its place.
    Aid(u32, usize),
    /// Keep the roll as it is.
    AidDone,
    /// The number called for a roll aid: the item, the aid and the number.
    AidNumber(u32, usize, u32),
    /// An answer to a haunt's question.
    Haunt(usize),
    /// Roll the dice of the fight or strike that waits for them.
    Roll,
    Cancel,
}

/// A fight whose dice are thrown, while the attacker decides whether to use a roll aid.
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub(crate) struct Fight {
    foe: Foe,
    stat: Stat,
    weapon_id: Option<String>,
    attack: Attack,
    attack_roll: roll::Roll,
    defence_roll: roll::Roll,
    /// Whether it is the defender's turn to use their roll aids.
    defending: bool,
    /// Set for a contest a haunt asks for: no damage comes of it, the script is told.
    contest: Option<Contest>,
}

/// A contest of rolls that a haunt script waits on, with roll aids for whoever holds them.
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub(crate) struct Contest {
    key: String,
    args: Vec<u32>,
    /// Who may use roll aids on each side: monsters and the game's own have none.
    sides: [Option<usize>; 2],
    names: [String; 2],
}

/// What waits for the Roll button: the dice of a fight are never thrown unseen.
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub(crate) enum Due {
    /// An attack by the active character, or a contest a haunt asks for.
    Fight {
        foe: Foe,
        stat: Stat,
        /// The stat the defending side rolls: another in a contest.
        defend_stat: Stat,
        weapon_id: Option<String>,
        attack: Attack,
        attacker_total: i32,
        defender_total: i32,
        /// Faces already rolled on a card that are the attacker's.
        prerolled: Option<Vec<u8>>,
        contest: Option<Contest>,
    },
    /// A monster's strike at an explorer.
    Strike {
        token: u32,
        victim: usize,
        stat: Stat,
        attack: Attack,
        attacker_total: i32,
        defender_total: i32,
    },
}

/// Dice that wait for a player to press Roll: how many each side throws, and whose player
/// presses it.
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub(crate) struct DueRoll {
    pub roller: usize,
    pub attack_dice: u32,
    pub defence_dice: u32,
    what: Due,
}

/// One side of a [`Game::start_contest`].
pub struct ContestSide {
    pub member: Option<usize>,
    pub name: String,
    pub stat: Stat,
    pub pool: Pool,
}

/// An attack by the active character being made, a question at a time.
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct Attacking {
    pub prompt: String,
    pub choices: Vec<Choice>,
    pub labels: Vec<String>,
    pub(super) foe: Option<Foe>,
    pub(super) weapon: Option<u32>,
    /// What a won fight comes to, while a steal is being chosen.
    pub(super) won: Option<(Foe, DamageKind, u32)>,
    /// The room the Dog has run to, while its errand is being chosen.
    pub(super) errand: Option<(Area, Pos)>,
    /// The stack being looked into.
    pub(super) stack: Option<super::stacks::StackJob>,
    /// The room being moved, while a floor is rearranged.
    pub(super) moving: Option<(Area, Pos)>,
}

impl Attacking {
    /// A prompt with nothing asked yet.
    pub(super) fn blank() -> Self {
        Self {
            prompt: String::new(),
            choices: Vec::new(),
            labels: Vec::new(),
            foe: None,
            weapon: None,
            won: None,
            errand: None,
            stack: None,
            moving: None,
        }
    }

    /// Takes away the way out of the prompt: the attack has to be made.
    pub fn forced(&mut self) {
        while let Some(place) = self.choices.iter().position(|each| *each == Choice::Cancel) {
            self.choices.remove(place);
            self.labels.remove(place);
        }
    }

    pub(super) fn ask(&mut self, prompt: &str, options: Vec<(Choice, String)>) {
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

    pub(super) fn monster(&self, token: u32) -> Option<&MonsterToken> {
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
            carried: Vec::new(),
            twin_of: None,
            mob: None,
        });
        self.emit(Event::MonstersChanged);
        token
    }

    /// Those the active character could attack: those in their room, and with a distance
    /// weapon those in line of sight.
    pub fn foes(&self) -> Vec<Foe> {
        let Some(here) = self.room_of(self.active) else {
            return Vec::new();
        };
        let rooms = if self.has_ranged_weapon(self.active) {
            self.sight_rooms(here)
        } else {
            vec![here]
        };
        let explorers = (0..self.party.len())
            .filter(|&other| other != self.active && !self.party[other].dead)
            .filter(|&other| self.room_of(other).is_some_and(|at| rooms.contains(&at)))
            .filter(|&other| self.can_interact(self.active, other))
            .map(Foe::Explorer)
            .filter(|&foe| self.attack_allowed(Foe::Explorer(self.active), foe, None, None));
        let monsters = self
            .monsters
            .iter()
            .filter(|each| !each.monster.dead && rooms.contains(&each.at))
            .filter(|each| each.kind.attackable)
            .map(|each| Foe::Monster(each.monster.token))
            .filter(|&foe| self.attack_allowed(Foe::Explorer(self.active), foe, None, None));
        explorers.chain(monsters).collect()
    }

    /// The room and those in line of sight of it.
    pub fn sight_rooms(&self, here: (Area, Pos)) -> Vec<(Area, Pos)> {
        let blocks = |pos: Pos| {
            self.tokens
                .get(&(here.0, pos))
                .is_some_and(|tokens| tokens.iter().any(|id| self.blocks_sight(id)))
        };
        let mut rooms = vec![here];
        if let Some(board) = self.house.board(here.0) {
            rooms.extend(
                board
                    .line_of_sight(here.1, blocks)
                    .into_iter()
                    .map(|pos| (here.0, pos)),
            );
        }
        rooms
    }

    /// The weapons the member can still attack with this turn.
    pub fn ready_weapons(&self, member: usize) -> Vec<&Item> {
        if self.effects_of(member).no_items {
            return Vec::new();
        }
        self.party.get(member).map_or_else(Vec::new, |member| {
            member
                .inventory
                .weapons()
                .filter(|item| self.ledger.allows(Act::Use, &[item.serial()]).is_ok())
                .collect()
        })
    }

    /// The trait the active character attacks with, using the weapon of this serial or bare
    /// hands, and the dice the weapon adds.
    pub fn strike_with(&self, weapon: Option<u32>) -> (Stat, i32) {
        weapon
            .and_then(|serial| self.party.get(self.active)?.inventory.get(serial))
            .and_then(|item| item.weapon.as_ref())
            .map_or((Stat::Might, 0), |weapon| {
                (weapon.stat, i32::try_from(weapon.extra_dice).unwrap_or(0))
            })
    }

    /// The active character attacks a foe the usual menu does not offer, such as one
    /// they cannot see, with the weapon of this serial or bare hands.
    pub fn strike_unoffered(&mut self, foe: Foe, weapon: Option<u32>, rng: &mut fastrand::Rng) {
        let (stat, _) = self.strike_with(weapon);
        self.make_attack(foe, stat, weapon, false, rng);
    }

    /// As [`Self::strike_unoffered`], once the card the roll was made on is put away, with
    /// that roll's dice as the attacker's.
    pub fn strike_after_roll(&mut self, foe: Foe, weapon: Option<u32>) {
        let (stat, _) = self.strike_with(weapon);
        let faces = self
            .card
            .as_ref()
            .and_then(|card| card.resolution.rolled())
            .map(|rolled| rolled.faces.clone())
            .unwrap_or_default();
        self.strike_due = Some((foe, stat, weapon, faces));
    }

    /// The active character uses a weapon to attack: it is the item's one thing to do
    /// this turn, and it may cost something. Gives the dice it adds.
    pub fn spend_weapon(&mut self, serial: u32) -> i32 {
        let member = self.active;
        let item = self
            .party
            .get(member)
            .and_then(|member| member.inventory.get(serial));
        let Some((name, weapon)) =
            item.and_then(|item| Some((item.name.clone(), item.weapon.clone()?)))
        else {
            return 0;
        };
        self.ledger.record(Act::Use, &[serial]);
        if !weapon.cost.is_empty() {
            let face = cards::combat_face(&name, "Using it costs you.", weapon.cost);
            self.queue.push_front(Source::Face {
                face: Box::new(face),
                member,
                origin: Origin::Other,
            });
        }
        i32::try_from(weapon.extra_dice).unwrap_or(0)
    }

    /// The turn's attack is spent on a place where nobody was.
    pub fn strike_nothing(&mut self, weapon: Option<u32>) {
        self.attacked = true;
        if let Some(serial) = weapon {
            self.ledger.record(Act::Use, &[serial]);
        }
        self.notice("There is nothing there");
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
            && !self.effects_of(self.active).no_attack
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
        let mut attacking = Attacking::blank();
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
        if self.fight.is_none()
            && self.due.is_none()
            && self.asking.is_none()
            && self
                .attacking
                .as_ref()
                .is_some_and(|each| each.won.is_none())
        {
            self.attacking = None;
        }
    }

    /// The stats the foe can be attacked with: the ones it has, as far as the haunt allows.
    fn defence_stats(&self, foe: Foe) -> Vec<Stat> {
        let mut stats = match foe {
            Foe::Explorer(_) => Stat::ALL.to_vec(),
            Foe::Monster(token) => self.monster(token).map_or_else(Vec::new, |each| {
                let mut has = each.kind.has();
                if !each.kind.attacked_with.is_empty() {
                    has.retain(|stat| each.kind.attacked_with.contains(stat));
                }
                has
            }),
        };
        stats
            .retain(|&stat| self.attack_allowed(Foe::Explorer(self.active), foe, Some(stat), None));
        stats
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
            Choice::Haunt(option) => self.answer_ask(option, rng),
            Choice::Foe(foe) => {
                next.foe = Some(foe);
                let here = self.room_of(self.active);
                let near = match foe {
                    Foe::Explorer(index) => self.room_of(index) == here,
                    Foe::Monster(token) => self.monster(token).map(|each| each.at) == here,
                };
                let mut options = vec![(Choice::Weapon(None), "No weapon".to_owned())];
                let empty_handed = self.effects_of(self.active).no_items;
                if let Some(member) = self.party.get(self.active).filter(|_| !empty_handed) {
                    for item in member.inventory.weapons() {
                        if self.ledger.allows(Act::Use, &[item.serial()]).is_err() {
                            continue;
                        }
                        let ranged = item.weapon.as_ref().is_some_and(|weapon| weapon.ranged);
                        // Only a distance weapon reaches another room.
                        if near || ranged {
                            options.push((Choice::Weapon(Some(item.serial())), item.name.clone()));
                        }
                    }
                }
                // The unseen strike openly only with something in hand.
                let hidden = matches!(foe, Foe::Explorer(_)) && self.effects_of(self.active).unseen;
                if !near || (hidden && options.len() > 1) {
                    options.remove(0);
                }
                let held = |serial| {
                    let member = self.party.get(self.active)?;
                    Some(member.inventory.get(serial)?.id.clone())
                };
                options.retain(|&(choice, _)| match choice {
                    Choice::Weapon(serial) => {
                        self.haunt_weapon_allowed(foe, serial.and_then(held).as_deref())
                    }
                    _ => true,
                });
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
                let mut stats = next
                    .foe
                    .map(|foe| self.defence_stats(foe))
                    .unwrap_or_default();
                // A weapon makes its own kind of attack.
                let with = weapon
                    .and_then(|serial| self.party.get(self.active)?.inventory.get(serial))
                    .and_then(|item| item.weapon.as_ref())
                    .map(|weapon| weapon.stat);
                if let Some(with) = with {
                    stats.retain(|&stat| stat == with);
                }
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
                self.make_attack(foe, stat, weapon, false, rng);
            }
            Choice::Damage => {
                if let Some((foe, kind, margin)) = next.won {
                    self.attacking = None;
                    self.hurt(foe, kind, margin);
                    self.advance(rng);
                }
            }
            Choice::ErrandRoom(..)
            | Choice::ErrandLeave(_)
            | Choice::ErrandFetch(_)
            | Choice::ErrandNothing => self.errand_choose(next, choice),
            Choice::Roll => self.roll_due(rng),
            Choice::Part(part) => self.choose_part(part, rng),
            Choice::Aid(..) | Choice::AidNumber(..) | Choice::AidDone => {
                self.aid_choose(choice, rng);
            }
            Choice::RearrangeRoom(..) | Choice::RearrangeTo(..) => {
                self.rearrange_choose(next, choice, rng);
            }
            Choice::StackPick(_) | Choice::StackMore => self.stack_choose(next, choice, rng),
            Choice::TakeFromMonster(place) => {
                if let Some((Foe::Monster(token), _, _)) = next.won {
                    self.attacking = None;
                    self.take_from_monster(token, place);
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
    ///
    /// A weapon that makes a check of its own first has it made, and the attack goes on
    /// once that is done (`weapon_done`).
    pub(super) fn make_attack(
        &mut self,
        foe: Foe,
        stat: Stat,
        weapon: Option<u32>,
        weapon_done: bool,
        rng: &mut fastrand::Rng,
    ) {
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
        let weapon_id = weapon_item.as_ref().map(|item| item.id.as_str());
        if !self.attack_allowed(Foe::Explorer(attacker), foe, Some(stat), weapon_id) {
            self.notice("That attack cannot be made");
            return;
        }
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
            self.emit(Event::Notice(refused.to_string()));
            return;
        }
        let checks_first = weapon_item
            .as_ref()
            .and_then(|item| item.weapon.as_ref())
            .is_some_and(|each| each.roll_first);
        if let (true, false, Some(serial)) = (checks_first, weapon_done, weapon) {
            self.pending_attack = Some((foe, stat, weapon));
            self.open_item(serial, true, rng);
            return;
        }
        if free {
            if let Some(rt) = &mut self.rt {
                rt.free_attack = None;
            }
        } else {
            self.attacked = true;
        }
        if let Some(item) = &weapon_item {
            self.spend_weapon(item.serial());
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
        let attacker_name = self.foe_name(Foe::Explorer(attacker));
        let foe_name = self.foe_name(foe);
        let prompt = format!(
            "{attacker_name} attacks {foe_name} with {}: {} dice against {}",
            stat.name(),
            attack_pool.dice(),
            defence_pool.dice()
        );
        let prerolled = self.prerolled.take();
        self.await_roll(
            DueRoll {
                roller: attacker,
                attack_dice: attack_pool.dice(),
                defence_dice: defence_pool.dice(),
                what: Due::Fight {
                    foe,
                    stat,
                    defend_stat: stat,
                    weapon_id,
                    attack,
                    attacker_total: mods.attacker_total,
                    defender_total: mods.defender_total,
                    prerolled,
                    contest: None,
                },
            },
            &prompt,
        );
    }

    /// Puts dice to a player to roll: the prompt has one button, and nothing else goes on
    /// until it is pressed.
    fn await_roll(&mut self, due: DueRoll, prompt: &str) {
        let mut asking = Attacking::blank();
        asking.ask(prompt, vec![(Choice::Roll, "Roll".to_owned())]);
        self.attacking = Some(asking);
        self.due = Some(due);
    }

    /// Whose player rolls the dice that wait for it, if any do.
    pub fn due_roller(&self) -> Option<usize> {
        self.due.as_ref().map(|due| due.roller)
    }

    /// How many dice each side of the roll that waits will throw.
    pub fn due_dice(&self) -> Option<(u32, u32)> {
        self.due
            .as_ref()
            .map(|due| (due.attack_dice, due.defence_dice))
    }

    /// The dice that waited are thrown, both sides at once.
    pub(super) fn roll_due(&mut self, rng: &mut fastrand::Rng) {
        let Some(due) = self.due.take() else {
            return;
        };
        self.attacking = None;
        let (attack_pool, defence_pool) = (Pool::new(due.attack_dice), Pool::new(due.defence_dice));
        match due.what {
            Due::Fight {
                foe,
                stat,
                defend_stat,
                weapon_id,
                attack,
                attacker_total,
                defender_total,
                prerolled,
                contest,
            } => {
                let mut attack_roll = match prerolled {
                    Some(faces) => {
                        roll::Roll::from_faces(roll::Kind::Attack(stat), faces, attack_pool, rng)
                    }
                    None => self.throw(roll::Kind::Attack(stat), attack_pool, rng),
                };
                let mut defence_roll =
                    self.throw(roll::Kind::Defend(defend_stat), defence_pool, rng);
                attack_roll.add(attacker_total);
                defence_roll.add(defender_total);
                let fight = Fight {
                    foe,
                    stat,
                    weapon_id,
                    attack,
                    attack_roll,
                    defence_roll,
                    defending: false,
                    contest,
                };
                self.offer_aids(fight, rng);
            }
            Due::Strike {
                token,
                victim,
                stat,
                attack,
                attacker_total,
                defender_total,
            } => {
                let mut attacker_roll = self.throw(roll::Kind::Attack(stat), attack_pool, rng);
                let mut defence_roll = self.throw(roll::Kind::Defend(stat), defence_pool, rng);
                attacker_roll.add(attacker_total);
                defence_roll.add(defender_total);
                self.strike_rolled(token, victim, attack, attacker_roll, defence_roll, rng);
                self.advance(rng);
            }
        }
    }

    /// One side of a contest for a hero: their trait's dice and what adds to them.
    pub fn hero_side(&self, member: usize, stat: Stat) -> ContestSide {
        ContestSide {
            member: Some(member),
            name: self.foe_name(Foe::Explorer(member)),
            stat,
            pool: self.explorer_pool(member, stat, 0, RollKind::Trait),
        }
    }

    /// One side of a contest for something that rolls this many dice and has no aids.
    pub fn dice_side(&self, name: &str, stat: Stat, dice: u32) -> ContestSide {
        ContestSide {
            member: None,
            name: name.to_owned(),
            stat,
            pool: Pool::new(dice),
        }
    }

    /// Both sides roll; whoever holds roll aids may use them, the first side and then the
    /// second. The script hears of the totals by [`super::HauntScript::contested`], with
    /// `key` and `args` as given.
    pub fn start_contest(
        &mut self,
        key: &str,
        args: Vec<u32>,
        first: ContestSide,
        second: ContestSide,
        _rng: &mut fastrand::Rng,
    ) {
        let roller = first
            .member
            .or(second.member)
            .filter(|&member| self.party.get(member).is_some_and(|each| !each.dead))
            .unwrap_or_else(|| self.villain_roller());
        let prompt = format!(
            "{} and {} roll: {} dice against {}",
            first.name,
            second.name,
            first.pool.dice(),
            second.pool.dice()
        );
        let due = DueRoll {
            roller,
            attack_dice: first.pool.dice(),
            defence_dice: second.pool.dice(),
            what: Due::Fight {
                foe: Foe::Explorer(first.member.unwrap_or(self.active)),
                stat: first.stat,
                defend_stat: second.stat,
                weapon_id: None,
                attack: Attack {
                    stat: first.stat,
                    distance: false,
                },
                attacker_total: 0,
                defender_total: 0,
                prerolled: None,
                contest: Some(Contest {
                    key: key.to_owned(),
                    args,
                    sides: [first.member, second.member],
                    names: [first.name, second.name],
                }),
            },
        };
        self.await_roll(due, &prompt);
    }

    /// The roll aids the attacker could use on their roll in the fight.
    fn combat_aids(&self, attacker: usize) -> Vec<cards::AidOffer> {
        let Some(member) = self.party.get(attacker) else {
            return Vec::new();
        };
        let kinds = [RollKind::Combat];
        let mut offers = member.inventory.aids(&kinds, true);
        offers.extend(member.inventory.aids(&kinds, false));
        offers.retain(|offer| {
            matches!(
                offer.aid,
                data::RollAid::AddToResult { .. }
                    | data::RollAid::Reroll { .. }
                    | data::RollAid::CallNumber { .. }
            )
        });
        offers
    }

    /// Whose roll aids are being asked about.
    fn aiding(&self, fight: &Fight) -> Option<usize> {
        if let Some(contest) = &fight.contest {
            return contest.sides[usize::from(fight.defending)];
        }
        match (fight.defending, fight.foe) {
            (false, _) => Some(self.active),
            (true, Foe::Explorer(defender)) => Some(defender),
            (true, Foe::Monster(_)) => None,
        }
    }

    /// Asks the attacker, and then the defender, whether to use a roll aid on their roll,
    /// or goes on to the result when there is none to use.
    fn offer_aids(&mut self, mut fight: Fight, rng: &mut fastrand::Rng) {
        // The dice are shown as they are thrown, and again when an aid changes them.
        let (attacker_name, defender_name) = match &fight.contest {
            Some(contest) => (contest.names[0].clone(), contest.names[1].clone()),
            None => (
                self.foe_name(Foe::Explorer(self.active)),
                self.foe_name(fight.foe),
            ),
        };
        self.emit(Event::Fought {
            attacker: fight.attack_roll.faces().to_vec(),
            defender: fight.defence_roll.faces().to_vec(),
            attacker_name,
            defender_name,
        });
        let mut offers = self
            .aiding(&fight)
            .map_or_else(Vec::new, |member| self.combat_aids(member));
        if offers.is_empty() && !fight.defending {
            fight.defending = true;
            offers = self
                .aiding(&fight)
                .map_or_else(Vec::new, |member| self.combat_aids(member));
        }
        let Some(member) = self.aiding(&fight).filter(|_| !offers.is_empty()) else {
            self.finish_fight(fight, rng);
            return;
        };
        let mut options: Vec<(Choice, String)> = offers
            .iter()
            .map(|offer| {
                (
                    Choice::Aid(offer.serial, offer.index),
                    format!("{}: {}", offer.name, offer.label()),
                )
            })
            .collect();
        options.push((Choice::AidDone, "Keep the roll".to_owned()));
        let (mine, theirs) = if fight.defending {
            (&fight.defence_roll, &fight.attack_roll)
        } else {
            (&fight.attack_roll, &fight.defence_roll)
        };
        let mut asking = Attacking::blank();
        asking.ask(
            &format!(
                "{}, you rolled {} against {}",
                self.name_of(member),
                mine.total(),
                theirs.total()
            ),
            options,
        );
        self.attacking = Some(asking);
        self.fight = Some(fight);
    }

    /// Takes the answer to the roll aid question.
    pub(super) fn aid_choose(&mut self, choice: Choice, rng: &mut fastrand::Rng) {
        let Some(mut fight) = self.fight.take() else {
            return;
        };
        self.attacking = None;
        let (serial, index, called) = match choice {
            Choice::Aid(serial, index) => (serial, index, None),
            Choice::AidNumber(serial, index, number) => (serial, index, Some(number)),
            _ if !fight.defending => {
                fight.defending = true;
                self.offer_aids(fight, rng);
                return;
            }
            _ => {
                self.finish_fight(fight, rng);
                return;
            }
        };
        let Some(member) = self.aiding(&fight) else {
            self.finish_fight(fight, rng);
            return;
        };
        let aid = self.party.get(member).and_then(|member| {
            member
                .inventory
                .get(serial)
                .and_then(|item| item.roll_aids.get(index).cloned())
        });
        if matches!(aid, Some(data::RollAid::CallNumber { .. })) && called.is_none() {
            let mut asking = Attacking::blank();
            asking.ask(
                "Call a number",
                (0..=cards::dice::MAX_DICE)
                    .map(|number| (Choice::AidNumber(serial, index, number), number.to_string()))
                    .collect(),
            );
            self.attacking = Some(asking);
            self.fight = Some(fight);
            return;
        }
        let roll = if fight.defending {
            &mut fight.defence_roll
        } else {
            &mut fight.attack_roll
        };
        match aid {
            Some(data::RollAid::AddToResult { amount, .. }) => roll.add(amount as i32),
            Some(data::RollAid::CallNumber { .. }) => roll.call(called.unwrap_or(0)),
            Some(data::RollAid::Reroll { dice, .. }) => {
                let faces = roll.faces().to_vec();
                let places: Vec<usize> = match dice {
                    data::RollAidDice::One => faces
                        .iter()
                        .enumerate()
                        .min_by_key(|&(_, &face)| face)
                        .map(|(place, _)| place)
                        .into_iter()
                        .collect(),
                    data::RollAidDice::Any => faces
                        .iter()
                        .enumerate()
                        .filter(|&(_, &face)| face == 0)
                        .map(|(place, _)| place)
                        .collect(),
                };
                roll.reroll(&places, rng);
            }
            _ => {}
        }
        if let Some(member) = self.party.get_mut(member)
            && member.inventory.use_aid(serial, index)
        {
            member.inventory.remove(serial, &mut member.stats);
        }
        self.offer_aids(fight, rng);
    }

    /// The result of a fight whose rolls are settled.
    fn finish_fight(&mut self, fight: Fight, rng: &mut fastrand::Rng) {
        if let Some(contest) = &fight.contest {
            let (first, second) = (fight.attack_roll.total(), fight.defence_roll.total());
            self.emit(Event::Notice(format!(
                "{}: {first} against {}: {second}",
                contest.names[0], contest.names[1]
            )));
            self.with_scripts(|script, game| {
                script.contested(game, &contest.key, &contest.args, first, second, rng);
            });
            self.check_outcome();
            self.advance(rng);
            return;
        }
        let Fight {
            foe,
            stat,
            weapon_id,
            attack,
            attack_roll,
            defence_roll,
            defending: _,
            contest: _,
        } = fight;
        let attacker = self.active;
        let outcome = combat::resolve(
            Fighter::EXPLORER,
            self.fighter_of(foe),
            attack,
            attack_roll.total(),
            defence_roll.total(),
        );
        let attacker_name = self.foe_name(Foe::Explorer(attacker));
        let foe_name = self.foe_name(foe);
        self.emit(Event::Notice(format!(
            "{attacker_name} attacks {foe_name} with {}: {} against {}",
            stat.name(),
            attack_roll.total(),
            defence_roll.total()
        )));
        let winner = outcome
            .stunned
            .or(outcome.hurt.map(|hurt| hurt.0))
            .map(|loser| match loser {
                Side::Defender => (Foe::Explorer(attacker), foe),
                Side::Attacker => (foe, Foe::Explorer(attacker)),
            });
        self.haunt_settled(Foe::Explorer(attacker), foe, winner.map(|each| each.0), rng);
        if let Some((winner, loser)) = winner {
            let report = FightReport {
                attacker: Foe::Explorer(attacker),
                defender: foe,
                stat,
                weapon: weapon_id.clone(),
                winner,
                loser,
                margin: outcome.margin,
            };
            if self.haunt_fought(&report, rng) {
                self.bury();
                self.advance(rng);
                return;
            }
        }
        if let Some(side) = outcome.stunned {
            if side == Side::Defender
                && let Foe::Monster(token) = foe
            {
                self.defeat_monster(token, Some(stat), weapon_id, outcome.margin);
            }
            self.advance(rng);
            return;
        }
        match outcome.hurt {
            Some((Side::Defender, margin)) => {
                // A physical blow of 2 or more may take an item instead.
                let items: Vec<(Choice, String)> = match foe {
                    Foe::Explorer(index) => self
                        .stealable_items(index)
                        .into_iter()
                        .map(|(serial, name)| (Choice::Steal(serial), format!("Take {name}")))
                        .collect(),
                    Foe::Monster(token) => self
                        .monster(token)
                        .map(|each| {
                            each.carried
                                .iter()
                                .enumerate()
                                .filter(|(_, item)| item.stealable)
                                .map(|(place, item)| {
                                    (
                                        Choice::TakeFromMonster(place),
                                        format!("Take {}", item.name),
                                    )
                                })
                                .collect()
                        })
                        .unwrap_or_default(),
                };
                if outcome.may_steal && !items.is_empty() {
                    let mut options = vec![(Choice::Damage, format!("Deal {margin} damage"))];
                    options.extend(items);
                    let mut prompt = Attacking {
                        prompt: String::new(),
                        choices: Vec::new(),
                        labels: Vec::new(),
                        foe: Some(foe),
                        weapon: None,
                        won: Some((foe, outcome.kind, margin)),
                        errand: None,
                        stack: None,
                        moving: None,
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
                self.emit(Event::Notice("A tie: nobody is hurt".to_owned()));
            }
        }
        self.advance(rng);
    }

    /// Takes an item a monster carries for the active character.
    pub(super) fn take_from_monster(&mut self, token: u32, place: usize) {
        let Some(each) = self
            .monsters
            .iter_mut()
            .find(|each| each.monster.token == token)
        else {
            return;
        };
        if each.carried.get(place).is_none_or(|item| !item.stealable) {
            return;
        }
        let item = each.carried.remove(place);
        let name = item.name.clone();
        if let Some(member) = self.party.get_mut(self.active) {
            member.inventory.add(item, &mut member.stats);
        }
        self.emit(Event::Notice(format!("Took the {name}")));
        self.emit(Event::MonstersChanged);
        self.refresh_reach();
    }

    /// A monster that can carry things picks up the pile in its room, if there is one.
    pub(super) fn monster_picks_up(&mut self, index: usize) {
        let each = &self.monsters[index];
        if !each.kind.carries_items
            || each.monster.dead
            || each.monster.stunned
            || !self.haunt_monster_takes(each.monster.token)
        {
            return;
        }
        let at = each.at;
        let count = self.floors.pile(&at).len();
        if count == 0 {
            return;
        }
        let places: Vec<usize> = (0..count).collect();
        let taken = self.floors.pick_up(&at, &places);
        let name = self.foe_name(Foe::Monster(self.monsters[index].monster.token));
        self.emit(Event::Notice(format!(
            "{name} picks up {} item{}",
            taken.len(),
            if taken.len() == 1 { "" } else { "s" }
        )));
        self.monsters[index].carried.extend(taken);
        self.emit(Event::MonstersChanged);
    }

    /// The items of an explorer that can be stolen, by serial.
    pub(super) fn stealable_items(&self, index: usize) -> Vec<(u32, String)> {
        let keeper = self
            .party
            .get(index)
            .filter(|member| !member.guard.keeps_items);
        keeper.map_or_else(Vec::new, |member| {
            member
                .inventory
                .items()
                .iter()
                .filter(|item| item.stealable && self.haunt_may_take(self.active, &item.id))
                .map(|item| (item.serial(), item.name.clone()))
                .collect()
        })
    }

    /// Takes an item from another explorer for the active character.
    pub(super) fn steal(&mut self, victim: usize, serial: u32) {
        let thief = self.active;
        let Some(member) = self.party.get_mut(victim) else {
            return;
        };
        let Some(item) = member.inventory.steal(serial, &mut member.stats) else {
            return;
        };
        let name = item.name.clone();
        let penalty = item.steal_penalty.clone();
        if let Some(thief_member) = self.party.get_mut(thief) {
            thief_member.inventory.add(item, &mut thief_member.stats);
        }
        self.emit(Event::Notice(format!("Took the {name}")));
        // Some items hurt the one they are taken from.
        if !penalty.is_empty() {
            let face = cards::combat_face(&name, "It was taken from you.", penalty);
            self.queue.push_front(Source::Face {
                face: Box::new(face),
                member: victim,
                origin: Origin::Other,
            });
        }
        self.bury();
    }

    /// Damages the foe: an explorer takes it as a card that asks how it is split; a
    /// monster is stunned instead.
    pub(crate) fn hurt(&mut self, foe: Foe, kind: DamageKind, amount: u32) {
        match foe {
            Foe::Explorer(index) => {
                let amount = self.haunt_reduce_attack(index, kind, amount);
                if amount == 0 {
                    return;
                }
                let mut face = cards::combat_face(
                    "Attack",
                    &format!("{amount} points of {kind:?} damage."),
                    vec![Effect::Damage {
                        amount: Some(amount),
                        dice: None,
                        kind,
                    }],
                );
                face.spares = self.haunt_spares(index);
                self.queue.push_front(Source::Face {
                    face: Box::new(face),
                    member: index,
                    origin: Origin::Other,
                });
            }
            // Whatever hurts a monster goes through what its kind does when beaten.
            Foe::Monster(token) => self.defeat_monster(token, None, None, amount),
        }
    }

    /// An anonymous or scripted attack by a monster, with its stat.
    pub(super) fn monster_attacks(&mut self, token: u32, victim: usize, _rng: &mut fastrand::Rng) {
        let Some(each) = self.monster(token).cloned() else {
            return;
        };
        // The traitor leaves the choice to the monster: the trait its victim is weakest in,
        // among those it may attack with.
        let allowed = |stat: &Stat| {
            each.kind.attacks_with.is_empty() || each.kind.attacks_with.contains(stat)
        };
        let choice = each.kind.stats.iter().filter(|(stat, _)| allowed(stat));
        let Some(&(stat, strength)) = choice.min_by_key(|&&(stat, _)| {
            self.party
                .get(victim)
                .and_then(|member| member.stats.get(stat).value())
                .unwrap_or(u32::MAX)
        }) else {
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
        let defence = self.explorer_pool(victim, stat, 0, RollKind::Combat);
        let attack_dice = Pool::new(strength).with(mods.attacker_dice).dice();
        let defence_dice = combat::defence_pool(defence.base)
            .with(defence.change)
            .with(mods.defender_dice)
            .dice();
        let name = self.foe_name(Foe::Monster(token));
        let victim_name = self.foe_name(Foe::Explorer(victim));
        let roller = self
            .monster_player(token)
            .unwrap_or_else(|| self.villain_roller());
        let prompt = format!(
            "{name} attacks {victim_name} with {}: {attack_dice} dice against {defence_dice}",
            stat.name()
        );
        self.await_roll(
            DueRoll {
                roller,
                attack_dice,
                defence_dice,
                what: Due::Strike {
                    token,
                    victim,
                    stat,
                    attack,
                    attacker_total: mods.attacker_total,
                    defender_total: mods.defender_total,
                },
            },
            &prompt,
        );
    }

    /// A monster's strike has been rolled for: who wins, and what comes of it.
    fn strike_rolled(
        &mut self,
        token: u32,
        victim: usize,
        attack: Attack,
        attacker_roll: roll::Roll,
        defence_roll: roll::Roll,
        rng: &mut fastrand::Rng,
    ) {
        let stat = attack.stat;
        self.emit(Event::Fought {
            attacker: attacker_roll.faces().to_vec(),
            defender: defence_roll.faces().to_vec(),
            attacker_name: self.foe_name(Foe::Monster(token)),
            defender_name: self.foe_name(Foe::Explorer(victim)),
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
        self.emit(Event::Notice(format!(
            "{name} attacks {victim_name} with {}: {} against {}",
            stat.name(),
            attacker_roll.total(),
            defence_roll.total()
        )));
        // A monster that loses is not hurt but stunned, and that is a fight lost too.
        let lost = outcome
            .stunned
            .map(|side| (side, outcome.margin))
            .or(outcome.hurt);
        let winner = lost.map(|(side, _)| match side {
            Side::Defender => Foe::Monster(token),
            Side::Attacker => Foe::Explorer(victim),
        });
        self.haunt_settled(Foe::Monster(token), Foe::Explorer(victim), winner, rng);
        if let Some((side, margin)) = lost {
            let (monster, explorer) = (Foe::Monster(token), Foe::Explorer(victim));
            let (winner, loser) = match side {
                Side::Defender => (monster, explorer),
                Side::Attacker => (explorer, monster),
            };
            let report = FightReport {
                attacker: monster,
                defender: explorer,
                stat,
                weapon: None,
                winner,
                loser,
                margin,
            };
            if !self.haunt_fought(&report, rng) {
                match side {
                    Side::Defender => self.hurt(explorer, outcome.kind, margin),
                    Side::Attacker => self.defeat_monster(token, Some(stat), None, margin),
                }
            }
        }
    }

    /// Whether the monster may attack this explorer.
    pub(super) fn may_be_attacked_by_monster(&self, token: u32, victim: usize) -> bool {
        self.attack_allowed(Foe::Monster(token), Foe::Explorer(victim), None, None)
    }

    pub(super) fn monster_index(&self, token: u32) -> Option<usize> {
        self.monsters
            .iter()
            .position(|each| each.monster.token == token && !each.monster.dead)
    }

    /// The rooms a monster in `at` can step to: through doors (or walls, if it passes
    /// them), stairs, links between rooms and the chute.
    pub fn rooms_beside(&self, at: (Area, Pos), through_walls: bool) -> Vec<(Area, Pos)> {
        let mut rooms: Vec<(Area, Pos)> = self.house.board(at.0).map_or_else(Vec::new, |board| {
            board
                .adjacent(at.1, !through_walls)
                .into_iter()
                .map(|pos| (at.0, pos))
                .collect()
        });
        let here = self.room_name(at.0, at.1);
        for stair in self.house.links() {
            let other = if stair.from == here {
                Some(&stair.to)
            } else if stair.to == here && !stair.one_way {
                Some(&stair.from)
            } else {
                None
            };
            rooms.extend(other.and_then(|room| self.house.find(room)));
        }
        rooms.extend(self.links.iter().filter_map(|link| link.other(at)));
        // Those that pass through walls pass through what is closed too.
        rooms.retain(|room| through_walls || !self.is_closed(*room));
        rooms
    }

    /// The empty places a door of the room opens onto.
    pub(super) fn monster_openings(&self, (area, pos): (Area, Pos)) -> Vec<Pos> {
        let Some(board) = self.house.board(area) else {
            return Vec::new();
        };
        let Some(room) = board.room(pos) else {
            return Vec::new();
        };
        let open = board.openings();
        let mut places: Vec<Pos> = room
            .tile
            .doors
            .iter()
            .map(|&side| pos.neighbor(side))
            .filter(|place| open.contains(place) && self.haunt_area_open(area))
            .collect();
        places.sort_unstable_by_key(|place| (place.x, place.y));
        places
    }

    /// Draws a room for the monster beside `from` and puts it at `pos`, however it fits.
    /// Nothing is drawn for its symbol. `None` if no room fits, which boards the place up.
    pub(super) fn monster_discovers(
        &mut self,
        from: (Area, Pos),
        pos: Pos,
        rng: &mut fastrand::Rng,
    ) -> Option<(Area, Pos)> {
        let area = from.0;
        let entry = self
            .house
            .board(area)?
            .room(from.1)?
            .tile
            .doors
            .iter()
            .find(|&&side| from.1.neighbor(side) == pos)?
            .opposite();
        let tile = match self.house.draw_for(area, pos, entry, rng) {
            Ok(tile) => tile,
            Err(house::HouseError::NeverFits) => {
                self.house.board_up(area, pos);
                return None;
            }
            Err(error) => {
                tracing::error!(%error, "cannot draw a room for a monster");
                return None;
            }
        };
        let turns = rng.choice(self.house.turns_for(&tile, area, pos, entry))?;
        let placement = house::Placement { area, pos, turns };
        match self.house.place(&self.data, &tile, placement, entry, rng) {
            Ok(changed) => {
                self.made_again(&changed, rng);
                self.add_rules(area, pos);
                self.emit(Event::RoomPlaced { area, pos });
                self.refresh_reach();
                Some((area, pos))
            }
            Err(error) => {
                tracing::warn!(%error, "cannot put a monster's room down");
                None
            }
        }
    }

    /// Ends the monsters' turn.
    pub(super) fn end_monster_turn(&mut self) {
        self.villains.new_round();
        self.emit(Event::MonstersChanged);
        self.bury();
    }

    /// Whether the monsters are against this explorer: the traitor controls them, so
    /// only the others are their opponents.
    fn is_monsters_opponent(&self, index: usize) -> bool {
        !self.party[index].dead && !self.is_traitor(index)
    }

    /// The living opponents of the monsters in a room.
    pub(super) fn victims_in(&self, at: (Area, Pos)) -> Vec<usize> {
        (0..self.party.len())
            .filter(|&index| self.is_monsters_opponent(index) && self.room_of(index) == Some(at))
            .collect()
    }

    /// The room a monster goes to next on its way to the nearest of these rooms: on its
    /// own floor if there is one there, else by the stairs and chutes of the house.
    pub(super) fn monster_step(
        &self,
        at: (Area, Pos),
        targets: &[(Area, Pos)],
        through_walls: bool,
    ) -> Option<(Area, Pos)> {
        if targets.iter().any(|&(area, _)| area == at.0) {
            return self.step_towards_with(at, targets, through_walls);
        }
        let from = self.house.standable_cells(at.0, at.1).next()?;
        let mut best: Option<(u32, (Area, Pos))> = None;
        for &(area, pos) in targets {
            let Some(to) = self.house.standable_cells(area, pos).next() else {
                continue;
            };
            let Some(path) = self.house.path(from, to) else {
                continue;
            };
            let mut next = None;
            let mut rooms = 0;
            let mut here = at;
            for step in path {
                let cell = step.to();
                let room = (cell.area, cell.pos);
                if room != here {
                    rooms += 1;
                    next.get_or_insert(room);
                    here = room;
                }
            }
            if let Some(next) = next
                && best.is_none_or(|(fewest, _)| rooms < fewest)
            {
                best = Some((rooms, next));
            }
        }
        best.map(|(_, room)| room)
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
    pub(super) fn explorer_rooms(&self) -> Vec<(Area, Pos)> {
        (0..self.party.len())
            .filter(|&index| self.is_monsters_opponent(index))
            .filter_map(|index| self.room_of(index))
            .collect()
    }

    /// How many extra rooms of movement leaving the room costs the active character: one
    /// for each opponent in it once the haunt has begun.
    pub fn leaving_surcharge(&self, at: (Area, Pos)) -> u32 {
        if !self.haunt_started() {
            return 0;
        }
        if self.effects_of(self.active).unslowed {
            return self.haunt_surcharge(self.active, at);
        }
        let mover = if self.is_traitor(self.active) {
            Camp::Villain
        } else {
            Camp::Hero
        };
        let mut others: Vec<Present> = (0..self.party.len())
            .filter(|&index| index != self.active && !self.party[index].dead)
            .filter(|&index| self.room_of(index) == Some(at))
            // Slowing someone would give away where the unseen are.
            .filter(|&index| !self.effects_of(index).unseen)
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
        movement::slowed_by(mover, true, &others) + self.haunt_surcharge(self.active, at)
    }
}
