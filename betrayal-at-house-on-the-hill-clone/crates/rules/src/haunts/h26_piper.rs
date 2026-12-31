//! Haunt 26, Pay the Piper.

use data::Stat;

use super::{Room, heroes_win};
use crate::game::{AttackInfo, AttackMods, Foe, Game, HauntScript, Outcome};
use crate::haunt::Role;

const CHAMBER: &str = "pentagram_chamber";
const MOVE: &str = "leave_chamber";
const PLACE: &str = "place_rat";
const CALL: &str = "call_rat_room";

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Piper {
    /// The traitor has been in the Pentagram Chamber.
    reached: bool,
    /// The traitor died before getting there.
    caught: bool,
    placed: bool,
    /// Explorers still to say which room they are put in.
    moving: usize,
    /// Rats the traitor has yet to place, and in which rooms they may go.
    owed: usize,
    pool: Vec<Room>,
    /// Each room takes one of the owed Rats at most.
    once: bool,
}

impl Piper {
    fn rats_in(game: &Game, room: Room) -> Vec<u32> {
        game.living_monsters("rat")
            .into_iter()
            .filter(|&rat| game.monster_room(rat) == Some(room))
            .filter(|&rat| {
                game.monsters
                    .iter()
                    .any(|each| each.monster.token == rat && !each.monster.stunned)
            })
            .collect()
    }

    /// Puts the Rats down: one in each unoccupied room with a symbol, the traitor saying
    /// where the rest go, or which rooms get one if there are fewer than rooms.
    fn place_rats(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        let mut rooms: Vec<Room> = game
            .open_rooms()
            .into_iter()
            .filter(|(id, ..)| {
                id != CHAMBER && game.room_cards.get(id).copied().flatten().is_some()
            })
            .map(|(_, area, pos)| (area, pos))
            .filter(|&at| (0..game.party.len()).all(|each| game.room_of(each) != Some(at)))
            .collect();
        if rooms.is_empty() {
            rooms.extend(game.house.find("entrance_hall"));
        }
        let rats = game.party.len() * 2;
        let chosen = game.traitor().is_some() && rooms.len() > 1 && rats != rooms.len();
        if !chosen {
            rng.shuffle(&mut rooms);
            for index in 0..rats {
                if let Some(&(area, pos)) = rooms.get(index % rooms.len().max(1)) {
                    game.spawn_haunt_monster("rat", area, pos, 1);
                }
            }
            self.placed = true;
            return;
        }
        if rats > rooms.len() {
            for &(area, pos) in &rooms {
                game.spawn_haunt_monster("rat", area, pos, 1);
            }
            self.owed = rats - rooms.len();
            self.once = false;
        } else {
            self.owed = rats;
            self.once = true;
        }
        self.pool = rooms;
        self.ask_rat(game);
    }

    /// Asks the traitor where the next Rat goes.
    fn ask_rat(&self, game: &mut Game) {
        let Some(traitor) = game.traitor() else {
            return;
        };
        if self.owed == 0 || self.pool.is_empty() {
            return;
        }
        let prompt = format!("Which room gets a Rat? ({} to place)", self.owed);
        game.ask_room(traitor, PLACE, &prompt, self.pool.clone(), Vec::new());
    }

    fn safe(game: &Game, member: usize) -> bool {
        game.role(member) != Role::Hero && game.room_id_of(member) == CHAMBER
    }
}

impl HauntScript for Piper {
    fn setup(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        if let Some(traitor) = game.traitor() {
            for stat in Stat::ALL {
                let track = game.party[traitor].stats.get_mut(stat);
                track.heal();
                track.adjust(1);
            }
        }
        // Anyone in the chamber is put next door, as their own player says, before the
        // Rats go down.
        if let Some(chamber) = game.house.find(CHAMBER) {
            let beside = game.rooms_beside(chamber, true);
            for member in 0..game.party.len() {
                if game.room_of(member) != Some(chamber) || beside.is_empty() {
                    continue;
                }
                if beside.len() == 1 || game.party[member].dead {
                    if let Some(&to) = beside.first() {
                        game.place_explorer(member, to, rng);
                    }
                    continue;
                }
                let prompt = format!(
                    "{}: which room next to the Pentagram Chamber do you go to?",
                    game.name_of(member)
                );
                game.ask_room(member, MOVE, &prompt, beside.clone(), Vec::new());
                self.moving += 1;
            }
        }
        if self.moving == 0 {
            self.place_rats(game, rng);
        }
    }

