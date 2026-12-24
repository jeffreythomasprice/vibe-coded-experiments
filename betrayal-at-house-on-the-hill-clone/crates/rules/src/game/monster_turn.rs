//! The monsters' turn when a player moves them: the traitor picks where each goes, a room at
//! a time, and whom it attacks. Haunts without a traitor, and monsters whose rules say
//! where they go, are moved by the game.

use std::collections::{HashMap, VecDeque};

use data::{Area, Stat};
use house::Pos;

use super::{Ask, Game};
use crate::monsters::{self, Mover};

/// The key of the questions asked while the monsters are moved.
const KEY: &str = "monster_turn";

/// The monsters' turn under way.
#[derive(Debug, Clone, Default)]
pub struct MonsterPhase {
    /// The tokens still to be moved.
    queue: VecDeque<u32>,
    current: Option<u32>,
    /// The spaces the current one has left.
    left: u32,
    /// Speed rolled for each kind, once.
    rolls: HashMap<String, u32>,
    /// Whose turn it is once the monsters are done.
    seat: usize,
    /// What each button of the question on the table does.
    buttons: Vec<Button>,
}

#[derive(Debug, Clone, Copy)]
enum Button {
    Attack(usize),
    Done,
    Auto,
}

impl Game {
    /// Whether the monsters are being moved by hand just now.
    pub fn moving_monsters(&self) -> bool {
        self.phase.is_some()
    }

    /// The monster being moved by hand, and the spaces it has left.
    pub fn current_monster(&self) -> Option<(u32, u32)> {
        let phase = self.phase.as_ref()?;
        Some((phase.current?, phase.left))
    }

    /// Who moves the monsters by hand, if anyone does.
    fn monster_player(&self) -> Option<usize> {
        if !self.manual_monsters {
            return None;
        }
        let haunt = self.haunt.as_ref()?;
        haunt.traitor.filter(|_| !haunt.hidden)
    }

    /// Starts the monsters' turn by hand, if someone is to move them: those the game moves go
    /// first. `seat` takes the next turn once all are done. `false` if the game should move
    /// them all.
    pub(super) fn start_monster_phase(&mut self, seat: usize, rng: &mut fastrand::Rng) -> bool {
        if self.monster_player().is_none() {
            return false;
        }
        let by_hand: VecDeque<u32> = self
            .monsters
            .iter()
            .filter(|each| !each.monster.dead && each.kind.mover == Mover::Traitor)
            .map(|each| each.monster.token)
            .collect();
        if by_hand.is_empty() {
            return false;
        }
        let tokens: Vec<u32> = self
            .monsters
            .iter()
            .map(|each| each.monster.token)
            .collect();
        let mut rolls = HashMap::new();
        for token in tokens {
            if !by_hand.contains(&token) {
                self.auto_monster(token, &mut rolls, rng);
            }
        }
        self.phase = Some(MonsterPhase {
            queue: by_hand,
            rolls,
            seat,
            ..MonsterPhase::default()
        });
        self.next_monster(rng);
        true
    }

    /// Takes up the next monster that can move, or ends the monsters' turn.
    fn next_monster(&mut self, rng: &mut fastrand::Rng) {
        loop {
            let Some(phase) = &mut self.phase else {
                return;
            };
            let Some(token) = phase.queue.pop_front() else {
                break;
            };
            let Some(index) = self.monster_index(token) else {
                continue;
            };
            if !self.monsters[index].monster.begin_turn() {
                self.monsters[index].monster.end_turn();
                continue;
            }
            self.haunt_monster_turn(token, rng);
            if self.monsters[index].monster.dead || self.monster_mesmerized(index, rng) {
                self.monsters[index].monster.end_turn();
                continue;
            }
            let kind = self.monsters[index].kind.clone();
            let speed = kind.stat(Stat::Speed).unwrap_or(0);
            let Some(phase) = &mut self.phase else {
                return;
            };
            let left = match kind.fixed_moves {
                Some(steps) => steps,
                None if kind.group_moves => *phase
                    .rolls
                    .entry(kind.def.clone().unwrap_or_else(|| kind.name.clone()))
                    .or_insert_with(|| monsters::group_moves(speed, rng)),
                None => monsters::group_moves(speed, rng),
            };
            phase.current = Some(token);
            phase.left = left;
            self.ask_monster();
            return;
        }
        let seat = self.phase.take().map_or(self.active, |phase| phase.seat);
        self.end_monster_turn();
        self.round_ended(rng);
        self.hand_over(seat, rng);
        self.advance(rng);
    }

