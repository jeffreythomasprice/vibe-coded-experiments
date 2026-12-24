//! Haunt 35, Small Change. The Toy Airplane carries its pilot and passengers as they walk;
//! its own speed and crashes are left out.

use data::{Area, CardKind, Stat};
use house::Pos;

use super::{Room, heroes_win, traitor_wins};
use crate::game::{FightReport, Foe, Game, HauntOption, HauntScript, Outcome};
use crate::haunt::Role;
use crate::monsters::Mover;

const SHELVES: [&str; 5] = [
    "bedroom",
    "master_bedroom",
    "storeroom",
    "attic",
    "game_room",
];
/// The ways out besides the windows.
const OUT: [&str; 5] = ["balcony", "gardens", "graveyard", "patio", "tower"];
const PLANE: &str = "plane_token";
const CAUGHT: &str = "caught";
const ABOARD: &str = "aboard";
const SEARCH: &str = "find_plane";
const START: &str = "start_plane";
const BOARD: &str = "board_plane";
const FLY_OUT: &str = "fly_out";
const STRUGGLE: &str = "struggle";

#[derive(Default)]
pub(super) struct Small {
    /// Which Cat has whom, and whether they have had their chance.
    caught: Vec<(u32, usize, bool)>,
    pilot: Option<usize>,
    /// Heroes the Cats have eaten.
    eaten: usize,
}

impl Small {
    fn plane(game: &Game) -> Option<Room> {
        game.tokens
            .iter()
            .find(|(_, tokens)| tokens.iter().any(|token| token == PLANE))
            .map(|(&at, _)| at)
    }

    fn move_plane(game: &mut Game, to: Room) {
        for tokens in game.tokens.values_mut() {
            tokens.retain(|token| token != PLANE);
        }
        game.tokens.entry(to).or_default().push(PLANE.to_owned());
    }

    fn set_cat(game: &mut Game, cat: u32, holding: bool) {
        if let Some(each) = game.monsters.iter_mut().find(|e| e.monster.token == cat) {
            each.kind.attacks = !holding;
            each.kind.mover = if holding {
                Mover::Nobody
            } else {
                Mover::Traitor
            };
        }
    }

    fn release(&mut self, game: &mut Game, member: usize) {
        if let Some(place) = self.caught.iter().position(|&(_, held, _)| held == member) {
            let (cat, ..) = self.caught.remove(place);
            game.remove_state(member, CAUGHT);
            Self::set_cat(game, cat, false);
        }
    }

    fn way_out(game: &Game, at: Room) -> bool {
        OUT.contains(&game.room_name(at.0, at.1).as_str())
            || game
                .house
                .board(at.0)
                .is_some_and(|board| board.has_outside_window(at.1))
    }

    /// At least half of those who began as heroes are aboard, and no living one is not.
    fn may_leave(game: &Game) -> bool {
        let aboard = game.in_state(ABOARD).len();
        let began = game.rt.as_ref().map_or(0, |rt| rt.heroes_at_start);
        aboard >= began.div_ceil(2) && game.heroes().iter().all(|&h| game.has_state(h, ABOARD))
    }
}

impl HauntScript for Small {
    fn setup(&mut self, game: &mut Game, _rng: &mut fastrand::Rng) {
        for hero in game.heroes() {
            game.add_state(hero, "small");
        }
        if let Some((area, pos)) = game.house.find("entrance_hall") {
            game.spawn_haunt_monster("cat", area, pos, 1);
        }
        let room = game.haunt.as_ref().map(|haunt| haunt.room.clone());
        if game.party.len() >= 5
            && let Some((area, pos)) = room.and_then(|room| game.house.find(&room))
        {
            game.spawn_haunt_monster("cat", area, pos, 1);
        }
    }

    /// Each doorway counts as a space.
    fn speed(&self, game: &Game, member: usize, speed: u32) -> u32 {
        if game.has_state(member, "small") && speed > 0 {
            (speed / 2).max(1)
        } else {
            speed
        }
    }

