//! Haunt 35, Small Change. The Toy Airplane stays on the ground the turn it is started,
//! and from the pilot's next turn flies at its own speed, carrying those in it.

use data::{Area, CardKind, Stat};
use house::Pos;

use super::{Room, heroes_win, traitor_wins};
use crate::game::{FightReport, Foe, Game, HauntOption, HauntScript, Outcome, RollCard, RollDice};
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
/// Those aboard who cannot move themselves: all but a pilot in the air.
const RIDING: &str = "riding";
const PICK_UP: &str = "pick_up:";
const CLIMB_OUT: &str = "leave_plane";
const DOWN: &str = "fly_down";
const UP: &str = "fly_up";
const SWAT: &str = "swat_plane";
/// Where the plane can go through the floor, and back.
const SHAFTS: [(&str, &str); 2] = [
    ("collapsed_room", "basement_landing"),
    ("gallery", "ballroom"),
];
/// What is too big to matter to anyone so small.
const TOO_BIG: [&str; 5] = [
    "collapsed_room",
    "mystic_elevator",
    "gallery",
    "gymnasium",
    "vault",
];
const PLANE_SPEED: u32 = 5;
const BAT: &str = "bat_plane:";
const STRUGGLE_MINE: &str = "struggle_mine:";
const STRUGGLE_CAT: &str = "struggle_cat:";
const FIND_ROLL: &str = "find_plane_roll:";
const START_ROLL: &str = "start_plane_roll:";
const SWAT_ROLL: &str = "swat_plane_roll:";
const GRAB: &str = "grab:";

