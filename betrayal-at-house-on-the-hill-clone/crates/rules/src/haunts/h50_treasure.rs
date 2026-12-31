//! Haunt 50, Treasure Hunt. Nobody is the traitor and one hero alone wins.

use data::{Area, DamageKind, Stat, Winner};
use house::Pos;

use super::{Room, ruin};
use crate::game::{FightReport, Foe, Game, HauntOption, HauntScript, Outcome, RollCard, RollDice};
use crate::haunt::Role;

const CLUE: &str = "clue_token";
const SEARCH: &str = "search_treasure";
const GIVE: &str = "give_clue:";
const CLUES: u32 = 20;
const COLLAPSE: &str = "collapse";
/// Questions: one point lost to a trait, Might or Speed, the puzzle box, what a fight won.
const POINT: &str = "point";
const DODGE: &str = "dodge";
const PUZZLE: &str = "puzzle";
const SPOILS: &str = "spoils";
/// The room whose hidden clue the puzzle box takes.
const EXTRA: &str = "extra_clue";
const SEARCH_ROLL: &str = "search_roll:";
const SEARCH_HARM: &str = "search_harm:";
const DODGE_ROLL: &str = "dodge_roll:";
const DODGE_HARM: &str = "dodge_harm:";
const CEILING: &str = "ceiling:";
const HURT: &str = "hurt:";
const PUZZLE_ROLL: &str = "puzzle_roll:";

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Treasure {
    /// Clues not yet put down.
    spare: Vec<u32>,
    /// The clue of each room that has one, and whether it has been taken.
    rooms: Vec<(Room, u32, bool)>,
    /// Whose clue each is.
    held: Vec<(usize, u32)>,
    /// Those the poison dart has struck.
    poisoned: Vec<usize>,
    /// Points of harm each still has to put on traits of their choosing.
    pain: Vec<(usize, u32)>,
    /// The fight being asked about: winner, loser and by how much.
    won: Option<(usize, usize, u32)>,
    /// Who the puzzle box lets take clues, and how many more.
    extras: Option<(usize, u32)>,
}

impl Treasure {
    fn place(&mut self, game: &mut Game, at: Room) {
        if self.rooms.iter().any(|room| room.0 == at) {
            return;
        }
        if let Some(clue) = self.spare.pop() {
            self.rooms.push((at, clue, false));
            game.tokens.entry(at).or_default().push(CLUE.to_owned());
        }
    }

    fn symbol(game: &Game, id: &str) -> bool {
        game.room_cards.get(id).copied().flatten().is_some()
    }

    /// Whether the member stands where clue 15 helps.
    fn outside(game: &Game, member: usize) -> bool {
        let room = game.room_id_of(member);
        let window = game.room_of(member).is_some_and(|at| {
            game.house
                .board(at.0)
                .is_some_and(|board| board.has_outside_window(at.1))
        });
        window || ["tower", "balcony"].contains(&room.as_str())
    }

    /// What the member's clues add in the room they are in.
    fn bonus(&self, game: &Game, member: usize) -> u32 {
        let room = game.room_id_of(member);
        let at = game.room_of(member);
        let value = |stat: Stat| game.party[member].stats.get(stat).value().unwrap_or(0);
        let in_any = |ids: &[&str]| ids.contains(&room.as_str());
        self.held
            .iter()
            .filter(|each| each.0 == member && each.1 <= 16)
            .map(|&(_, clue)| {
                1 + match clue {
                    1 if in_any(&["catacombs"]) => 7,
                    2 if in_any(&["wine_cellar"]) => 7,
                    3 if in_any(&["library"]) => 7,
                    4 if in_any(&["dining_room"]) => 7,
                    5 if in_any(&["conservatory", "underground_lake"]) => 6,
                    6 if in_any(&["crypt", "chapel"]) => 6,
                    7 if in_any(&["attic", "kitchen", "storeroom", "larder"]) => 5,
                    8 if at.is_some_and(|at| at.0 == Area::Basement) => 4,
                    9 => 3,
                    10 if in_any(&["research_laboratory", "operating_laboratory"]) => {
                        value(Stat::Knowledge)
                    }
                    11 if in_any(&["organ_room"]) => value(Stat::Knowledge),
                    12 if in_any(&["game_room"]) => value(Stat::Knowledge),
                    13 if in_any(&["statuary_corridor"]) => value(Stat::Might),
                    14 if in_any(&["furnace_room"]) => value(Stat::Sanity),
                    15 if Self::outside(game, member) => 6,
                    16 if in_any(&["chasm"]) => value(Stat::Might).max(value(Stat::Sanity)),
                    _ => 0,
                }
            })
            .sum()
    }

