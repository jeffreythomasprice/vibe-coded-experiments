//! Haunt 28, Ring of King Solomon.

use std::collections::{BTreeMap, BTreeSet};

use data::{CardKind, DamageKind, Stat};

use super::{Room, by_distance, heroes_win};
use crate::game::{
    AttackInfo, AttackMods, DefeatResult, FightReport, Foe, Game, HauntOption, HauntScript, Hit,
    MonsterToken,
};
use crate::haunt::Role;
use crate::monsters::{Kind, Mover};

const RING: &str = "ring";
const LORD: &str = "demon_lord";
const PORTAL: &str = "portal";
const MOVE: &str = "demon_move:";
const GOTO: &str = "demon_goto";
const STRIKE: &str = "demon_strike:";
const TRAITOR: &str = "traitor";
const STRIKE_KEY: &str = "demon_strike_roll";

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Solomon {
    /// The Demons the Ring holds.
    bound: BTreeSet<u32>,
    /// Those of them that have moved, or struck, this turn.
    moved: BTreeSet<u32>,
    struck: BTreeSet<u32>,
    /// The one being moved.
    moving: Option<u32>,
    /// The strike being rolled for: the Demon, its mark and the trait.
    striking: Option<(u32, Foe, Stat)>,
}

impl Solomon {
    fn is_lord(game: &Game, token: u32) -> bool {
        game.living_monsters(LORD).contains(&token)
    }

    /// The hero with the Ring, if a hero has it.
    fn bearer(game: &Game) -> Option<usize> {
        game.holder_of(RING)
            .filter(|&member| game.role(member) == Role::Hero)
    }

    fn is_demon(kind: &Kind) -> bool {
        kind.def
            .as_deref()
            .is_some_and(|def| def.starts_with("demon_"))
    }

    fn open_portal(game: &mut Game, (area, pos): Room) {
        game.spawn_haunt_monster(LORD, area, pos, 1);
        for number in 1..=game.heroes().len().min(4) {
            game.spawn_haunt_monster(&format!("demon_{number}"), area, pos, 1);
        }
    }

    fn bind(&mut self, game: &mut Game, token: u32, bound: bool) {
        if let Some(each) = game.monsters.iter_mut().find(|e| e.monster.token == token) {
            each.kind.attacks = !bound;
            each.kind.slows = !bound;
            each.kind.mover = if bound { Mover::Nobody } else { Mover::Game };
        }
        if bound {
            self.bound.insert(token);
        } else {
            self.bound.remove(&token);
        }
    }

    fn demon(game: &Game, token: u32) -> Option<&MonsterToken> {
        game.monsters
            .iter()
            .find(|each| each.monster.token == token && !each.monster.dead)
    }

    /// The bound Demons that can still be given something to do.
    fn servants(&self, game: &Game) -> Vec<u32> {
        self.bound
            .iter()
            .copied()
            .filter(|&token| Self::demon(game, token).is_some_and(|each| !each.monster.stunned))
            .collect()
    }

    /// What a bound Demon can set upon in its room: unbound Demons and the traitor.
    fn marks(&self, game: &Game, token: u32) -> Vec<Foe> {
        let Some(at) = game.monster_room(token) else {
            return Vec::new();
        };
        let demons = game
            .monsters
            .iter()
            .filter(|each| !each.monster.dead && each.at == at)
            .map(|each| each.monster.token)
            .filter(|each| !self.bound.contains(each))
            .map(Foe::Monster);
        let traitor = game
            .traitor()
            .filter(|&t| !game.party[t].dead && game.room_of(t) == Some(at))
            .map(Foe::Explorer);
        traitor.into_iter().chain(demons).collect()
    }

    /// Where a bound Demon can walk to this turn, slowed by those it is against.
    fn reach(&self, game: &Game, token: u32) -> Vec<Room> {
        let Some(each) = Self::demon(game, token) else {
            return Vec::new();
        };
        let speed = each.kind.stat(Stat::Speed).unwrap_or(0);
        let cost = |room: Room| {
            let demons = game
                .monsters
                .iter()
                .filter(|other| !other.monster.dead && !other.monster.stunned && other.at == room)
                .filter(|other| !self.bound.contains(&other.monster.token))
                .count();
            let traitor = game
                .traitor()
                .is_some_and(|t| game.room_of(t) == Some(room));
            1 + u32::try_from(demons).unwrap_or(0) + u32::from(traitor)
        };
        let start = each.at;
        let mut best = BTreeMap::from([(start, 0)]);
        let mut queue = vec![start];
        while let Some(from) = queue.pop() {
            let spent = best[&from];
            for to in game.rooms_beside(from, false) {
                let total = spent + cost(from);
                // The first room it can always reach.
                if (total <= speed || from == start)
                    && best.get(&to).is_none_or(|&known| total < known)
                {
                    best.insert(to, total);
                    queue.push(to);
                }
            }
        }
        best.into_keys().filter(|&room| room != start).collect()
    }

