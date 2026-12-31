//! Haunt 14, The Stars Are Right.

use super::{Room, heroes_win};
use crate::game::{Game, HauntOption, HauntScript, Outcome};
use crate::haunt::Role;

/// Where the paint is kept, in the order the cans go out.
const STORES: [&str; 6] = [
    "kitchen",
    "larder",
    "junk_room",
    "storeroom",
    "research_laboratory",
    "attic",
];
const CHAMBER: &str = "pentagram_chamber";
const PAINT: &str = "paint";
const REMAINS: &str = "remains";
const THROW: &str = "throw_paint";
const STORE: &str = "place_store:";
const OFFER: &str = "sacrifice:";

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Stars {
    begun: bool,
}

impl Stars {
    fn points(id: &str) -> i64 {
        match id {
            REMAINS => 4,
            "girl" | "madman" | "dog" => 2,
            _ => 1,
        }
    }

    /// What the Cultists in the Chamber carry is given up.
    fn offer_carried(game: &mut Game, token: u32) {
        let chamber = game.house.find(CHAMBER);
        let Some(each) = game.monsters.iter_mut().find(|e| e.monster.token == token) else {
            return;
        };
        if Some(each.at) == chamber {
            let points: i64 = each.carried.iter().map(|item| Self::points(&item.id)).sum();
            each.carried.clear();
            if points > 0 {
                game.change_counter("sacrifice", points);
                game.check_outcome();
            }
        } else {
            // Paint is not for them.
            let at = each.at;
            let paint = each.carried.iter().filter(|item| item.id == PAINT).count();
            each.carried.retain(|item| item.id != PAINT);
            for _ in 0..paint {
                game.drop_at(at, PAINT);
            }
        }
    }

    /// One can in each store in turn, round again if there are more cans than stores.
    fn hand_out(game: &mut Game, stores: &[Room]) {
        for can in 0..game.party.len() {
            if let Some(&at) = stores.get(can % stores.len().max(1)) {
                game.drop_at(at, PAINT);
            }
        }
    }

    fn by_the_chamber(game: &Game, member: usize) -> bool {
        let (Some(at), Some(chamber)) = (game.room_of(member), game.house.find(CHAMBER)) else {
            return false;
        };
        game.rooms_beside(at, false).contains(&chamber)
    }
}

impl HauntScript for Stars {
    fn setup(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        if let Some((area, pos)) = game.build_room(CHAMBER, rng) {
            let count = u32::try_from(game.party.len().saturating_sub(1)).unwrap_or(0);
            game.spawn_haunt_monster("cultist", area, pos, count);
        }
        let mut stores: Vec<Room> = game.found(&STORES);
        if stores.is_empty() {
            // A hero searches the stack for one of them and puts it in play where they like.
            let chooser = game.hero_chooser();
            let mut asked = false;
            let mut options: Vec<&str> = STORES.to_vec();
            rng.shuffle(&mut options);
            for room in options {
                let prompt = format!("Where does the {} go?", room.replace('_', " "));
                if game.ask_build(chooser, &format!("{STORE}{room}"), &prompt, room, None, rng) {
                    asked = true;
                    break;
                }
            }
            if !asked {
                stores.extend(STORES.iter().find_map(|room| game.build_room(room, rng)));
            }
        }
        Self::hand_out(game, &stores);
        self.begun = true;
    }

    fn picked(
        &mut self,
        game: &mut Game,
        key: &str,
        at: Room,
        _member: usize,
        rng: &mut fastrand::Rng,
    ) {
        if let Some(room) = key.strip_prefix(STORE)
            && game.build_room_at(room, at, rng)
        {
            Self::hand_out(game, &[at]);
        }
    }

    fn monster_turn(&mut self, game: &mut Game, token: u32, _rng: &mut fastrand::Rng) {
        Self::offer_carried(game, token);
    }

    fn monster_moved(&mut self, game: &mut Game, token: u32, _rng: &mut fastrand::Rng) {
        Self::offer_carried(game, token);
    }

    fn on_death(&mut self, game: &mut Game, member: usize) {
        if self.begun
            && let Some(at) = game.room_of(member)
        {
            game.drop_at(at, REMAINS);
        }
    }

    /// Nobody carries two cans, and the traitor none.
    fn on_item_gained(&mut self, game: &mut Game, member: usize, item: &str) {
        if item == PAINT && (game.role(member) != Role::Hero || game.held(member, PAINT) > 1) {
            game.take_item(member, PAINT);
            if let Some(at) = game.room_of(member) {
                game.drop_at(at, PAINT);
            }
        }
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        let mut actions = Vec::new();
        if game.role(member) == Role::Hero {
            if game.held(member, PAINT) > 0
                && game.moves_left > 0
                && Self::by_the_chamber(game, member)
            {
                actions.push(HauntOption::new(THROW, "Throw the paint in (1 move)"));
            }
        } else if game.room_id_of(member) == CHAMBER {
            for item in game.party[member].inventory.items() {
                if item.tradable {
                    let label = format!("Sacrifice the {}", item.name);
                    actions.push(HauntOption::new(format!("{OFFER}{}", item.id), label));
                }
            }
        }
        actions
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, _rng: &mut fastrand::Rng) {
        if id == THROW {
            if game.take_item(member, PAINT) {
                game.moves_left = game.moves_left.saturating_sub(1);
                game.change_counter("thrown", 1);
                game.check_outcome();
            }
        } else if let Some(item) = id.strip_prefix(OFFER)
            && game.take_item(member, item)
        {
            game.change_counter("sacrifice", Self::points(item));
            game.check_outcome();
        }
    }

    fn check_win(&mut self, game: &Game) -> Option<Outcome> {
        // Painting it over beats the last sacrifice.
        let players = i64::try_from(game.party.len()).unwrap_or(0);
        (game.counter("thrown") >= players).then(|| heroes_win("the pentagram is desecrated"))
    }
}
