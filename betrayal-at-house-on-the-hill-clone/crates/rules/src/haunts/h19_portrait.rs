//! Haunt 19, A Friend for the Ages.

use data::{Area, DamageKind, Stat};
use house::Pos;

use super::{Room, heroes_win, traitor_wins};
use crate::game::{FightReport, Foe, Game, HauntOption, HauntScript, Outcome, RollCard, RollDice};
use crate::haunt::Role;

const STORES: [&str; 7] = [
    "attic",
    "abandoned_room",
    "collapsed_room",
    "patio",
    "statuary_corridor",
    "storeroom",
    "wine_cellar",
];
const PAINT: &str = "paint";
const PORTRAIT: &str = "portrait";
const GALLERY: &str = "gallery";
const RUIN: &str = "destroy_paint";
const REPAINT: &str = "repaint";
const GAZE: &str = "portrait:gaze";
const HARM: &str = "portrait:harm";
const FRESH: &str = "portrait:repaint";

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Portrait {
    /// Cans not yet put down.
    spare: usize,
    stopped: bool,
}

impl Portrait {
    fn put_down(&mut self, game: &mut Game, at: Room) {
        if self.spare > 0 {
            self.spare -= 1;
            game.drop_at(at, PAINT);
        }
    }

    fn glance(game: &mut Game, member: usize) {
        if game.traitor() == Some(member) && game.room_id_of(member) == GALLERY {
            let card = RollCard::new(
                GAZE,
                member,
                "The portrait's gaze",
                RollDice::Trait(Stat::Sanity, 0),
            )
            .text("Roll Sanity: less than 4 and the portrait takes it out of you")
            .pass(4, "You look away", "The portrait takes its toll");
            game.roll_card(card);
        }
    }
}

impl HauntScript for Portrait {
    fn setup(&mut self, game: &mut Game, _rng: &mut fastrand::Rng) {
        let heroes = game.heroes();
        if let Some(traitor) = game.traitor() {
            for stat in Stat::ALL {
                game.party[traitor].stats.get_mut(stat).heal();
            }
            for point in 0..heroes.len() {
                let stat = Stat::ALL[point % Stat::ALL.len()];
                game.party[traitor].stats.get_mut(stat).adjust(1);
            }
            game.add_state(traitor, PORTRAIT);
        }
        self.spare = heroes.len() + 2;
        // The rooms farthest from everyone first.
        let mut stores: Vec<(u32, Room)> = game
            .found(&STORES)
            .into_iter()
            .map(|room| {
                let closest = (0..game.party.len())
                    .filter_map(|each| game.room_of(each))
                    .filter_map(|at| game.rooms_between(at, room))
                    .min()
                    .unwrap_or(u32::MAX);
                (closest, room)
            })
            .collect();
        stores.sort_by_key(|&(distance, _)| std::cmp::Reverse(distance));
        for (_, at) in stores {
            self.put_down(game, at);
        }
    }

    fn on_room_discovered(
        &mut self,
        game: &mut Game,
        area: Area,
        pos: Pos,
        _rng: &mut fastrand::Rng,
    ) {
        if STORES.contains(&game.room_name(area, pos).as_str()) {
            self.put_down(game, (area, pos));
        }
    }

    fn on_item_gained(&mut self, game: &mut Game, member: usize, item: &str) {
        if item == PAINT && game.held(member, PAINT) > 1 {
            game.take_item(member, PAINT);
            if let Some(at) = game.room_of(member) {
                game.drop_at(at, PAINT);
            }
        }
    }

    fn on_enter_room(
        &mut self,
        game: &mut Game,
        member: usize,
        _area: Area,
        _pos: Pos,
        _rng: &mut fastrand::Rng,
    ) {
        Self::glance(game, member);
    }

    fn turn_start(
        &mut self,
        game: &mut Game,
        member: usize,
        _role: Role,
        _rng: &mut fastrand::Rng,
    ) {
        Self::glance(game, member);
    }

    /// Only the Amulet gets past the portrait.
    fn fought(&mut self, game: &mut Game, fight: &FightReport, _rng: &mut fastrand::Rng) -> bool {
        match (fight.winner, fight.loser) {
            (Foe::Explorer(hero), Foe::Explorer(traitor))
                if game.traitor() == Some(traitor) && game.held(hero, "amulet_of_the_ages") > 0 =>
            {
                game.remove_state(traitor, PORTRAIT);
                game.damage(traitor, DamageKind::Physical, fight.margin);
                true
            }
            _ => false,
        }
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        if game.held(member, PAINT) == 0 {
            return Vec::new();
        }
        if game.role(member) != Role::Hero {
            if game.attacked {
                return Vec::new();
            }
            vec![HauntOption::new(RUIN, "Destroy the paint")]
        } else if game.room_id_of(member) == GALLERY && !game.acted(REPAINT) {
            vec![HauntOption::new(
                REPAINT,
                "Repaint the portrait (Knowledge 4+)",
            )]
        } else {
            Vec::new()
        }
    }

    fn rolled(
        &mut self,
        game: &mut Game,
        key: &str,
        row: usize,
        total: u32,
        member: usize,
        _rng: &mut fastrand::Rng,
    ) {
        match key {
            GAZE if row == 1 => {
                // The portrait cannot take this for them.
                let card = RollCard::new(HARM, member, "The portrait's toll", RollDice::Fixed(1))
                    .text("Roll 1 die: that much Sanity is lost")
                    .total();
                game.roll_card_first(card);
            }
            HARM => {
                let harm = i32::try_from(total).unwrap_or(0);
                game.party[member].stats.get_mut(Stat::Sanity).adjust(-harm);
                game.bury();
            }
            FRESH if row == 0 && game.take_item(member, PAINT) => {
                game.change_counter("painted", 1);
                game.check_outcome();
            }
            _ => {}
        }
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, _rng: &mut fastrand::Rng) {
        match id {
            RUIN => {
                if game.take_item(member, PAINT) {
                    game.attacked = true;
                    game.change_counter("destroyed", 1);
                    game.check_outcome();
                }
            }
            REPAINT => {
                let card = RollCard::new(
                    FRESH,
                    member,
                    "Repaint the portrait",
                    RollDice::Trait(Stat::Knowledge, 0),
                )
                .text("Roll Knowledge: 4 or more repaints it with a can of paint")
                .pass(4, "The portrait is repainted", "The paint goes wrong");
                game.roll_card(card);
            }
            _ => {}
        }
    }

    fn on_death(&mut self, game: &mut Game, member: usize) {
        self.stopped |= game.traitor() == Some(member);
    }

    fn check_win(&mut self, game: &Game) -> Option<Outcome> {
        let began = game.rt.as_ref().map_or(0, |rt| rt.heroes_at_start);
        let began = i64::try_from(began).unwrap_or(0);
        if self.stopped {
            Some(heroes_win("the traitor is dead"))
        } else if began > 0 && game.counter("painted") >= began {
            Some(heroes_win("the portrait is repainted"))
        } else if game.counter("destroyed") >= 3 {
            Some(traitor_wins("the paint is ruined"))
        } else {
            None
        }
    }
}
