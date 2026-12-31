//! Haunt 46, The Feast. The Victims flee the way they face unless a hero leads them.

use data::{Area, Stat};
use house::Pos;
use rooms::Side;

use super::{Room, door, heroes_win, traitor_wins};
use crate::game::{
    Game, HauntOption, HauntScript, Outcome, RollCard, RollDice, parse_place, place_key,
};
use crate::haunt::Role;

/// The roll that opens the front door.
const DOOR: u32 = 5;
const VICTIM: &str = "victim_token";
const CORPSE: &str = "corpse_token";
const LEAD: &str = "lead_victim";
const LEAVE: &str = "leave_with_victim";
const FETCH: &str = "see_victim_out";
const KILL: &str = "kill_victim";
const FEAST: &str = "feast";
const STRIKE: &str = "strike:";
const STRIKE_BACK: &str = "strike_back:";
const RETURN: &str = "come_back";
const DINING: &str = "place_dining_room";
const ATTIC: &str = "place_attic";
const FACING: &str = "victims_facing";
const WAYS: [Side; 4] = [Side::North, Side::East, Side::South, Side::West];
/// How far a Victim goes, on their own or led.
const PACE: u32 = 2;

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Feast {
    /// Where each living Victim is, and which way they face.
    victims: Vec<(Room, Side)>,
    /// The Freak that is feasting this turn.
    feeding: Option<u32>,
    begun: bool,
    /// Victims or heroes lost.
    lost: bool,
}

fn count(game: &Game, at: Room, token: &str) -> usize {
    game.tokens.get(&at).map_or(0, |tokens| {
        tokens.iter().filter(|each| *each == token).count()
    })
}

fn remove(game: &mut Game, at: Room, token: &str) -> bool {
    let Some(tokens) = game.tokens.get_mut(&at) else {
        return false;
    };
    let Some(place) = tokens.iter().position(|each| each == token) else {
        return false;
    };
    tokens.remove(place);
    true
}

fn add(game: &mut Game, at: Room, token: &str) {
    game.tokens.entry(at).or_default().push(token.to_owned());
}

fn guarded(game: &Game, at: Room) -> bool {
    game.heroes()
        .into_iter()
        .any(|hero| game.room_of(hero) == Some(at))
}

/// The exit a Victim takes from `at`: straight on, else the door to its left, else the
/// one to its right, else stairs, and back the way it came only when there is no other.
fn onward(game: &Game, at: Room, facing: Side) -> Option<(Room, Side)> {
    let beside = game
        .house
        .board(at.0)
        .map(|board| board.adjacent(at.1, true))
        .unwrap_or_default();
    let door = |side: Side| {
        let next: Pos = at.1.neighbor(side);
        (beside.contains(&next) && !game.is_closed((at.0, next))).then_some(((at.0, next), side))
    };
    [facing, facing.turned(3), facing.turned(1)]
        .into_iter()
        .find_map(door)
        .or_else(|| {
            game.rooms_beside(at, false)
                .into_iter()
                .find(|&(area, pos)| area != at.0 || !beside.contains(&pos))
                .map(|room| (room, facing))
        })
        .or_else(|| door(facing.opposite()))
}

impl Feast {
    fn rooms(&self) -> Vec<Room> {
        let mut rooms: Vec<Room> = self.victims.iter().map(|each| each.0).collect();
        rooms.sort_by_key(|&(area, pos): &(Area, Pos)| (area, pos.x, pos.y));
        rooms.dedup();
        rooms
    }

    fn shift(&mut self, game: &mut Game, victim: usize, to: Room) {
        let from = self.victims[victim].0;
        if remove(game, from, VICTIM) {
            add(game, to, VICTIM);
            self.victims[victim].0 = to;
        }
    }

    /// Takes a Victim in the room out of the list and off the map.
    fn take(&mut self, game: &mut Game, at: Room) -> bool {
        let Some(place) = self.victims.iter().position(|each| each.0 == at) else {
            return false;
        };
        self.victims.remove(place);
        remove(game, at, VICTIM);
        game.change_counter("victims", -1);
        true
    }

    fn slay(&mut self, game: &mut Game, at: Room) {
        if self.take(game, at) {
            add(game, at, CORPSE);
            self.lost = true;
            game.change_counter("eaten", 1);
            game.check_outcome();
        }
    }

