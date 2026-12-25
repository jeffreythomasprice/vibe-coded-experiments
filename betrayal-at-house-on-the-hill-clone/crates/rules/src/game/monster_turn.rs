//! The monsters' turn when a player moves them: the traitor picks where each goes, a room at
//! a time, and whom it attacks. Haunts without a traitor, and monsters whose rules say
//! where they go, are moved by the game.

use std::collections::{HashMap, VecDeque};

use data::{Area, Stat};
use house::Pos;

use super::{Ask, Event, Game};
use crate::monsters::{self, Mover};

/// The key of the questions asked while the monsters are moved.
const KEY: &str = "monster_turn";
const ELEVATOR: &str = "mystic_elevator";
/// The key of the question of which way round a room a monster found goes.
const TURN_KEY: &str = "monster_room_turn";

/// The monsters' turn under way.
#[derive(Debug, Clone, Default, serde::Deserialize, serde::Serialize)]
pub struct MonsterPhase {
    /// The tokens still to be moved.
    queue: VecDeque<u32>,
    current: Option<u32>,
    /// The spaces the current one has left.
    left: u32,
    /// Whether the current one has left a room yet: the first it always can.
    moved: bool,
    /// Whether the current one may go to any room at all.
    passage: bool,
    /// Whether the current one has worked the elevator, and where it may send it.
    ridden: bool,
    riding: Vec<(Area, Pos)>,
    /// Speed rolled for each kind, once.
    rolls: HashMap<String, u32>,
    /// Whose turn it is once the monsters are done.
    seat: usize,
    /// What each button of the question on the table does.
    buttons: Vec<Button>,
    /// The ids behind the buttons the haunt adds.
    offered: Vec<String>,
    /// A room the current one has found, waiting to hear which way round it goes.
    found: Option<FoundRoom>,
}

/// A room drawn for a monster whose player has yet to turn it.
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
struct FoundRoom {
    tile: house::Tile,
    from: (Area, Pos),
    pos: Pos,
    cost: u32,
    turns: Vec<u8>,
}

/// What came of drawing a room for a monster.
enum Drawn {
    /// The room is held for its way round, or already put down.
    Asked,
    /// No room goes there.
    Nothing,
}

#[derive(Debug, Clone, Copy, serde::Deserialize, serde::Serialize)]
enum Button {
    Attack(usize),
    Done,
    Auto,
    Ride,
    Haunt(usize),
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

    /// Who moves this monster by hand, if anyone does.
    fn monster_player(&self, token: u32) -> Option<usize> {
        if !self.manual_monsters {
            return None;
        }
        if let Some(player) = self.haunt_controller(token) {
            return Some(player);
        }
        let by_traitor = self
            .monsters
            .iter()
            .any(|each| each.monster.token == token && each.kind.mover == Mover::Traitor);
        let haunt = self.haunt.as_ref()?;
        haunt.traitor.filter(|_| by_traitor && !haunt.hidden)
    }