    fn before_draw(
        &mut self,
        game: &mut Game,
        member: usize,
        _kind: CardKind,
        _rng: &mut fastrand::Rng,
    ) -> bool {
        if game.role(member) != Role::Hero {
            return false;
        }
        game.end_turn_soon();
        true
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
            (Foe::Explorer(member), Foe::Explorer(_)) => game.role(member) == Role::Hero,
            (Foe::Monster(_), Foe::Explorer(member)) => {
                !game.has_state(member, CAUGHT) && !game.has_state(member, ABOARD)
            }
            _ => true,
        }
    }

    fn fought(&mut self, game: &mut Game, fight: &FightReport, _rng: &mut fastrand::Rng) -> bool {
        match (fight.winner, fight.loser) {
            (Foe::Monster(cat), Foe::Explorer(victim)) => {
                self.caught.push((cat, victim, false));
                game.add_state(victim, CAUGHT);
                Self::set_cat(game, cat, true);
                game.notice(format!("The Cat has {}", game.name_of(victim)));
                true
            }
            (Foe::Explorer(_), Foe::Monster(cat)) => {
                let held = self.caught.iter().find(|&&(c, ..)| c == cat).map(|c| c.1);
                if let Some(member) = held {
                    self.release(game, member);
                }
                game.stun_monster(cat);
                true
            }
            _ => false,
        }
    }

    fn turn_start(
        &mut self,
        game: &mut Game,
        member: usize,
        _role: Role,
        _rng: &mut fastrand::Rng,
    ) {
        if game.has_state(member, CAUGHT) {
            game.ask(
                member,
                STRUGGLE,
                "The Cat has you. What do you struggle with?",
                Stat::ALL
                    .iter()
                    .map(|stat| stat.name().to_owned())
                    .collect(),
            );
        }
    }

    fn chose(
        &mut self,
        game: &mut Game,
        key: &str,
        option: usize,
        member: usize,
        rng: &mut fastrand::Rng,
    ) {
        if key != STRUGGLE {
            return;
        }
        let Some(held) = self.caught.iter_mut().find(|held| held.1 == member) else {
            return;
        };
        held.2 = true;
        let cat = held.0;
        let stat = Stat::ALL[option.min(Stat::ALL.len() - 1)];
        let dice = game
            .monsters
            .iter()
            .find(|each| each.monster.token == cat)
            .and_then(|each| each.kind.stat(stat))
            .unwrap_or(0);
        if game.trait_roll(member, stat, 0, rng) > game.dice_roll(dice, rng) {
            self.release(game, member);
        } else {
            game.end_turn_soon();
        }
    }

    /// The Cat swallows whom it still has after their chance.
    fn monster_turn(&mut self, game: &mut Game, token: u32, _rng: &mut fastrand::Rng) {
        let held = self
            .caught
            .iter()
            .position(|&(cat, _, tried)| cat == token && tried);
        if let Some(place) = held {
            let (cat, member, _) = self.caught.remove(place);
            self.eaten += 1;
            game.notice(format!("The Cat swallows {}", game.name_of(member)));
            game.kill(member);
            Self::set_cat(game, cat, false);
        }
    }

    fn on_enter_room(
        &mut self,
        game: &mut Game,
        member: usize,
        area: Area,
        pos: Pos,
        rng: &mut fastrand::Rng,
    ) {
        if self.pilot != Some(member) || !game.has_state(member, ABOARD) {
            return;
        }
        Self::move_plane(game, (area, pos));
        for passenger in game.in_state(ABOARD) {
            if passenger != member {
                game.place_explorer(passenger, (area, pos), rng);
            }
        }
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        let mut actions = Vec::new();
        if game.role(member) != Role::Hero || game.has_state(member, CAUGHT) {
            return actions;
        }
        let here = game.room_of(member);
        match Self::plane(game) {
            None => {
                if SHELVES.contains(&game.room_id_of(member).as_str()) && !game.acted(SEARCH) {
                    actions.push(HauntOption::new(
                        SEARCH,
                        "Search for the plane (Knowledge 3+)",
                    ));
                }
            }
            Some(plane) if here == Some(plane) => {
                if self.pilot.is_none() && !game.acted(START) {
                    actions.push(HauntOption::new(START, "Start the plane (Knowledge 4+)"));
                } else if self.pilot.is_some() && !game.has_state(member, ABOARD) {
                    actions.push(HauntOption::new(BOARD, "Climb aboard"));
                }
                if game.has_state(member, ABOARD)
                    && Self::way_out(game, plane)
                    && game.moves_left > 0
                    && Self::may_leave(game)
                {
                    actions.push(HauntOption::new(FLY_OUT, "Fly out of the house"));
                }
            }
            Some(_) => {}
        }
        actions
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, rng: &mut fastrand::Rng) {
        match id {
            SEARCH => {
                if game.trait_roll(member, Stat::Knowledge, 0, rng) >= 3
                    && let Some(at) = game.room_of(member)
                {
                    Self::move_plane(game, at);
                    game.notice("The Toy Airplane is here");
                }
            }
            START => {
                if game.trait_roll(member, Stat::Knowledge, 0, rng) >= 4 {
                    self.pilot = Some(member);
                    game.add_state(member, ABOARD);
                }
            }
            BOARD => game.add_state(member, ABOARD),
            FLY_OUT => game.finish(heroes_win("the heroes fly away")),
            _ => {}
        }
    }

    fn on_death(&mut self, game: &mut Game, member: usize) {
        self.release(game, member);
        if self.pilot == Some(member) {
            self.pilot = None;
        }
    }

    fn check_win(&mut self, game: &Game) -> Option<Outcome> {
        let began = game.rt.as_ref().map_or(0, |rt| rt.heroes_at_start);
        (self.eaten > began / 2).then(|| traitor_wins("the Cats have eaten too many"))
    }
}
