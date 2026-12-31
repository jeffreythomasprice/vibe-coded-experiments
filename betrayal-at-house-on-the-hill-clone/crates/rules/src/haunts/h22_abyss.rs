//! Haunt 22, The Abyss Gazes Back.

use data::{Area, CardKind};
use house::Pos;

use super::{Room, ruin};
use crate::game::{Game, HauntOption, HauntScript, RollCard, RollDice};
use crate::haunt::Role;

const SACRIFICE: &str = "sacrifice_symbol";
const START: &str = "abyss_start";
const SINK: &str = "abyss_site";
const SWALLOW: &str = "swallow";
const SEARCH: &str = "abyss_search";
const COLLAPSE: &str = "abyss_collapse";
const PASSAGES: [(&str, &str); 2] = [
    ("secret_stairs", "Secret Stairs"),
    ("secret_passage", "Secret Passage"),
];

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Abyss {
    start: Option<Room>,
    begun: bool,
    /// The basement room to be put in the house for the Abyss to start in.
    sinking: Option<String>,
    /// Whose player is collapsing rooms, and how many they still have to.
    owed: (usize, u32),
    /// The events offered to the traitor in the basement.
    offered: Vec<String>,
    /// The next event drawn is not to be offered again.
    searched: bool,
}

impl Abyss {
    /// The rooms that can go next: those beside the Abyss, or else, with a floor gone,
    /// those of the next one up that nobody is in and that have a door yet to be opened.
    fn candidates(game: &Game) -> Vec<Room> {
        let beside = ruin::frontier(game);
        if !beside.is_empty() {
            return beside;
        }
        let rooms = [Area::Basement, Area::GroundFloor, Area::SecondFloor]
            .into_iter()
            .map(|area| ruin::floor(game, area))
            .find(|rooms| !rooms.is_empty())
            .unwrap_or_default();
        let fitting: Vec<Room> = rooms
            .iter()
            .copied()
            .filter(|&(area, pos)| {
                let empty = (0..game.party.len())
                    .all(|each| game.party[each].dead || game.room_of(each) != Some((area, pos)));
                let unexplored = game.house.board(area).is_some_and(|board| {
                    let openings = board.openings();
                    board.room(pos).is_some_and(|room| {
                        room.tile
                            .doors
                            .iter()
                            .any(|&side| openings.contains(&pos.neighbor(side)))
                    })
                });
                empty && unexplored
            })
            .collect();
        if fitting.is_empty() { rooms } else { fitting }
    }

    fn swallow(game: &mut Game, at: Room, rng: &mut fastrand::Rng) {
        ruin::ruin(game, at, "is swallowed by the Abyss", true, rng);
    }

    /// Collapses what is owed, asking where while there is a choice.
    fn collapse(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        while self.owed.1 > 0 && !game.is_over() {
            let rooms = Self::candidates(game);
            match rooms[..] {
                [] => self.owed.1 = 0,
                [only] => {
                    self.owed.1 -= 1;
                    Self::swallow(game, only, rng);
                }
                _ => {
                    let prompt = format!("Which room collapses? {} to go", self.owed.1);
                    game.ask_room(self.owed.0, SWALLOW, &prompt, rooms, Vec::new());
                    return;
                }
            }
        }
        game.check_outcome();
    }

    /// Whether the card with this id can still be drawn.
    fn to_be_had(game: &Game, id: &str) -> bool {
        game.decks.is_undrawn(id) || game.decks.is_discarded(id)
    }
}

impl HauntScript for Abyss {
    fn setup(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        let empty: Vec<Room> = game
            .open_rooms()
            .into_iter()
            .filter(|(id, area, pos)| {
                *area == Area::Basement
                    && matches!(
                        game.room_cards.get(id).copied().flatten(),
                        Some(CardKind::Omen | CardKind::Event)
                    )
                    && (0..game.party.len()).all(|each| game.room_of(each) != Some((*area, *pos)))
            })
            .map(|(_, area, pos)| (area, pos))
            .collect();
        let Some(traitor) = game.traitor() else {
            return;
        };
        if !empty.is_empty() {
            game.ask_room(
                traitor,
                START,
                "Where does the Abyss start?",
                empty,
                Vec::new(),
            );
            return;
        }
        // Else the first basement room in the stack that will go in.
        let ids: Vec<String> = game
            .data
            .rooms
            .iter()
            .filter(|room| room.areas.contains(&Area::Basement))
            .map(|room| room.id.clone())
            .collect();
        for id in ids {
            if game.house.find(&id).is_some() {
                continue;
            }
            let mut places = game.places_for_room(&id, rng);
            places.retain(|&(area, _)| area == Area::Basement);
            if !places.is_empty() {
                self.sinking = Some(id.clone());
                game.ask_room(
                    traitor,
                    SINK,
                    "Where does the room of the Abyss go?",
                    places,
                    Vec::new(),
                );
                game.ask_builds(&id);
                return;
            }
        }
    }