    /// A bound Demon sets upon a mark, in the trait the mark is weaker in.
    fn strike(&mut self, game: &mut Game, token: u32, mark: Foe, rng: &mut fastrand::Rng) {
        let weaker = |value: &dyn Fn(Stat) -> u32| {
            if value(Stat::Sanity) < value(Stat::Might) {
                Stat::Sanity
            } else {
                Stat::Might
            }
        };
        let stat = match mark {
            Foe::Explorer(member) => {
                weaker(&|stat| game.party[member].stats.get(stat).value().unwrap_or(0))
            }
            Foe::Monster(other) => weaker(&|stat| {
                Self::demon(game, other)
                    .and_then(|each| each.kind.stat(stat))
                    .unwrap_or(0)
            }),
        };
        let strength = |game: &Game, token| {
            Self::demon(game, token)
                .and_then(|each| each.kind.stat(stat))
                .unwrap_or(0)
        };
        let mine = game.dice_side("The Demon", stat, strength(game, token));
        let theirs = match mark {
            Foe::Explorer(member) => game.hero_side(member, stat),
            Foe::Monster(other) => {
                let dice = strength(game, other);
                game.dice_side("The other Demon", stat, dice)
            }
        };
        self.striking = Some((token, mark, stat));
        game.start_contest(STRIKE_KEY, Vec::new(), mine, theirs, rng);
    }

    /// A strike's rolls are settled.
    fn struck_down(&mut self, game: &mut Game, mine: u32, theirs: u32) {
        let Some((token, mark, stat)) = self.striking.take() else {
            return;
        };
        if mine > theirs {
            match mark {
                Foe::Explorer(member) => {
                    let kind = if stat == Stat::Might {
                        DamageKind::Physical
                    } else {
                        DamageKind::Mental
                    };
                    game.damage(member, kind, mine - theirs);
                }
                Foe::Monster(other) => game.stun_monster(other),
            }
        } else if theirs > mine {
            game.stun_monster(token);
        }
    }

    fn lord_beaten(game: &mut Game, token: u32) {
        if game.change_counter("banished", 1) >= 2 {
            game.finish(heroes_win("the Demon Lord is destroyed"));
        } else {
            game.stun_monster(token);
        }
    }
}