    fn deadly(&self, game: &Game, member: usize) -> bool {
        let has = |clue| self.held.contains(&(member, clue));
        (has(15) && Self::outside(game, member)) || (has(16) && game.room_id_of(member) == "chasm")
    }

    /// Asks which trait takes the next point of the member's harm.
    fn ask_point(&self, game: &mut Game, member: usize) {
        let left: u32 = self
            .pain
            .iter()
            .filter(|each| each.0 == member)
            .map(|each| each.1)
            .sum();
        if left == 0 || game.party[member].dead {
            return;
        }
        game.ask(
            member,
            POINT,
            &format!(
                "{}: lose a point of which trait? ({left} to lose)",
                game.name_of(member)
            ),
            Stat::ALL
                .iter()
                .map(|stat| stat.name().to_owned())
                .collect(),
        );
    }

    /// The dice are rolled on a card; the harm is then put on traits of their choosing.
    fn hurt_freely(game: &mut Game, member: usize, dice: u32) {
        game.roll_card(
            RollCard::new(
                format!("{HURT}{member}"),
                member,
                "Harm to your traits",
                RollDice::Fixed(dice),
            )
            .text("You lose that many points from traits of your choosing.")
            .total(),
        );
    }

    fn found(&mut self, game: &mut Game, member: usize, clue: u32, _rng: &mut fastrand::Rng) {
        self.held.push((member, clue));
        game.notice(format!("{} finds clue {clue}", game.name_of(member)));
        match clue {
            17 => self.poisoned.push(member),
            18 => game.ask(
                member,
                DODGE,
                "The ceiling comes down! Dodge it how?",
                vec!["Might".to_owned(), "Speed".to_owned()],
            ),
            19 => {
                let floor = game.room_of(member).map(|at| at.0);
                for each in game.heroes() {
                    if game.room_of(each).map(|at| at.0) == floor {
                        game.roll_card(
                            RollCard::new(
                                format!("{CEILING}{each}"),
                                each,
                                "The ceiling falls",
                                RollDice::Trait(Stat::Might, 0),
                            )
                            .text("A roll of 3+ keeps you clear. Less and you lose 3 dice of points from your traits.")
                            .pass(3, "You keep clear", "The ceiling falls on you"),
                        );
                    }
                }
            }
            _ => {}
        }
    }

    /// Has the puzzle box's finder take the next clue from anywhere in the house: they pick
    /// a room whose clue is still hidden, or it comes from those never put down.
    fn take_extras(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        while let Some((member, left)) = self.extras {
            if left == 0 || game.party[member].dead {
                self.extras = None;
                return;
            }
            let hidden: Vec<Room> = self
                .rooms
                .iter()
                .filter(|room| !room.2)
                .map(|room| room.0)
                .collect();
            if hidden.is_empty() {
                self.extras = Some((member, left - 1));
                if let Some(clue) = self.spare.pop() {
                    self.found(game, member, clue, rng);
                }
                continue;
            }
            let prompt = format!("Take a hidden clue from which room? ({left} to take)");
            game.ask_room(member, EXTRA, &prompt, hidden, Vec::new());
            return;
        }
    }