/// A hero's struggle against the Cat that holds them.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Struggle {
    member: usize,
    /// The dice the Cat rolls; none if it has none.
    cat: u32,
    /// What the hero rolled, once they have.
    mine: Option<u32>,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Small {
    /// Which Cat has whom, and whether they have had their chance.
    caught: Vec<(u32, usize, bool)>,
    pilot: Option<usize>,
    flying: bool,
    /// Cats that have had their swipe at the plane this turn.
    batted: Vec<u32>,
    /// Heroes the Cats have eaten.
    eaten: usize,
    struggles: Vec<Struggle>,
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

    /// Whether the member is in the air.
    fn aloft(&self, game: &Game, member: usize) -> bool {
        self.flying && game.has_state(member, ABOARD)
    }

    fn board(game: &mut Game, member: usize) {
        game.add_state(member, ABOARD);
        game.add_state(member, RIDING);
    }

    fn unboard(game: &mut Game, member: usize) {
        game.remove_state(member, ABOARD);
        game.remove_state(member, RIDING);
    }

    /// The plane comes down, and everyone in it is left standing where it lies.
    fn crash(&mut self, game: &mut Game) {
        self.flying = false;
        self.pilot = None;
        for member in 0..game.party.len() {
            Self::unboard(game, member);
        }
        game.notice("The Toy Airplane is on the ground");
    }

    /// Takes the plane, and everyone in it, to another room.
    fn carry(&self, game: &mut Game, to: Room, rng: &mut fastrand::Rng) {
        Self::move_plane(game, to);
        for passenger in game.in_state(ABOARD) {
            if game.room_of(passenger) != Some(to) {
                game.place_explorer(passenger, to, rng);
            }
        }
    }

    /// Whether the explorer has something that reaches to or from the air.
    fn reaches(game: &Game, member: usize) -> bool {
        game.held(member, "revolver") > 0 || game.held(member, "ring") > 0
    }

    /// A Cat in the plane's room tries to bat it out of the air, once a turn.
    fn bat(&mut self, game: &mut Game, cat: u32) {
        let holding = self.caught.iter().any(|&(one, ..)| one == cat);
        let there = game.monster_room(cat);
        if !self.flying || holding || self.batted.contains(&cat) || there != Self::plane(game) {
            return;
        }
        let Some(speed) = game
            .monsters
            .iter()
            .find(|each| each.monster.token == cat && !each.monster.stunned)
            .and_then(|each| each.kind.stat(Stat::Speed))
        else {
            return;
        };
        self.batted.push(cat);
        if speed == 0 {
            return;
        }
        game.roll_card(
            RollCard::new(
                format!("{BAT}{cat}"),
                game.villain_roller(),
                "The Cat swats the plane",
                RollDice::Fixed(speed),
            )
            .text("The Cat rolls its Speed in dice. 7+ knocks the Toy Airplane out of the air.")
            .pass(7, "The plane is knocked down", "The Cat misses"),
        );
    }

    /// The struggle is settled once both have rolled.
    fn struggled(&mut self, game: &mut Game, member: usize, cat: u32) {
        let mine = self
            .struggles
            .iter()
            .find(|each| each.member == member)
            .and_then(|each| each.mine)
            .unwrap_or(0);
        self.struggles.retain(|each| each.member != member);
        if mine > cat {
            self.release(game, member);
            game.note_card("They wriggle free");
        } else {
            game.end_turn_soon();
            game.note_card("The Cat holds on");
        }
    }

    /// Where the plane can go through the floor from this room.
    fn shaft(game: &Game, at: Room) -> Option<(&'static str, Room)> {
        let here = game.room_name(at.0, at.1);
        SHAFTS.iter().find_map(|&(top, bottom)| {
            if here == top {
                Some((DOWN, game.house.find(bottom)?))
            } else if here == bottom {
                Some((UP, game.house.find(top)?))
            } else {
                None
            }
        })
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
        // The traitor shrinks with everyone else.
        for member in 0..game.party.len() {
            game.add_state(member, "small");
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

    /// A pilot in the air moves at the plane's speed.
    fn speed(&self, game: &Game, member: usize, speed: u32) -> u32 {
        if self.pilot == Some(member) && self.aloft(game, member) {
            PLANE_SPEED
        } else {
            speed
        }
    }

    /// Each doorway counts as a space, so a room is two of them.
    fn step_surcharge(&self, game: &Game, member: usize, _at: Room) -> u32 {
        u32::from(game.has_state(member, "small"))
    }

    fn monster_steps(&self, _game: &Game, _token: u32, steps: u32) -> u32 {
        if steps > 0 { (steps / 2).max(1) } else { 0 }
    }

    fn stairs_roll(&self, game: &Game, member: usize) -> Option<(Stat, u32)> {
        (game.has_state(member, "small") && !self.aloft(game, member)).then_some((Stat::Might, 3))
    }

    fn ignores_room(&self, game: &Game, member: usize, room: &str) -> bool {
        (game.has_state(member, "small") && TOO_BIG.contains(&room))
            || (self.aloft(game, member) && room == "chasm")
    }

    fn weapon_allowed(&self, game: &Game, foe: Foe, weapon: Option<&str>) -> bool {
        let aloft = self.aloft(game, game.active)
            || matches!(foe, Foe::Explorer(member) if self.aloft(game, member));
        !aloft || weapon.is_some_and(|weapon| ["revolver", "ring"].contains(&weapon))
    }

    fn before_draw(
        &mut self,
        game: &mut Game,
        member: usize,
        _kind: CardKind,
        _rng: &mut fastrand::Rng,
    ) -> bool {
        if !game.has_state(member, "small") {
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
            (Foe::Explorer(member), Foe::Explorer(other)) => {
                game.role(member) == Role::Hero
                    && (!(self.aloft(game, member) || self.aloft(game, other))
                        || Self::reaches(game, member))
            }
            (Foe::Explorer(member), Foe::Monster(_)) => {
                !self.aloft(game, member) || Self::reaches(game, member)
            }
            (Foe::Monster(_), Foe::Explorer(member)) => {
                !game.has_state(member, CAUGHT) && !self.aloft(game, member)
            }
            _ => true,
        }
    }

    fn fought(&mut self, game: &mut Game, fight: &FightReport, _rng: &mut fastrand::Rng) -> bool {
        match (fight.winner, fight.loser) {
            (Foe::Monster(cat), Foe::Explorer(victim)) => {
                self.caught.push((cat, victim, false));
                game.add_state(victim, CAUGHT);
                if self.pilot == Some(victim) {
                    self.crash(game);
                }
                Self::unboard(game, victim);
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
        if self.pilot == Some(member) {
            if !self.flying {
                self.flying = true;
                game.remove_state(member, RIDING);
                game.notice("The Toy Airplane takes off");
            }
            game.refresh_reach();
        }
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
        _rng: &mut fastrand::Rng,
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
        self.struggles.retain(|each| each.member != member);
        self.struggles.push(Struggle {
            member,
            cat: dice,
            mine: None,
        });
        game.roll_card(
            RollCard::new(
                format!("{STRUGGLE_MINE}{member}"),
                member,
                "Struggle with the Cat",
                RollDice::Trait(stat, 0),
            )
            .text("Roll more than the Cat does to get free.")
            .total(),
        );
        if dice > 0 {
            game.roll_card(
                RollCard::new(
                    format!("{STRUGGLE_CAT}{member}"),
                    game.villain_roller(),
                    "The Cat holds on",
                    RollDice::Fixed(dice),
                )
                .text("The Cat's roll against yours.")
                .total(),
            );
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
        let seat = |prefix: &str| {
            key.strip_prefix(prefix)
                .and_then(|s| s.parse::<usize>().ok())
        };
        if key.starts_with(BAT) {
            if row == 0 {
                self.crash(game);
            }
        } else if let Some(each) = seat(STRUGGLE_MINE) {
            let Some(place) = self.struggles.iter().position(|s| s.member == each) else {
                return;
            };
            self.struggles[place].mine = Some(total);
            if self.struggles[place].cat == 0 {
                self.struggled(game, each, 0);
            }
        } else if let Some(each) = seat(STRUGGLE_CAT) {
            self.struggled(game, each, total);
        } else if key.starts_with(FIND_ROLL) {
            if row == 0
                && let Some(at) = game.room_of(member)
            {
                Self::move_plane(game, at);
                game.note_card("The Toy Airplane is here");
            } else {
                game.note_card("The plane is not here");
            }
        } else if key.starts_with(START_ROLL) {
            if row == 0 {
                self.pilot = Some(member);
                Self::board(game, member);
                game.note_card("The engine whirs");
            } else {
                game.note_card("It will not start");
            }
        } else if key.starts_with(SWAT_ROLL) {
            if row == 0 {
                self.crash(game);
            }
        } else if let Some(hero) = seat(GRAB) {
            match row {
                0 => {
                    Self::board(game, hero);
                    game.note_card("The grab holds");
                }
                1 => game.note_card("The grab misses"),
                _ => self.crash(game),
            }
        }
    }

    /// The Cat swallows whom it still has after their chance.
    fn monster_moved(&mut self, game: &mut Game, token: u32, _rng: &mut fastrand::Rng) {
        self.bat(game, token);
    }

    fn monster_turn(&mut self, game: &mut Game, token: u32, _rng: &mut fastrand::Rng) {
        self.batted.retain(|&cat| cat != token);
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
        self.bat(game, token);
    }

    fn on_enter_room(
        &mut self,
        game: &mut Game,
        member: usize,
        area: Area,
        pos: Pos,
        rng: &mut fastrand::Rng,
    ) {
        if self.pilot == Some(member) && self.aloft(game, member) {
            self.carry(game, (area, pos), rng);
        }
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        let mut actions = Vec::new();
        if game.has_state(member, CAUGHT) {
            return actions;
        }
        let here = game.room_of(member);
        if game.role(member) != Role::Hero {
            if self.flying && here == Self::plane(game) && !game.attacked {
                actions.push(HauntOption::new(SWAT, "Knock the plane down (Speed 5+)"));
            }
            return actions;
        }
        let aboard = game.has_state(member, ABOARD);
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
                if self.pilot.is_none() {
                    if !game.acted(START) {
                        actions.push(HauntOption::new(START, "Start the plane (Knowledge 4+)"));
                    }
                } else if !self.flying && !aboard {
                    actions.push(HauntOption::new(BOARD, "Climb aboard"));
                }
                if aboard && !self.flying {
                    actions.push(HauntOption::new(CLIMB_OUT, "Climb out"));
                }
                if self.pilot != Some(member) || !self.flying || game.moves_left == 0 {
                    return actions;
                }
                for hero in game.heroes() {
                    if !game.has_state(hero, ABOARD)
                        && !game.has_state(hero, CAUGHT)
                        && game.room_of(hero) == Some(plane)
                    {
                        actions.push(HauntOption::new(
                            format!("{PICK_UP}{hero}"),
                            format!("Pick up {} (Speed 4+)", game.name_of(hero)),
                        ));
                    }
                }
                match Self::shaft(game, plane) {
                    Some((DOWN, _)) => actions.push(HauntOption::new(DOWN, "Fly down")),
                    Some((id, _)) => actions.push(HauntOption::new(id, "Fly up")),
                    None => {}
                }
                if Self::way_out(game, plane) && Self::may_leave(game) {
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
                game.roll_card(
                    RollCard::new(
                        format!("{FIND_ROLL}{member}"),
                        member,
                        "Search for the plane",
                        RollDice::Trait(Stat::Knowledge, 0),
                    )
                    .text("A roll of 3+ finds the Toy Airplane here.")
                    .pass(3, "You find the plane", "You find nothing"),
                );
            }
            START => {
                game.roll_card(
                    RollCard::new(
                        format!("{START_ROLL}{member}"),
                        member,
                        "Start the plane",
                        RollDice::Trait(Stat::Knowledge, 0),
                    )
                    .text("A roll of 4+ starts the Toy Airplane, and you pilot it.")
                    .pass(4, "The engine whirs", "It will not start"),
                );
            }
            BOARD => Self::board(game, member),
            CLIMB_OUT => {
                if self.pilot == Some(member) {
                    self.pilot = None;
                }
                Self::unboard(game, member);
            }
            DOWN | UP => {
                let to = game
                    .room_of(member)
                    .and_then(|at| Self::shaft(game, at))
                    .map(|(_, to)| to);
                if let Some(to) = to {
                    game.moves_left = game.moves_left.saturating_sub(1);
                    self.carry(game, to, rng);
                }
            }
            SWAT => {
                game.attacked = true;
                game.roll_card(
                    RollCard::new(
                        format!("{SWAT_ROLL}{member}"),
                        member,
                        "Knock the plane down",
                        RollDice::Trait(Stat::Speed, 0),
                    )
                    .text("A roll of 5+ knocks the Toy Airplane out of the air.")
                    .pass(5, "The plane is knocked down", "You miss"),
                );
            }
            FLY_OUT => {
                game.moves_left = game.moves_left.saturating_sub(1);
                game.finish(heroes_win("the heroes fly away"));
            }
            _ => {
                let hero = id.strip_prefix(PICK_UP).and_then(|s| s.parse().ok());
                let Some(hero) = hero else {
                    return;
                };
                game.moves_left = game.moves_left.saturating_sub(1);
                // Whoever aboard is quickest makes the grab.
                let quickest = game
                    .in_state(ABOARD)
                    .into_iter()
                    .max_by_key(|&each| game.party[each].stats.get(Stat::Speed).value());
                let Some(quickest) = quickest else {
                    return;
                };
                let name = game.name_of(hero);
                game.roll_card(
                    RollCard::new(
                        format!("{GRAB}{hero}"),
                        quickest,
                        "Pick someone up",
                        RollDice::Trait(Stat::Speed, 0),
                    )
                    .text(format!(
                        "The quickest aboard grabs for {name}. 4+ lifts them aboard, 2-3 misses and 0-1 crashes the plane."
                    ))
                    .row(4, "The grab holds")
                    .row(2, "The grab misses")
                    .row(0, "The plane crashes"),
                );
            }
        }
    }

    fn on_death(&mut self, game: &mut Game, member: usize) {
        self.release(game, member);
        if self.pilot == Some(member) {
            self.crash(game);
        }
    }

    fn check_win(&mut self, game: &Game) -> Option<Outcome> {
        let began = game.rt.as_ref().map_or(0, |rt| rt.heroes_at_start);
        (self.eaten > began / 2).then(|| traitor_wins("the Cats have eaten too many"))
    }
}