    fn picked(
        &mut self,
        game: &mut Game,
        key: &str,
        at: Room,
        member: usize,
        rng: &mut fastrand::Rng,
    ) {
        match key {
            MOVE => {
                game.place_explorer(member, at, rng);
                self.moving = self.moving.saturating_sub(1);
                if self.moving == 0 {
                    self.place_rats(game, rng);
                }
            }
            PLACE => {
                game.spawn_haunt_monster("rat", at.0, at.1, 1);
                if self.once {
                    self.pool.retain(|&each| each != at);
                }
                self.owed = self.owed.saturating_sub(1);
                self.ask_rat(game);
                self.placed = self.owed == 0;
            }
            CALL => {
                if game.living_monsters("rat").len() < game.party.len() * 2 {
                    game.spawn_haunt_monster("rat", at.0, at.1, 1);
                }
            }
            _ => {}
        }
    }

    fn step(&mut self, game: &mut Game, id: &str, _member: usize, rng: &mut fastrand::Rng) {
        if id != "call_rat" || game.living_monsters("rat").len() >= game.party.len() * 2 {
            return;
        }
        let Some(chamber) = game.house.find(CHAMBER) else {
            return;
        };
        let beside = game.rooms_beside(chamber, true);
        match (game.traitor(), beside.len()) {
            (_, 0) => {}
            (Some(traitor), 2..) => game.ask_room(
                traitor,
                CALL,
                "Which room next to the Pentagram Chamber gets the Rat?",
                beside,
                Vec::new(),
            ),
            _ => {
                if let Some((area, pos)) = rng.choice(beside) {
                    game.spawn_haunt_monster("rat", area, pos, 1);
                }
            }
        }
    }

    fn may_enter(&self, game: &Game, member: Option<usize>, room: Room) -> bool {
        let chamber = game.house.find(CHAMBER) == Some(room);
        !chamber || member.is_some_and(|member| game.role(member) != Role::Hero)
    }

    fn may_attack(
        &self,
        game: &Game,
        attacker: Foe,
        defender: Foe,
        _stat: Option<Stat>,
        _weapon: Option<&str>,
    ) -> bool {
        match (attacker, defender) {
            (_, Foe::Explorer(member)) => !Self::safe(game, member),
            // Rats in a room attack as one, led by the first of them.
            (Foe::Monster(rat), _) => game
                .monster_room(rat)
                .is_none_or(|room| Self::rats_in(game, room).first() == Some(&rat)),
            _ => true,
        }
    }

    fn attack_modifiers(&mut self, game: &Game, attack: &AttackInfo) -> AttackMods {
        let mut mods = AttackMods::default();
        if let Foe::Monster(rat) = attack.attacker
            && let Some(room) = game.monster_room(rat)
        {
            let others = Self::rats_in(game, room).len().saturating_sub(1);
            mods.attacker_dice = i32::try_from(others * 2).unwrap_or(0).min(6);
        }
        mods
    }

    fn turn_end(&mut self, game: &mut Game, member: usize, _role: Role, _rng: &mut fastrand::Rng) {
        self.reached |= Self::safe(game, member);
    }

    fn on_death(&mut self, game: &mut Game, member: usize) {
        self.caught |= game.traitor() == Some(member) && !self.reached;
    }

    fn check_win(&mut self, game: &Game) -> Option<Outcome> {
        if self.caught {
            return Some(heroes_win("the traitor is stopped on the way"));
        }
        (self.placed && game.living_monsters("rat").is_empty())
            .then(|| heroes_win("every Rat is dead"))
    }
}
