//! A monster stuck in the basement with no way to reach the heroes: on the traitor's turn
//! they may search the room stack for the Stairs From Basement and put it next to an open
//! basement doorway. (Not when the haunt lets monsters explore.)

use data::Area;
use house::Placement;

use super::{Event, Game};

const STAIRS: &str = "stairs_from_basement";

impl Game {
    /// Whether the traitor may now search for the Stairs From Basement.
    pub fn basement_stuck(&self) -> bool {
        if !self.haunt_started()
            || !self.is_traitor(self.active)
            || !self.idle()
            || self.house.find(STAIRS).is_some()
            || self.house.stacked_areas(STAIRS).is_none()
        {
            return false;
        }
        let living: Vec<_> = self
            .monsters
            .iter()
            .filter(|each| !each.monster.dead)
            .collect();
        if living.iter().any(|each| each.kind.explores) {
            return false;
        }
        let heroes: Vec<_> = (0..self.party.len())
            .filter(|&index| !self.party[index].dead && !self.is_traitor(index))
            .map(|index| self.party[index].mob.destination())
            .collect();
        living
            .iter()
            .filter(|each| each.at.0 == Area::Basement)
            .any(|each| {
                let Some(from) = self.house.standable_cells(each.at.0, each.at.1).next() else {
                    return false;
                };
                heroes
                    .iter()
                    .all(|&hero| self.house.path(from, hero).is_none())
            })
    }

    /// Searches the room stack for the Stairs From Basement and puts it next to an open
    /// basement doorway. The stack is shuffled afterwards.
    pub fn place_basement_stairs(&mut self, rng: &mut fastrand::Rng) {
        if !self.basement_stuck() {
            return;
        }
        let Some(tile) = self.house.take_tile(STAIRS, rng) else {
            return;
        };
        let spots = self.house.spots_in(&tile, Area::Basement);
        let Some(&(pos, turns)) = spots.first() else {
            self.house.return_tile(tile);
            self.events.push(Event::Notice(
                "There is no open doorway in the basement to put the stairs by.".to_owned(),
            ));
            return;
        };
        let placement = Placement {
            area: Area::Basement,
            pos,
            turns,
        };
        match self.house.place_in(&self.data, &tile, placement, rng) {
            Ok(changed) => {
                self.made_again(&changed, rng);
                self.add_rules(Area::Basement, pos);
                self.events.push(Event::RoomPlaced {
                    area: Area::Basement,
                    pos,
                });
                self.refresh_reach();
            }
            Err(error) => {
                tracing::warn!(%error, "cannot put the stairs there");
                self.house.return_tile(tile);
            }
        }
    }
}
