//! Creatures of two parts, one rooted and one that hunts: the hunting one grabs those it
//! beats and drags them to its root, where they are lost.

use crate::game::{Foe, Game};
use crate::monsters::Mover;

use super::Room;

pub(super) const GRABBED: &str = "grabbed";

/// One creature: its root, the part that hunts and whom that holds.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Pair {
    root: u32,
    grabber: u32,
    holds: Option<usize>,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Pairs(Vec<Pair>);

impl Pairs {
    /// Spawns a creature in the room, from the haunt's monsters with these ids.
    pub fn spawn(&mut self, game: &mut Game, root: &str, grabber: &str, at: Room) {
        let root = game.spawn_haunt_monster(root, at.0, at.1, 1);
        let grabber = game.spawn_haunt_monster(grabber, at.0, at.1, 1);
        if let (Some(&root), Some(&grabber)) = (root.first(), grabber.first()) {
            self.0.push(Pair {
                root,
                grabber,
                holds: None,
            });
        }
    }

    pub fn is_grabber(&self, token: u32) -> bool {
        self.0.iter().any(|pair| pair.grabber == token)
    }

    pub fn holds(&self, grabber: u32) -> Option<usize> {
        self.0
            .iter()
            .find(|pair| pair.grabber == grabber)
            .and_then(|pair| pair.holds)
    }

    pub fn held_by(&self, member: usize) -> Option<u32> {
        self.0
            .iter()
            .find(|pair| pair.holds == Some(member))
            .map(|pair| pair.grabber)
    }

    fn set_grip(game: &mut Game, grabber: u32, grips: bool) {
        if let Some(each) = game
            .monsters
            .iter_mut()
            .find(|e| e.monster.token == grabber)
        {
            each.kind.attacks = !grips;
            // While it grips, it goes only where it drags.
            each.kind.mover = if grips { Mover::Nobody } else { Mover::Traitor };
        }
    }

    /// The grabber takes hold of the member, who drops everything.
    pub fn grab(&mut self, game: &mut Game, grabber: u32, member: usize) {
        let Some(pair) = self.0.iter_mut().find(|pair| pair.grabber == grabber) else {
            return;
        };
        pair.holds = Some(member);
        game.drop_everything(member);
        game.add_state(member, GRABBED);
        Self::set_grip(game, grabber, true);
        game.notice(format!("{} is grabbed", game.name_of(member)));
    }

    /// The grabber is beaten: it lets go and is stunned, drawing back to its root if
    /// `home`. Says whom it let go of.
    pub fn beaten(&mut self, game: &mut Game, grabber: u32, home: bool) -> Option<usize> {
        let pair = self.0.iter_mut().find(|pair| pair.grabber == grabber)?;
        let (root, held) = (pair.root, pair.holds.take());
        if let Some(member) = held {
            game.remove_state(member, GRABBED);
        }
        Self::set_grip(game, grabber, false);
        if home && let Some(room) = game.monster_room(root) {
            game.move_monster(grabber, room);
        }
        game.stun_monster(grabber);
        held
    }

    /// Kills the creature the token is a part of, freeing whom it holds.
    pub fn destroy(&mut self, game: &mut Game, token: u32) -> bool {
        let Some(place) = self
            .0
            .iter()
            .position(|pair| pair.root == token || pair.grabber == token)
        else {
            return false;
        };
        let pair = self.0.remove(place);
        if let Some(member) = pair.holds {
            game.remove_state(member, GRABBED);
        }
        game.kill_monster(pair.root);
        game.kill_monster(pair.grabber);
        true
    }

    /// The grabber's turn: eats whom it holds if they are at its root, or else drags
    /// them two rooms toward it.
    pub fn turn(&mut self, game: &mut Game, token: u32, rng: &mut fastrand::Rng) {
        let Some(pair) = self.0.iter().find(|pair| pair.grabber == token) else {
            return;
        };
        let (root, held) = (pair.root, pair.holds);
        let Some(member) = held else {
            return;
        };
        let Some(home) = game.monster_room(root) else {
            return;
        };
        if Some(home) == game.room_of(member) {
            game.notice(format!("{} is eaten", game.name_of(member)));
            self.destroy(game, token);
            game.kill(member);
            return;
        }
        for _ in 0..2 {
            let Some(at) = game.monster_room(token) else {
                return;
            };
            if at == home {
                break;
            }
            // With no way there on foot, it pulls straight through.
            let next = game
                .rooms_beside(at, false)
                .into_iter()
                .filter_map(|room| Some((game.rooms_between(room, home)?, room)))
                .min_by_key(|&(distance, _)| distance)
                .map_or(home, |(_, room)| room);
            game.move_monster(token, next);
        }
        if let Some(to) = game.monster_room(token) {
            game.place_explorer(member, to, rng);
        }
    }

    /// Grabbers leave the held alone, and the held can only fight what holds them.
    pub fn may_attack(&self, game: &Game, attacker: Foe, defender: Foe) -> bool {
        match (attacker, defender) {
            (Foe::Monster(token), Foe::Explorer(member)) => {
                let busy = self
                    .0
                    .iter()
                    .any(|pair| pair.grabber == token && pair.holds.is_some());
                !busy && self.held_by(member).is_none()
            }
            (Foe::Explorer(member), _) if game.has_state(member, GRABBED) => {
                matches!(defender, Foe::Monster(token) if Some(token) == self.held_by(member))
            }
            _ => true,
        }
    }
}