    /// Starts the monsters' turn by hand, if someone is to move them: those the game moves go
    /// first. `seat` takes the next turn once all are done. `false` if the game should move
    /// them all.
    pub(super) fn start_monster_phase(&mut self, seat: usize, rng: &mut fastrand::Rng) -> bool {
        let by_hand: VecDeque<u32> = self
            .monsters
            .iter()
            .filter(|each| !each.monster.dead)
            .map(|each| each.monster.token)
            .filter(|&token| self.monster_player(token).is_some())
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
            let left = self.haunt_monster_steps(token, left);
            let Some(phase) = &mut self.phase else {
                return;
            };
            phase.current = Some(token);
            phase.left = left;
            phase.ridden = false;
            phase.riding.clear();
            phase.moved = false;
            let passage = left > 0 && self.haunt_passage(token, left);
            if let Some(phase) = &mut self.phase {
                phase.passage = passage;
            }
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
        let Some((token, left)) = self.current_monster() else {
            return;
        };
        let Some(chooser) = self.monster_player(token) else {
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
        let offered = if attacks {
            self.haunt_monster_options(token)
        } else {
            Vec::new()
        };
        for (place, option) in offered.iter().enumerate() {
            buttons.push(Button::Haunt(place));
            options.push(option.label.clone());
        }
        let kind = &self.monsters[index].kind;
        let passage = self.phase.as_ref().is_some_and(|phase| phase.passage);
        let mut rooms: Vec<(Area, Pos)> = if passage {
            self.open_rooms()
                .into_iter()
                .map(|(_, area, pos)| (area, pos))
                .filter(|&room| room != at && self.may_enter(None, room))
                .collect()
        } else {
            self.rooms_beside(at, kind.passes_walls)
                .into_iter()
                .filter(|&room| {
                    let first = left > 0 && self.phase.as_ref().is_some_and(|phase| !phase.moved);
                    (first || self.monster_step_cost(index) <= left) && self.may_enter(None, room)
                })
                .collect()
        };
        rooms.retain(|&room| !self.haunt_monster_blocked(token, at, room));
        if kind.explores && !passage && left > 0 {
            rooms.extend(self.monster_openings(at).into_iter().map(|pos| (at.0, pos)));
        }
        // Some have to go on, or to attack, before they are done with.
        let must_move =
            !passage && self.haunt_monster_rooms(token, &mut rooms) && !rooms.is_empty();
        let must_attack = kind.must_attack && !buttons.is_empty();
        if !must_move && !must_attack {
            buttons.push(Button::Done);
            options.push("Done with this one".to_owned());
        }
        let ridden = self.phase.as_ref().is_none_or(|phase| phase.ridden);
        if !ridden && self.haunt_monster_rides(token) && self.room_name(at.0, at.1) == ELEVATOR {
            buttons.push(Button::Ride);
            options.push("Work the elevator".to_owned());
        }
        buttons.push(Button::Auto);
        options.push("Move the rest for me".to_owned());
        if let Some(phase) = &mut self.phase {
            phase.buttons = buttons;
            phase.offered = offered.into_iter().map(|option| option.id).collect();
        }
        let riding = self.phase.as_ref().map(|phase| phase.riding.clone());
        let riding = riding.unwrap_or_default();
        let (prompt, rooms, options) = if riding.is_empty() {
            (format!("{name}: {left} to move"), rooms, options)
        } else {
            (
                format!("{name}: where does the elevator go?"),
                riding,
                Vec::new(),
            )
        };
        self.ask_room(chooser, KEY, &prompt, rooms, options);
        self.open_ask();
    }

    /// The monster rolls for the elevator it is in: its own two dice say which floors it
    /// may send it to.
    fn monster_rolls_elevator(&mut self, token: u32, rng: &mut fastrand::Rng) {
        let Some(index) = self.monster_index(token) else {
            return;
        };
        let areas: &[Area] = match self.dice_roll(2, rng) {
            4 => &[Area::Basement, Area::GroundFloor, Area::SecondFloor],
            3 => &[Area::SecondFloor],
            2 => &[Area::GroundFloor],
            _ => &[Area::Basement],
        };
        let from = self.monsters[index].at;
        let rooms: Vec<(Area, Pos)> = self
            .house
            .spots_for(from, areas)
            .into_iter()
            .filter(|&(area, ..)| self.haunt_area_open(area))
            .map(|(area, pos, _)| (area, pos))
            .collect();
        if let Some(phase) = &mut self.phase {
            phase.ridden = true;
            phase.riding = rooms;
        }
    }

    fn monster_moves_elevator(&mut self, index: usize, to: (Area, Pos), rng: &mut fastrand::Rng) {
        let from = self.monsters[index].at;
        if let Some(phase) = &mut self.phase {
            phase.riding.clear();
        }
        let spot = self
            .house
            .spots_for(from, &[to.0])
            .into_iter()
            .find(|&(area, pos, _)| (area, pos) == to);
        let Some(spot) = spot else {
            return;
        };
        match self.house.move_room(&self.data, from, spot, rng) {
            Ok(changed) => self.moved_room(from, to, &changed, rng),
            Err(error) => tracing::warn!(%error, "cannot move the elevator"),
        }
    }

    /// What it costs a monster to leave the room: one, and one more for each opponent there.
    pub(super) fn monster_step_cost(&self, index: usize) -> u32 {
        if self.monsters[index].kind.unslowed {
            return 1;
        }
        1 + self.victims_in(self.monsters[index].at).len() as u32
    }

    /// Takes a button of the monsters' turn. `false` if the question was not one of it.
    pub(super) fn monster_answer(
        &mut self,
        ask: &Ask,
        option: usize,
        rng: &mut fastrand::Rng,
    ) -> bool {
        if ask.key == TURN_KEY {
            let found = self.phase.as_mut().and_then(|phase| phase.found.take());
            if let Some(found) = found {
                let turns = found.turns.get(option).copied().unwrap_or(0);
                self.monster_room_placed(found, turns, rng);
            }
            return true;
        }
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
            (Some(Button::Haunt(place)), Some(token)) => {
                let id = self
                    .phase
                    .as_ref()
                    .and_then(|phase| phase.offered.get(place).cloned());
                if let Some(id) = id {
                    self.haunt_monster_option(token, &id, rng);
                }
                self.finish_monster(rng);
            }
            (Some(Button::Ride), Some(token)) => {
                self.monster_rolls_elevator(token, rng);
                self.ask_monster();
            }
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
        if self
            .phase
            .as_ref()
            .is_some_and(|phase| !phase.riding.is_empty())
        {
            self.monster_moves_elevator(index, to, rng);
            self.ask_monster();
            return true;
        }
        let cost = self.monster_step_cost(index);
        let empty = self
            .house
            .board(to.0)
            .is_none_or(|board| board.room(to.1).is_none());
        if !empty {
            self.monsters[index].at = to;
        } else {
            // Its player says which way round a new room goes, if more than one does.
            let from = self.monsters[index].at;
            match self.monster_draws_room(from, to.1, cost, ask.chooser, rng) {
                Drawn::Asked => return true,
                Drawn::Nothing => {}
            }
        }
        self.monster_arrived(index, token, cost, rng);
        true
    }

    /// Draws a room for the monster beside `from`. With more than one way round that fits
    /// it is held and the question asked: the move is finished once it is answered. With
    /// one it is put down at once.
    fn monster_draws_room(
        &mut self,
        from: (Area, Pos),
        pos: Pos,
        cost: u32,
        chooser: usize,
        rng: &mut fastrand::Rng,
    ) -> Drawn {
        let area = from.0;
        let Some(entry) = self
            .house
            .board(area)
            .and_then(|board| board.room(from.1))
            .and_then(|room| {
                room.tile
                    .doors
                    .iter()
                    .find(|&&side| from.1.neighbor(side) == pos)
                    .map(|side| side.opposite())
            })
        else {
            return Drawn::Nothing;
        };
        let tile = match self.house.draw_for(area, pos, entry, rng) {
            Ok(tile) => tile,
            Err(house::HouseError::NeverFits) => {
                self.house.board_up(area, pos);
                return Drawn::Nothing;
            }
            Err(error) => {
                tracing::error!(%error, "cannot draw a room for a monster");
                return Drawn::Nothing;
            }
        };
        let turns = self.house.turns_for(&tile, area, pos, entry);
        let found = FoundRoom {
            tile,
            from,
            pos,
            cost,
            turns: turns.clone(),
        };
        match turns[..] {
            [] => {
                self.house.return_tile(found.tile);
                return Drawn::Nothing;
            }
            [only] => {
                self.monster_room_placed(found, only, rng);
                return Drawn::Asked;
            }
            _ => {}
        }
        let FoundRoom { tile, .. } = found;
        let labels: Vec<String> = turns
            .iter()
            .map(|&turned| {
                let doors: Vec<String> = tile
                    .turned(turned)
                    .doors
                    .iter()
                    .map(|side| format!("{side:?}").to_lowercase())
                    .collect();
                format!("Doors {}", doors.join(", "))
            })
            .collect();
        let name = tile.room.replace('_', " ");
        if let Some(phase) = &mut self.phase {
            phase.found = Some(FoundRoom {
                tile,
                from,
                pos,
                cost,
                turns,
            });
        }
        self.asks.push_front(Ask {
            key: TURN_KEY.to_owned(),
            prompt: format!("Which way round does the {name} go?"),
            options: labels,
            rooms: Vec::new(),
            chooser,
            secret: false,
            build: None,
        });
        self.open_ask();
        Drawn::Asked
    }

    /// Puts down the room found for the monster, turned as said, and goes on with its move.
    fn monster_room_placed(&mut self, found: FoundRoom, turns: u8, rng: &mut fastrand::Rng) {
        let Some(token) = self.phase.as_ref().and_then(|phase| phase.current) else {
            return;
        };
        let Some(index) = self.monster_index(token) else {
            self.finish_monster(rng);
            return;
        };
        let (area, pos) = (found.from.0, found.pos);
        let entry = self
            .house
            .board(area)
            .and_then(|board| board.room(found.from.1))
            .and_then(|room| {
                room.tile
                    .doors
                    .iter()
                    .find(|&&side| found.from.1.neighbor(side) == pos)
                    .map(|side| side.opposite())
            });
        if let Some(entry) = entry {
            let placement = house::Placement { area, pos, turns };
            match self
                .house
                .place(&self.data, &found.tile, placement, entry, rng)
            {
                Ok(changed) => {
                    self.made_again(&changed, rng);
                    self.add_rules(area, pos);
                    self.events.push(Event::RoomPlaced { area, pos });
                    self.refresh_reach();
                    self.monsters[index].at = (area, pos);
                }
                Err(error) => tracing::warn!(%error, "cannot put a monster's room down"),
            }
        }
        self.monster_arrived(index, token, found.cost, rng);
    }

    /// The monster has gone to a room: it has used its spaces, and goes on if it can.
    fn monster_arrived(&mut self, index: usize, token: u32, cost: u32, rng: &mut fastrand::Rng) {
        if let Some(phase) = &mut self.phase {
            // A passage takes the whole move.
            phase.left = if std::mem::take(&mut phase.passage) {
                0
            } else {
                phase.left.saturating_sub(cost)
            };
            phase.moved = true;
        }
        self.events.push(super::Event::MonstersChanged);
        self.haunt_monster_moved(token, rng);
        if self.monsters[index].kind.mover == Mover::Nobody || self.monster_mesmerized(index, rng) {
            self.finish_monster(rng);
        } else {
            self.ask_monster();
        }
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