    /// The clue hidden in the room, taken.
    fn take_from(&mut self, at: Option<Room>) -> Option<u32> {
        let room = self
            .rooms
            .iter_mut()
            .find(|room| Some(room.0) == at && !room.2)?;
        room.2 = true;
        Some(room.1)
    }

    /// The rooms that can go next: the upper floor first, then the ground floor from the
    /// Grand Staircase.
    fn falling(game: &Game, started: bool) -> Vec<Room> {
        let upper = ruin::floor(game, Area::SecondFloor);
        let ground = ruin::floor(game, Area::GroundFloor);
        let on_ground = upper.is_empty();
        let floor = if on_ground { ground } else { upper };
        if on_ground
            && let Some(stairs) = game.house.find("grand_staircase")
            && floor.contains(&stairs)
        {
            return vec![stairs];
        }
        let near: Vec<Room> = ruin::frontier(game)
            .into_iter()
            .filter(|room| floor.contains(room))
            .collect();
        if started && !near.is_empty() {
            return near;
        }
        let empty: Vec<Room> = floor
            .iter()
            .copied()
            .filter(|&at| (0..game.party.len()).all(|each| game.room_of(each) != Some(at)))
            .collect();
        if empty.is_empty() { floor } else { empty }
    }

    /// With nothing above left standing, the basement goes too.
    fn bury(game: &mut Game, rng: &mut fastrand::Rng) {
        if ruin::floor(game, Area::SecondFloor).is_empty()
            && ruin::floor(game, Area::GroundFloor).is_empty()
        {
            for at in ruin::floor(game, Area::Basement) {
                ruin::ruin(game, at, "is buried", false, rng);
            }
        }
    }

    fn clues_of(&self, member: usize) -> Vec<u32> {
        self.held
            .iter()
            .filter(|each| each.0 == member)
            .map(|each| each.1)
            .collect()
    }

    fn pass(&mut self, game: &mut Game, clue: u32, from: usize, to: usize) {
        if let Some(each) = self.held.iter_mut().find(|each| **each == (from, clue)) {
            each.0 = to;
            game.notice(format!("{} now has clue {clue}", game.name_of(to)));
        }
    }
}

impl HauntScript for Treasure {
    fn setup(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        self.spare = (1..=CLUES).collect();
        rng.shuffle(&mut self.spare);
        for (id, area, pos) in game.open_rooms() {
            if Self::symbol(game, &id) {
                self.place(game, (area, pos));
            }
        }
    }

    fn on_room_discovered(
        &mut self,
        game: &mut Game,
        area: Area,
        pos: Pos,
        _rng: &mut fastrand::Rng,
    ) {
        if Self::symbol(game, &game.room_name(area, pos)) {
            self.place(game, (area, pos));
        }
    }

    fn turn_start(
        &mut self,
        game: &mut Game,
        member: usize,
        _role: Role,
        _rng: &mut fastrand::Rng,
    ) {
        if self.poisoned.contains(&member) {
            self.pain.push((member, 1));
            self.ask_point(game, member);
        }
    }

    /// A fight never takes a trait to the skull here.
    fn spares(&self, _game: &Game, _victim: usize) -> bool {
        true
    }

    /// Two or more physical damage may be traded for a clue.
    fn fought(&mut self, game: &mut Game, fight: &FightReport, _rng: &mut fastrand::Rng) -> bool {
        let (Foe::Explorer(winner), Foe::Explorer(loser)) = (fight.winner, fight.loser) else {
            return false;
        };
        let physical = matches!(fight.stat, Stat::Might | Stat::Speed);
        let ranged = matches!(fight.weapon.as_deref(), Some("revolver" | "dynamite"));
        let clues = self.clues_of(loser);
        if !physical || ranged || fight.margin < 2 || clues.is_empty() {
            return false;
        }
        self.won = Some((winner, loser, fight.margin));
        let mut options = vec!["Deal the damage".to_owned()];
        options.extend(clues.iter().map(|clue| format!("Steal clue {clue}")));
        game.ask(winner, SPOILS, "Take what from them?", options);
        true
    }

