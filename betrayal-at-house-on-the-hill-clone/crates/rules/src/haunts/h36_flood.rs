//! Haunt 36, Better with Friends.

use data::{Area, Stat};
use house::Pos;

use super::{heroes_win, traitor_wins};
use crate::game::{Game, HauntOption, HauntScript, Outcome, RollCard, RollDice};
use crate::haunt::Role;

const BOAT: &str = "rowboat_item";
const ROOFS: [&str; 2] = ["balcony", "tower"];
const BAIL: &str = "cast_medallion";
const HOLE: &str = "hole_boat";
/// The blows it takes before the one that sinks it.
const HULL: i64 = 4;

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Flood {
    launched: bool,
}

impl Flood {
    /// How deep the water is on the floor: none, partly or wholly under.
    fn depth(game: &Game, area: Area) -> u32 {
        let level = match area {
            Area::Basement => 0,
            Area::GroundFloor => 2,
            Area::SecondFloor => 4,
        };
        u32::try_from((game.counter("turn") - level).clamp(0, 2)).unwrap_or(0)
    }

    fn launch(&mut self, game: &mut Game) {
        if !self.launched
            && let Some(at) = game.house.find("attic")
        {
            self.launched = true;
            game.drop_at(at, BOAT);
        }
    }

    fn boat_room(game: &Game) -> Option<(Area, Pos)> {
        game.holder_of(BOAT)
            .and_then(|holder| game.room_of(holder))
            .or_else(|| {
                game.open_rooms()
                    .into_iter()
                    .map(|room| (room.1, room.2))
                    .find(|at| game.floors.pile(at).iter().any(|item| item.id == BOAT))
            })
    }
}

impl HauntScript for Flood {
    fn setup(&mut self, game: &mut Game, _rng: &mut fastrand::Rng) {
        self.launch(game);
    }

    fn on_room_discovered(
        &mut self,
        game: &mut Game,
        _area: Area,
        _pos: Pos,
        _rng: &mut fastrand::Rng,
    ) {
        self.launch(game);
    }

    fn turn_start(
        &mut self,
        game: &mut Game,
        member: usize,
        _role: Role,
        _rng: &mut fastrand::Rng,
    ) {
        let depth = game.room_of(member).map_or(0, |at| Self::depth(game, at.0));
        if depth == 0 {
            return;
        }
        game.moves_left = game.moves_left.saturating_sub(2 * depth).max(1);
        if depth == 2 {
            // Nothing wards this off.
            for _ in 0..2 {
                let stats = &mut game.party[member].stats;
                let stat = if stats.get(Stat::Might).value() >= stats.get(Stat::Speed).value() {
                    Stat::Might
                } else {
                    Stat::Speed
                };
                stats.get_mut(stat).adjust(-1);
            }
            game.bury();
        }
    }

    fn turn_end(&mut self, game: &mut Game, member: usize, _role: Role, _rng: &mut fastrand::Rng) {
        if game.traitor() != Some(member) {
            return;
        }
        if game.counter("halt") > 0 {
            game.set_counter("halt", 0);
        } else {
            game.change_counter("turn", 1);
        }
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        let mut actions = Vec::new();
        let here = game.room_of(member);
        if game.role(member) == Role::Hero {
            let wet = here.is_some_and(|at| Self::depth(game, at.0) > 0);
            if wet && game.held(member, "medallion") > 0 {
                actions.push(HauntOption::new(BAIL, "Cast the Medallion into the water"));
            }
        } else if here.is_some() && here == Self::boat_room(game) && !game.attacked {
            actions.push(HauntOption::new(HOLE, "Hole the Rowboat (Might 3+)"));
        }
        actions
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, _rng: &mut fastrand::Rng) {
        if id == BAIL && game.take_item(member, "medallion") {
            game.set_counter("halt", 1);
        } else if id == HOLE {
            game.attacked = true;
            game.roll_card(
                RollCard::new(
                    HOLE,
                    member,
                    "Hole the Rowboat",
                    RollDice::Trait(Stat::Might, 0),
                )
                .text("A Might roll of 3+ stoves in the Rowboat a little more.")
                .pass(3, "The Rowboat is holed", "The Rowboat holds"),
            );
        }
    }

    fn rolled(
        &mut self,
        game: &mut Game,
        key: &str,
        row: usize,
        _total: u32,
        _member: usize,
        _rng: &mut fastrand::Rng,
    ) {
        if key == HOLE && row == 0 && game.change_counter("damage", 1) > HULL {
            game.finish(traitor_wins("the Rowboat is stove in"));
        }
    }

    fn check_win(&mut self, game: &Game) -> Option<Outcome> {
        let began = game.rt.as_ref().map_or(0, |rt| rt.heroes_at_start);
        let heroes = game.heroes();
        if (began - heroes.len().min(began)) * 2 > began {
            return Some(traitor_wins("most of the heroes have drowned"));
        }
        let boat = Self::boat_room(game)?;
        let aboard = ROOFS.contains(&game.room_name(boat.0, boat.1).as_str())
            && !heroes.is_empty()
            && heroes.iter().all(|&hero| game.room_of(hero) == Some(boat));
        aboard.then(|| heroes_win("the heroes row away"))
    }
}