    fn picked(
        &mut self,
        game: &mut Game,
        key: &str,
        at: (Area, Pos),
        _member: usize,
        rng: &mut fastrand::Rng,
    ) {
        match key {
            START => self.start = Some(at),
            SINK => {
                if let Some(id) = self.sinking.take()
                    && game.build_room_at(&id, at, rng)
                {
                    self.start = Some(at);
                }
            }
            SWALLOW => {
                self.owed.1 = self.owed.1.saturating_sub(1);
                Self::swallow(game, at, rng);
                self.collapse(game, rng);
            }
            _ => {}
        }
    }

    /// The traitor, drawing an event in the basement, may look for a way up instead.
    fn before_draw(
        &mut self,
        game: &mut Game,
        member: usize,
        kind: CardKind,
        _rng: &mut fastrand::Rng,
    ) -> bool {
        if kind != CardKind::Event || std::mem::take(&mut self.searched) {
            return false;
        }
        if game.traitor() != Some(member)
            || game
                .room_of(member)
                .is_none_or(|(area, _)| area != Area::Basement)
        {
            return false;
        }
        let found: Vec<(&str, &str)> = PASSAGES
            .into_iter()
            .filter(|(id, _)| Self::to_be_had(game, id))
            .collect();
        if found.is_empty() {
            return false;
        }
        self.offered = found.iter().map(|each| each.0.to_owned()).collect();
        let mut options = vec!["Draw as usual".to_owned()];
        options.extend(found.iter().map(|each| format!("Find {}", each.1)));
        game.ask(member, SEARCH, "Search the event stack?", options);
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
        if key != SEARCH {
            return;
        }
        if let Some(id) = option.checked_sub(1).and_then(|at| self.offered.get(at)) {
            game.decks.search(id, rng);
        }
        self.searched = true;
        game.draw_soon(member, CardKind::Event);
    }

    fn plays_when_dead(&self, game: &Game, member: usize) -> bool {
        game.traitor() == Some(member)
    }

    fn turn_end(&mut self, game: &mut Game, member: usize, _role: Role, rng: &mut fastrand::Rng) {
        let traitor = game.traitor() == Some(member);
        if traitor {
            let turn = game.change_counter("turn", 1);
            if turn == 1
                && let Some(at) = self.start
            {
                self.begun = true;
                Self::swallow(game, at, rng);
            }
        }
        if !self.begun || game.counter("turn") < 2 || game.party[member].dead && !traitor {
            return;
        }
        if game.counter("held") > 0 {
            if traitor {
                game.change_counter("held", -1);
            }
            return;
        }
        let dice = match game.counter("turn") {
            ..=2 => 0,
            3 => 2,
            4 => 3,
            _ => 4,
        };
        if dice == 0 {
            self.owed = (member, 1);
            self.collapse(game, rng);
            return;
        }
        game.roll_card(
            RollCard::new(COLLAPSE, member, "The Abyss spreads", RollDice::Fixed(dice))
                .text("That many rooms next to the Abyss collapse into it.")
                .total(),
        );
    }

    fn rolled(
        &mut self,
        game: &mut Game,
        key: &str,
        _row: usize,
        total: u32,
        member: usize,
        rng: &mut fastrand::Rng,
    ) {
        if key == COLLAPSE {
            self.owed = (member, total);
            self.collapse(game, rng);
        }
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        let beside = game
            .room_of(member)
            .is_some_and(|at| ruin::touches_by_door(game, &game.room_id_of(member), at));
        if game.role(member) == Role::Hero && beside && game.held(member, "holy_symbol") > 0 {
            vec![HauntOption::new(
                SACRIFICE,
                "Cast the Holy Symbol into the Abyss",
            )]
        } else {
            Vec::new()
        }
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, _rng: &mut fastrand::Rng) {
        if id == SACRIFICE && game.take_item(member, "holy_symbol") {
            game.set_counter("held", 1);
        }
    }
}
