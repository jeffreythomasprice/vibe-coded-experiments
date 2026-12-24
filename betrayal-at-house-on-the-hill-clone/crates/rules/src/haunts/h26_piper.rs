//! Haunt 26, Pay the Piper.

use data::Stat;

use super::{Room, heroes_win};
use crate::game::{AttackInfo, AttackMods, Foe, Game, HauntScript, Outcome};
use crate::haunt::Role;

const CHAMBER: &str = "pentagram_chamber";

#[derive(Default)]
pub(super) struct Piper {
    /// The traitor has been in the Pentagram Chamber.
    reached: bool,
    /// The traitor died before getting there.
    caught: bool,
    placed: bool,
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
        // Anyone in the chamber is put next door.
        if let Some(chamber) = game.house.find(CHAMBER) {
            let beside = game.rooms_beside(chamber, true);
            for member in 0..game.party.len() {
                if game.room_of(member) == Some(chamber)
                    && let Some(to) = rng.choice(beside.iter().copied())
                {
                    game.place_explorer(member, to, rng);
                }
            }
        }
        let mut rooms: Vec<Room> = game
            .open_rooms()
            .into_iter()
            .filter(|(id, ..)| {
                id != CHAMBER && game.room_cards.get(id).copied().flatten().is_some()
            })
            .map(|(_, area, pos)| (area, pos))
            .filter(|&at| (0..game.party.len()).all(|each| game.room_of(each) != Some(at)))
            .collect();
        rng.shuffle(&mut rooms);
        if rooms.is_empty() {
            rooms.extend(game.house.find("entrance_hall"));
        }
        let rats = game.party.len() * 2;
        for index in 0..rats {
            if let Some(&(area, pos)) = rooms.get(index % rooms.len().max(1)) {
                game.spawn_haunt_monster("rat", area, pos, 1);
            }
        }
        self.placed = true;
    }

    fn step(&mut self, game: &mut Game, id: &str, _member: usize, rng: &mut fastrand::Rng) {
        if id != "call_rat" || game.living_monsters("rat").len() >= game.party.len() * 2 {
            return;
        }
        if let Some(chamber) = game.house.find(CHAMBER)
            && let Some((area, pos)) = rng.choice(game.rooms_beside(chamber, true))
        {
            game.spawn_haunt_monster("rat", area, pos, 1);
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