impl HauntScript for Solomon {
    fn setup(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        let heroes = game.heroes();
        let near: Vec<Room> = heroes
            .iter()
            .filter_map(|&hero| game.room_of(hero))
            .collect();
        // An empty event room at least four from everyone, or as far as can be.
        let mut rooms: Vec<(u32, Room)> = game
            .open_rooms()
            .into_iter()
            .filter(|(id, ..)| game.room_cards.get(id).copied().flatten() == Some(CardKind::Event))
            .map(|(_, area, pos)| (area, pos))
            .filter(|room| !near.contains(room))
            .map(|room| {
                let closest = near
                    .iter()
                    .filter_map(|&hero| game.rooms_between(hero, room))
                    .min()
                    .unwrap_or(u32::MAX);
                (closest, room)
            })
            .collect();
        rooms.sort_by_key(|&(distance, _)| std::cmp::Reverse(distance));
        if rooms.is_empty()
            && let Some(&from) = near.first()
        {
            rooms = by_distance(game, from, None);
        }
        let Some(&(farthest, _)) = rooms.first() else {
            return;
        };
        let fit: Vec<Room> = rooms
            .iter()
            .filter(|&&(distance, _)| distance >= farthest.min(4))
            .map(|&(_, room)| room)
            .collect();
        match game.traitor() {
            Some(traitor) => {
                game.ask_room(
                    traitor,
                    PORTAL,
                    "Where does the portal open?",
                    fit,
                    Vec::new(),
                );
            }
            None => {
                if let Some(at) = rng.choice(fit) {
                    Self::open_portal(game, at);
                }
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
        if key == PORTAL {
            Self::open_portal(game, at);
        } else if key == GOTO
            && let Some(token) = self.moving.take()
        {
            game.move_monster(token, at);
        }
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        let mut actions = Vec::new();
        if Self::bearer(game) != Some(member) {
            return actions;
        }
        for token in self.servants(game) {
            let name = game.foe_name(Foe::Monster(token));
            if !self.moved.contains(&token) {
                actions.push(HauntOption::new(
                    format!("{MOVE}{token}"),
                    format!("Send {name}"),
                ));
            }
            if self.struck.contains(&token) {
                continue;
            }
            for mark in self.marks(game, token) {
                let (id, whom) = match mark {
                    Foe::Explorer(_) => (TRAITOR.to_owned(), "the traitor".to_owned()),
                    Foe::Monster(other) => (other.to_string(), game.foe_name(mark)),
                };
                actions.push(HauntOption::new(
                    format!("{STRIKE}{token}:{id}"),
                    format!("{name} attacks {whom}"),
                ));
            }
        }
        actions
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, rng: &mut fastrand::Rng) {
        if let Some(token) = id.strip_prefix(MOVE).and_then(|s| s.parse::<u32>().ok()) {
            let rooms = self.reach(game, token);
            if !rooms.is_empty() {
                self.moved.insert(token);
                self.moving = Some(token);
                game.ask_room(member, GOTO, "Where does the Demon go?", rooms, Vec::new());
            }
        } else if let Some((token, mark)) = id.strip_prefix(STRIKE).and_then(|s| s.split_once(':'))
        {
            let Ok(token) = token.parse::<u32>() else {
                return;
            };
            let mark = if mark == TRAITOR {
                game.traitor().map(Foe::Explorer)
            } else {
                mark.parse().ok().map(Foe::Monster)
            };
            if let Some(mark) = mark {
                self.struck.insert(token);
                self.strike(game, token, mark, rng);
            }
        }
    }

    fn contested(
        &mut self,
        game: &mut Game,
        key: &str,
        _args: &[u32],
        first: u32,
        second: u32,
        _rng: &mut fastrand::Rng,
    ) {
        if key == STRIKE_KEY {
            self.struck_down(game, first, second);
        }
    }

    fn turn_start(
        &mut self,
        _game: &mut Game,
        _member: usize,
        _role: Role,
        _rng: &mut fastrand::Rng,
    ) {
        self.moved.clear();
        self.struck.clear();
    }

    /// Demons come for nothing but the Ring, which only a theft gets back.
    fn monster_takes(&self, game: &Game, token: u32) -> bool {
        !Self::demon(game, token).is_some_and(|each| Self::is_demon(&each.kind))
    }

    fn keeps_carried(&self, game: &Game, token: u32) -> bool {
        Self::demon(game, token).is_some_and(|each| each.carried.iter().any(|item| item.id == RING))
    }

    /// Nothing of Speed touches the Demon Lord.
    fn defeat_result(&mut self, game: &Game, hit: &Hit) -> Option<DefeatResult> {
        (Self::is_lord(game, hit.token) && hit.stat.is_none_or(|stat| stat == Stat::Speed))
            .then_some(DefeatResult::NoEffect)
    }

    fn attack_modifiers(&mut self, game: &Game, attack: &AttackInfo) -> AttackMods {
        let mut mods = AttackMods::default();
        if attack.stat == Stat::Sanity
            && let (Foe::Explorer(hero), Foe::Monster(token)) = (attack.attacker, attack.defender)
            && Self::is_lord(game, token)
            && game.held(hero, RING) > 0
        {
            mods.attacker_total = 2;
        }
        mods
    }

    fn may_attack(
        &self,
        game: &Game,
        attacker: Foe,
        defender: Foe,
        _stat: Option<Stat>,
        _weapon: Option<&str>,
    ) -> bool {
        let bound = |foe| matches!(foe, Foe::Monster(token) if self.bound.contains(&token));
        let hero = matches!(attacker, Foe::Explorer(member) if game.role(member) == Role::Hero);
        !bound(attacker) && !(bound(defender) && (hero || matches!(attacker, Foe::Monster(_))))
    }

    fn fought(&mut self, game: &mut Game, fight: &FightReport, _rng: &mut fastrand::Rng) -> bool {
        match (fight.winner, fight.loser) {
            (Foe::Explorer(hero), Foe::Monster(token)) if game.role(hero) == Role::Hero => {
                let ringed = game.held(hero, RING) > 0;
                if Self::is_lord(game, token) && fight.stat == Stat::Speed {
                    false
                } else if Self::is_lord(game, token) {
                    // Only the Ring can end it.
                    if ringed {
                        Self::lord_beaten(game, token);
                    } else {
                        game.stun_monster(token);
                    }
                    true
                } else if ringed
                    && fight.stat == Stat::Sanity
                    && fight.attacker == Foe::Explorer(hero)
                {
                    self.bind(game, token, true);
                    game.notice("The Ring binds the Demon");
                    true
                } else {
                    // Its attack failing against a hero leaves it standing.
                    false
                }
            }
            // A Demon takes the Ring rather than doing harm.
            (Foe::Monster(token), Foe::Explorer(victim)) if game.held(victim, RING) > 0 => {
                let physical = matches!(fight.stat, Stat::Might | Stat::Speed);
                if Self::is_lord(game, token)
                    || fight.attacker != Foe::Monster(token)
                    || !physical
                    || fight.margin < 2
                    || !game.take_item(victim, RING)
                {
                    return false;
                }
                let ring = game.make_item(RING);
                if let (Some(ring), Some(demon)) = (
                    ring,
                    game.monsters.iter_mut().find(|e| e.monster.token == token),
                ) {
                    demon.carried.push(ring);
                }
                game.notice("The Demon takes the Ring");
                true
            }
            _ => false,
        }
    }

    fn turn_end(&mut self, game: &mut Game, _member: usize, _role: Role, _rng: &mut fastrand::Rng) {
        // Without the Ring in a hero's hand, the bound ones go free.
        if Self::bearer(game).is_none() {
            let bound: Vec<u32> = self.bound.iter().copied().collect();
            for token in bound {
                self.bind(game, token, false);
            }
        }
    }
}
