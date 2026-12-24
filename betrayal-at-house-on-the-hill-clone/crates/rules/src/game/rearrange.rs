//! A floor with no free doorway left, though rooms for it remain: "If all the remaining
//! tiles for a floor would seal off the floor, then the person whose turn it is rearranges
//! the floor until there are more free doorways."

use data::Area;
use house::Pos;

use super::Game;
use super::combat::{Attacking, Choice};

impl Game {
    /// Whether the floor has no doorway to a free position while room tiles for it are
    /// left in the stack.
    pub(super) fn floor_is_sealed(&self, area: Area) -> bool {
        let Some(board) = self.house.board(area) else {
            return false;
        };
        board.openings().is_empty() && self.house.can_draw_for_any(area)
    }

    /// The rooms of the floor that could be moved: not the ones the game starts with,
    /// and with a place to go.
    fn movable_rooms(&self, area: Area) -> Vec<(Area, Pos)> {
        let Some(board) = self.house.board(area) else {
            return Vec::new();
        };
        board
            .rooms()
            .filter(|(_, placed)| {
                !self
                    .data
                    .rooms
                    .iter()
                    .any(|room| room.id == placed.tile.room && room.start.is_some())
            })
            .map(|(pos, _)| (area, pos))
            .filter(|&room| !self.house.spots_for(room, &[area]).is_empty())
            .collect()
    }

    /// Asks the active player which room of the floor to move.
    pub(super) fn start_rearranging(&mut self, area: Area) {
        if !self.floor_is_sealed(area) {
            return;
        }
        let rooms = self.movable_rooms(area);
        if rooms.is_empty() {
            return;
        }
        let mut options: Vec<(Choice, String)> = rooms
            .into_iter()
            .map(|(area, pos)| {
                let title = self.room_title(area, pos);
                (
                    Choice::RearrangeRoom(area, pos),
                    format!("{title} ({}, {})", pos.x, pos.y),
                )
            })
            .collect();
        options.sort_by(|a, b| a.1.cmp(&b.1));
        let mut asking = Attacking::blank();
        asking.ask(
            "No doorway is free on this floor: move a room to make one",
            options,
        );
        self.attacking = Some(asking);
    }

    /// Takes a choice of the rearrangement: the room, then the place for it.
    pub(super) fn rearrange_choose(
        &mut self,
        mut next: Attacking,
        choice: Choice,
        rng: &mut fastrand::Rng,
    ) {
        match choice {
            Choice::RearrangeRoom(area, pos) => {
                let options: Vec<(Choice, String)> = self
                    .house
                    .spots_for((area, pos), &[area])
                    .into_iter()
                    .map(|(area, spot, turns)| {
                        (
                            Choice::RearrangeTo(area, spot, turns),
                            format!("To ({}, {}), turned {}", spot.x, spot.y, turns),
                        )
                    })
                    .collect();
                next.moving = Some((area, pos));
                next.ask("Where does it go?", options);
                self.attacking = Some(next);
            }
            Choice::RearrangeTo(area, spot, turns) => {
                let Some(from) = next.moving else {
                    return;
                };
                self.attacking = None;
                match self
                    .house
                    .move_room(&self.data, from, (area, spot, turns), rng)
                {
                    Ok(changed) => self.moved_room(from, (area, spot), &changed, rng),
                    Err(error) => {
                        tracing::warn!(%error, "cannot move the room");
                        return;
                    }
                }
                // Until there is a doorway free the player goes on rearranging.
                if self.floor_is_sealed(area) {
                    self.start_rearranging(area);
                } else {
                    self.refresh_reach();
                    self.advance(rng);
                }
            }
            _ => {}
        }
    }
}