    fn chose(
        &mut self,
        game: &mut Game,
        key: &str,
        option: usize,
        member: usize,
        rng: &mut fastrand::Rng,
    ) {
        match key {
            POINT => {
                let stat = Stat::ALL[option.min(Stat::ALL.len() - 1)];
                game.change_trait(member, stat, -1);
                if let Some(owed) = self.pain.iter_mut().find(|each| each.0 == member) {
                    owed.1 -= 1;
                }
                self.pain.retain(|each| each.1 > 0);
                self.ask_point(game, member);
            }
            DODGE => {
                let stat = if option == 0 {
                    Stat::Might
                } else {
                    Stat::Speed
                };
                game.roll_card(
                    RollCard::new(
                        format!("{DODGE_ROLL}{member}"),
                        member,
                        "Dodge the ceiling",
                        RollDice::Trait(stat, 0),
                    )
                    .text(
                        "A roll of 4+ gets you clear. Less and you take 3 dice of physical damage.",
                    )
                    .pass(4, "You dodge it", "It comes down on you"),
                );
            }
            PUZZLE if option == 1 => {
                let here = game.room_of(member);
                let Some(clue) = self.take_from(here) else {
                    return;
                };
                self.found(game, member, clue, rng);
                game.roll_card(
                    RollCard::new(
                        format!("{PUZZLE_ROLL}{member}"),
                        member,
                        "The puzzle box",
                        RollDice::Trait(Stat::Knowledge, 0),
                    )
                    .text("A roll of 5+ solves it and takes two more clues. Less and the spider bites: 4 dice of points lost from traits.")
                    .pass(5, "It opens", "The spider bites"),
                );
            }
            SPOILS => {
                let Some((winner, loser, margin)) = self.won.take() else {
                    return;
                };
                match option
                    .checked_sub(1)
                    .and_then(|place| self.clues_of(loser).get(place).copied())
                {
                    Some(clue) => self.pass(game, clue, loser, winner),
                    None => game.hurt(Foe::Explorer(loser), DamageKind::Physical, margin),
                }
            }
            _ => {}
        }
    }

    /// Whoever searched says which room goes.
    fn picked(
        &mut self,
        game: &mut Game,
        key: &str,
        at: (Area, Pos),
        member: usize,
        rng: &mut fastrand::Rng,
    ) {
        if key == COLLAPSE {
            ruin::ruin(game, at, "collapses", false, rng);
            Self::bury(game, rng);
        } else if key == EXTRA
            && let Some((who, left)) = self.extras
            && who == member
        {
            self.extras = Some((who, left.saturating_sub(1)));
            if let Some(clue) = self.take_from(Some(at)) {
                self.found(game, who, clue, rng);
            }
            self.take_extras(game, rng);
        }
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        let mut actions = Vec::new();
        let here = game.room_of(member);
        let clued = self.rooms.iter().any(|room| Some(room.0) == here);
        if clued && game.moves_left > 0 {
            actions.push(HauntOption::new(SEARCH, "Search for the treasure (1 move)"));
        }
        for clue in self.clues_of(member) {
            // Each clue changes hands once a turn.
            let given =
                (0..game.party.len()).any(|other| game.acted(&format!("{GIVE}{clue}:{other}")));
            if given {
                continue;
            }
            for other in game.heroes() {
                if other != member && game.room_of(other) == here {
                    actions.push(HauntOption::new(
                        format!("{GIVE}{clue}:{other}"),
                        format!("Give clue {clue} to {}", game.name_of(other)),
                    ));
                }
            }
        }
        actions
    }