    /// An attack on a Victim: the attacker rolls, then the Victim's dice.
    fn strike(game: &mut Game, at: Room, member: usize, dice: RollDice, title: &str) {
        game.roll_card(
            RollCard::new(format!("{STRIKE}{}", place_key(at)), member, title, dice)
                .text("The Victim then rolls 3 dice. Beat them and the Victim is killed.")
                .total(),
        );
    }

    fn save(&mut self, game: &mut Game, at: Room) {
        if self.take(game, at) {
            game.change_counter("saved", 1);
            game.check_outcome();
        }
    }

    /// Unguarded Victims run.
    fn flee(&mut self, game: &mut Game) {
        for victim in 0..self.victims.len() {
            for _ in 0..PACE {
                let (at, facing) = self.victims[victim];
                if guarded(game, at) {
                    break;
                }
                let Some((next, facing)) = onward(game, at, facing) else {
                    break;
                };
                self.victims[victim].1 = facing;
                self.shift(game, victim, next);
            }
        }
    }

    /// The seat to the traitor's left, whose turn moves the Victims.
    fn mover(game: &Game) -> Option<usize> {
        game.traitor().map(|seat| (seat + 1) % game.party.len())
    }

    /// Whether the member is out of the house and there is someone left to go back for.
    fn may_return(&self, game: &Game, member: usize) -> bool {
        !self.victims.is_empty() && game.escaped().contains(&member)
    }

    /// Whether the member has done nothing yet this turn.
    fn fresh(game: &Game) -> bool {
        !game.has_moved() && !game.attacked
    }
}

impl Feast {
    /// The Freaks sit down at the Dining Room, and a hero puts the Attic on the upper floor.
    fn dining_done(&mut self, game: &mut Game, dining: Option<Room>, rng: &mut fastrand::Rng) {
        let heroes = game.heroes().len();
        if let Some((area, pos)) = dining {
            let count = u32::try_from(heroes).unwrap_or(0);
            game.spawn_haunt_monster("freak", area, pos, count);
        }
        if let Some(attic) = game.house.find("attic") {
            self.attic_done(game, attic);
            return;
        }
        let places: Vec<Room> = game
            .places_for_room("attic", rng)
            .into_iter()
            .filter(|place| place.0 == Area::SecondFloor)
            .collect();
        let chooser = game.hero_chooser();
        let asked = game.ask_build(
            chooser,
            ATTIC,
            "Where does the Attic go? It must be on the upper floor.",
            "attic",
            Some(places),
            rng,
        );
        if !asked && let Some(attic) = game.build_room("attic", rng) {
            self.attic_done(game, attic);
        }
    }

    /// The Victims wait in the Attic, and the one who moves them says which way they face.
    fn attic_done(&mut self, game: &mut Game, attic: Room) {
        let heroes = game.heroes().len();
        for _ in 0..heroes {
            add(game, attic, VICTIM);
            self.victims.push((attic, Side::North));
        }
        game.set_counter("victims", i64::try_from(heroes).unwrap_or(0));
        self.begun = true;
        let mover = Self::mover(game).unwrap_or_else(|| game.hero_chooser());
        let names = WAYS.iter().map(|side| format!("{side:?}")).collect();
        game.ask(mover, FACING, "Which way do all the Victims face?", names);
    }
}

impl HauntScript for Feast {
    fn setup(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        if game.house.find("dining_room").is_some() {
            self.dining_done(game, game.house.find("dining_room"), rng);
            return;
        }
        // The traitor puts the Dining Room on the ground floor.
        let places: Vec<Room> = game
            .places_for_room("dining_room", rng)
            .into_iter()
            .filter(|place| place.0 == Area::GroundFloor)
            .collect();
        let asked = game.traitor().is_some_and(|traitor| {
            game.ask_build(
                traitor,
                DINING,
                "Where does the Dining Room go? It must be on the ground floor.",
                "dining_room",
                Some(places),
                rng,
            )
        });
        if !asked {
            let at = game.build_room("dining_room", rng);
            self.dining_done(game, at, rng);
        }
    }

    fn plays_when_dead(&self, game: &Game, member: usize) -> bool {
        Self::mover(game) == Some(member) || self.may_return(game, member)
    }