    /// Asks what the current monster does next.
    fn ask_monster(&mut self) {
        let Some(chooser) = self.monster_player() else {
            return;
        };
        let Some((token, left)) = self.current_monster() else {
            return;
        };
        let Some(index) = self.monster_index(token) else {
            return;
        };
        let name = self.foe_name(super::Foe::Monster(token));
        let attacks = self.monsters[index].kind.attacks;
        let at = self.monsters[index].at;
        let mut buttons = Vec::new();
        let mut options = Vec::new();
        if attacks {
            for victim in self.victims_in(at) {
                if self.may_be_attacked_by_monster(token, victim) {
                    buttons.push(Button::Attack(victim));
                    options.push(format!("Attack {}", self.party[victim].name));
                }
            }
        }
        buttons.push(Button::Done);
        options.push("Done with this one".to_owned());
        buttons.push(Button::Auto);
        options.push("Move the rest for me".to_owned());
        let rooms: Vec<(Area, Pos)> = self
            .rooms_beside(at, self.monsters[index].kind.passes_walls)
            .into_iter()
            .filter(|&room| self.monster_step_cost(index) <= left && self.may_enter(None, room))
            .collect();
        if let Some(phase) = &mut self.phase {
            phase.buttons = buttons;
        }
        let prompt = format!("{name}: {left} to move");
        self.ask_room(chooser, KEY, &prompt, rooms, options);
        self.open_ask();
    }

    /// What it costs a monster to leave the room: one, and one more for each opponent there.
    fn monster_step_cost(&self, index: usize) -> u32 {
        1 + self.victims_in(self.monsters[index].at).len() as u32
    }

    /// Takes a button of the monsters' turn. `false` if the question was not one of it.
    pub(super) fn monster_answer(
        &mut self,
        ask: &Ask,
        option: usize,
        rng: &mut fastrand::Rng,
    ) -> bool {
        if ask.key != KEY {
            return false;
        }
        let button = self
            .phase
            .as_ref()
            .and_then(|phase| phase.buttons.get(option).copied());
        let current = self.phase.as_ref().and_then(|phase| phase.current);
        match (button, current) {
            (Some(Button::Attack(victim)), Some(token)) => {
                self.monster_attacks(token, victim, rng);
                self.finish_monster(rng);
            }
            (Some(Button::Done), _) => self.finish_monster(rng),
            (Some(Button::Auto), Some(token)) => {
                let Some(phase) = &mut self.phase else {
                    return true;
                };
                let mut rest = std::mem::take(&mut phase.queue);
                let mut rolls = std::mem::take(&mut phase.rolls);
                rest.push_front(token);
                phase.current = None;
                for token in rest {
                    self.auto_monster(token, &mut rolls, rng);
                }
                self.next_monster(rng);
            }
            _ => self.ask_monster(),
        }
        true
    }

    /// Moves the current monster a room. `false` if the question was not one of the
    /// monsters' turn.
    pub(super) fn monster_picked(
        &mut self,
        ask: &Ask,
        to: (Area, Pos),
        rng: &mut fastrand::Rng,
    ) -> bool {
        if ask.key != KEY {
            return false;
        }
        let Some(token) = self.phase.as_ref().and_then(|phase| phase.current) else {
            return true;
        };
        let Some(index) = self.monster_index(token) else {
            self.finish_monster(rng);
            return true;
        };
        let cost = self.monster_step_cost(index);
        self.monsters[index].at = to;
        if let Some(phase) = &mut self.phase {
            phase.left = phase.left.saturating_sub(cost);
        }
        self.events.push(super::Event::MonstersChanged);
        self.haunt_monster_moved(token, rng);
        if self.monster_mesmerized(index, rng) {
            self.finish_monster(rng);
        } else {
            self.ask_monster();
        }
        true
    }

    fn finish_monster(&mut self, rng: &mut fastrand::Rng) {
        let token = self.phase.as_mut().and_then(|phase| phase.current.take());
        if let Some(index) = token.and_then(|token| self.monster_index(token)) {
            self.monster_picks_up(index);
            self.monsters[index].monster.end_turn();
        }
        self.bury();
        self.next_monster(rng);
    }
}