    fn rolled(
        &mut self,
        game: &mut Game,
        key: &str,
        row: usize,
        total: u32,
        member: usize,
        rng: &mut fastrand::Rng,
    ) {
        if key.starts_with(SEARCH_ROLL) {
            self.searched(game, member, total, rng);
        } else if key.starts_with(SEARCH_HARM) || key.starts_with(DODGE_HARM) {
            game.damage(member, DamageKind::Physical, total);
        } else if key.starts_with(DODGE_ROLL) {
            if row != 0 {
                game.roll_card(
                    RollCard::new(
                        format!("{DODGE_HARM}{member}"),
                        member,
                        "The ceiling falls",
                        RollDice::Fixed(3),
                    )
                    .text("You take the total as physical damage.")
                    .total(),
                );
            }
        } else if key.starts_with(CEILING) {
            if row != 0 {
                Self::hurt_freely(game, member, 3);
            }
        } else if key.starts_with(PUZZLE_ROLL) {
            if row == 0 {
                self.extras = Some((member, 2));
                self.take_extras(game, rng);
            } else {
                Self::hurt_freely(game, member, 4);
            }
        } else if key.starts_with(HURT) && total > 0 {
            self.pain.push((member, total));
            self.ask_point(game, member);
        }
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, _rng: &mut fastrand::Rng) {
        if let Some((clue, to)) = id.strip_prefix(GIVE).and_then(|rest| rest.split_once(':')) {
            if let (Ok(clue), Ok(to)) = (clue.parse::<u32>(), to.parse::<usize>()) {
                self.pass(game, clue, member, to);
            }
            return;
        }
        if id != SEARCH {
            return;
        }
        game.moves_left = game.moves_left.saturating_sub(1);
        let bonus = self.bonus(game, member);
        let text = if bonus > 0 {
            format!(
                "Your clues add {bonus} to the roll. 16+ finds the treasure, 13-15 brings a room down, 4-12 finds a clue, 1-3 finds nothing and 0 hurts you."
            )
        } else {
            "16+ finds the treasure, 13-15 brings a room down, 4-12 finds a clue, 1-3 finds nothing and 0 hurts you.".to_owned()
        };
        game.roll_card(
            RollCard::new(
                format!("{SEARCH_ROLL}{member}"),
                member,
                "Search for the treasure",
                RollDice::Trait(Stat::Knowledge, 0),
            )
            .text(text)
            .total(),
        );
    }
}

impl Treasure {
    /// The search has been rolled for.
    fn searched(&mut self, game: &mut Game, member: usize, rolled: u32, rng: &mut fastrand::Rng) {
        let total = rolled + self.bonus(game, member);
        game.note_card(format!("The search comes to {total}"));
        if total < 13 && self.deadly(game, member) {
            game.kill(member);
            return;
        }
        match total {
            0 => {
                game.roll_card(
                    RollCard::new(
                        format!("{SEARCH_HARM}{member}"),
                        member,
                        "A search gone wrong",
                        RollDice::Fixed(2),
                    )
                    .text("You take the total as physical damage.")
                    .total(),
                );
            }
            1..=3 => {}
            4..=12 => {
                let here = game.room_of(member);
                let hidden = self
                    .rooms
                    .iter()
                    .find(|room| Some(room.0) == here && !room.2)
                    .map(|room| room.1);
                // The puzzle box may be left where it is.
                if hidden == Some(20) {
                    game.ask(
                        member,
                        PUZZLE,
                        "A puzzle box, with a spider. Try it?",
                        vec!["Leave it".to_owned(), "Try to solve it".to_owned()],
                    );
                } else if let Some(clue) = self.take_from(here) {
                    self.found(game, member, clue, rng);
                }
            }
            13..=15 => {
                let started = game.change_counter("collapsed", 1) > 1;
                let rooms = Self::falling(game, started);
                game.ask_room(member, COLLAPSE, "Which room collapses?", rooms, Vec::new());
            }
            _ => {
                let name = game.name_of(member);
                let mut outcome = Outcome::new(Winner::Heroes, "the treasure is found");
                outcome.names = vec![name];
                game.finish(outcome);
            }
        }
    }
}