    fn turn_start(
        &mut self,
        game: &mut Game,
        member: usize,
        _role: Role,
        _rng: &mut fastrand::Rng,
    ) {
        if Self::mover(game) == Some(member) {
            self.flee(game);
        }
        if self.may_return(game, member) {
            game.ask(
                member,
                RETURN,
                &format!(
                    "{}: go back in for the Victims? (1 move)",
                    game.name_of(member)
                ),
                vec!["Stay outside".to_owned(), "Go back in".to_owned()],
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
        if key == FACING
            && let Some(&side) = WAYS.get(option)
        {
            for victim in &mut self.victims {
                victim.1 = side;
            }
        }
        if key == RETURN
            && option == 1
            && let Some(hall) = game.house.find("entrance_hall")
        {
            game.unescape(member, hall, rng);
        }
    }

    fn picked(
        &mut self,
        game: &mut Game,
        key: &str,
        to: (Area, Pos),
        member: usize,
        rng: &mut fastrand::Rng,
    ) {
        if key == DINING {
            if game.build_room_at("dining_room", to, rng) {
                self.dining_done(game, Some(to), rng);
            } else {
                let at = game.build_room("dining_room", rng);
                self.dining_done(game, at, rng);
            }
            return;
        }
        if key == ATTIC {
            let built =
                game.build_room_at("attic", to, rng) || game.build_room("attic", rng).is_some();
            if built && let Some(attic) = game.house.find("attic") {
                self.attic_done(game, attic);
            }
            return;
        }
        if key != LEAD {
            return;
        }
        let here = game.room_of(member);
        if let Some(victim) = self.victims.iter().position(|each| Some(each.0) == here) {
            self.shift(game, victim, to);
            game.place_explorer(member, to, rng);
        }
    }

    fn monster_targets(&self, _game: &Game, _token: u32) -> Option<Vec<Room>> {
        let prey = self.rooms();
        (!prey.is_empty()).then_some(prey)
    }

    /// A Freak that starts its turn by a body, with no hero about, spends it feasting.
    fn monster_turn(&mut self, game: &mut Game, token: u32, _rng: &mut fastrand::Rng) {
        self.feeding = None;
        let Some(at) = game.monster_room(token) else {
            return;
        };
        if !guarded(game, at) && remove(game, at, CORPSE) {
            self.feeding = Some(token);
            if let Some(each) = game.monsters.iter_mut().find(|e| e.monster.token == token) {
                for (_, value) in &mut each.kind.stats {
                    *value += 1;
                }
            }
            game.notice("A Cannibal Freak feasts".to_owned());
        }
    }

    fn monster_steps(&self, _game: &Game, token: u32, steps: u32) -> u32 {
        if self.feeding == Some(token) {
            0
        } else {
            steps
        }
    }

    /// With no hero to go for, it goes for a Victim.
    fn monster_strike(&mut self, game: &mut Game, token: u32, _rng: &mut fastrand::Rng) -> bool {
        if self.feeding == Some(token) {
            return true;
        }
        let Some(at) = game.monster_room(token) else {
            return false;
        };
        if guarded(game, at) || count(game, at, VICTIM) == 0 {
            return false;
        }
        let roller = game.villain_roller();
        Self::strike(
            game,
            at,
            roller,
            RollDice::Fixed(4),
            "A Freak attacks a Victim",
        );
        true
    }

    fn monster_options(&self, game: &Game, token: u32) -> Vec<HauntOption> {
        let victim = game
            .monster_room(token)
            .is_some_and(|at| count(game, at, VICTIM) > 0);
        if victim && self.feeding != Some(token) {
            vec![HauntOption::new(KILL, "Attack a Victim")]
        } else {
            Vec::new()
        }
    }

    fn monster_option(&mut self, game: &mut Game, token: u32, id: &str, _rng: &mut fastrand::Rng) {
        if id == KILL
            && let Some(at) = game.monster_room(token)
        {
            let roller = game.villain_roller();
            Self::strike(
                game,
                at,
                roller,
                RollDice::Fixed(4),
                "A Freak attacks a Victim",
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
        if door::rolled(game, key, row, member) {
            return;
        }
        if let Some(rest) = key.strip_prefix(STRIKE) {
            let mut parts = rest.split(':');
            if let Some(at) = parse_place(&mut parts) {
                let roller = game.villain_roller();
                game.roll_card(
                    RollCard::new(
                        format!("{STRIKE_BACK}{}:{total}", place_key(at)),
                        roller,
                        "The Victim fights back",
                        RollDice::Fixed(3),
                    )
                    .text(format!(
                        "The attacker rolled {total}. The Victim needs more than that to live."
                    ))
                    .total(),
                );
            }
        } else if let Some(rest) = key.strip_prefix(STRIKE_BACK) {
            let mut parts = rest.split(':');
            let at = parse_place(&mut parts);
            let theirs = parts.next().and_then(|part| part.parse::<u32>().ok());
            if let (Some(at), Some(theirs)) = (at, theirs)
                && theirs > total
            {
                game.note_card("The Victim is killed");
                self.slay(game, at);
            }
        }
    }

    fn on_death(&mut self, game: &mut Game, member: usize) {
        if game.role(member) == Role::Hero {
            self.lost = true;
            if let Some(at) = game.room_of(member) {
                add(game, at, CORPSE);
            }
        }
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        let mut actions = Vec::new();
        let Some(here) = game.room_of(member) else {
            return actions;
        };
        let victim = count(game, here, VICTIM) > 0;
        if game.role(member) == Role::Hero {
            if victim && Self::fresh(game) && !game.acted(LEAD) {
                actions.push(HauntOption::new(LEAD, "Lead a Victim (2 rooms)"));
            }
            let open = game.rt.as_ref().is_some_and(|rt| rt.exit_open);
            if victim && open && game.room_id_of(member) == "entrance_hall" {
                if game.moves_left > 0 {
                    actions.push(HauntOption::new(LEAVE, "Leave with a Victim (1 move)"));
                }
                if game.moves_left > 1 {
                    actions.push(HauntOption::new(
                        FETCH,
                        "Take a Victim out and come back (2 moves)",
                    ));
                }
            }
            actions.extend(door::actions(game, member, DOOR));
        } else {
            if victim && !game.attacked {
                actions.push(HauntOption::new(KILL, "Attack a Victim"));
            }
            if count(game, here, CORPSE) > 0 && !guarded(game, here) && Self::fresh(game) {
                actions.push(HauntOption::new(FEAST, "Feast (takes the turn)"));
            }
        }
        actions
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, rng: &mut fastrand::Rng) {
        let Some(here) = game.room_of(member) else {
            return;
        };
        match id {
            LEAD => {
                let mut rooms = game.rooms_beside(here, false);
                for room in rooms.clone() {
                    rooms.extend(game.rooms_beside(room, false));
                }
                rooms.retain(|&room| room != here && game.may_enter(Some(member), room));
                rooms.sort_by_key(|&(area, pos)| (area, pos.x, pos.y));
                rooms.dedup();
                game.ask_room(
                    member,
                    LEAD,
                    "Where do you take the Victim?",
                    rooms,
                    Vec::new(),
                );
            }
            LEAVE => {
                self.save(game, here);
                game.moves_left = game.moves_left.saturating_sub(1);
                game.escape(member);
                game.check_outcome();
            }
            FETCH => {
                game.moves_left = game.moves_left.saturating_sub(PACE);
                self.save(game, here);
            }
            KILL => {
                game.attacked = true;
                Self::strike(
                    game,
                    here,
                    member,
                    RollDice::Trait(Stat::Might, 0),
                    "Attack a Victim",
                );
            }
            FEAST => {
                if remove(game, here, CORPSE) {
                    for stat in Stat::ALL {
                        game.change_trait(member, stat, 1);
                    }
                    game.end_turn_soon();
                }
            }
            _ => {
                door::step(game, id, member, DOOR, rng);
            }
        }
    }

    fn check_win(&mut self, game: &Game) -> Option<Outcome> {
        if !self.begun {
            return None;
        }
        let villains_dead = game
            .traitor()
            .is_none_or(|traitor| game.party[traitor].dead)
            && game.living_monsters("freak").is_empty();
        let all_out = self.victims.is_empty() && game.heroes().is_empty() && !self.lost;
        if villains_dead {
            Some(heroes_win("the cannibals are all dead"))
        } else if all_out && !game.escaped().is_empty() {
            Some(heroes_win("everyone gets away"))
        } else if self.victims.is_empty() && game.counter("saved") == 0 {
            Some(traitor_wins("every Victim is eaten"))
        } else {
            None
        }
    }
}
