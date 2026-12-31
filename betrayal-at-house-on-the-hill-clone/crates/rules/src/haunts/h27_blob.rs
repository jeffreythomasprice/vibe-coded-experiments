//! Haunt 27, Amok Flesh.

use data::Stat;

use super::Room;
use crate::game::{Foe, Game, HauntOption, HauntScript, RollCard, RollDice};
use crate::haunt::Role;

const BLOB: &str = "blob_token";
const SPENT: &str = "spent_token";
const PERSON: &str = "blob_person";
const BALL: &str = "crystal_ball";
const EXAMINE: &str = "examine_blob";
const SEARCH: &str = "find_ingredient";
const THROW: &str = "throw_ingredient";
const SPREAD: &str = "blob:spread";
const STUDY: &str = "blob:examine";
const FOUND: &str = "blob:ingredient";
const SOURCES: [&str; 12] = [
    "attic",
    "conservatory",
    "furnace_room",
    "gardens",
    "library",
    "research_laboratory",
    "operating_laboratory",
    "junk_room",
    "kitchen",
    "larder",
    "storeroom",
    "wine_cellar",
];

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Blob {
    start: Option<Room>,
    grown: bool,
}

fn has(game: &Game, at: Room, token: &str) -> bool {
    game.tokens
        .get(&at)
        .is_some_and(|tokens| tokens.iter().any(|each| each == token))
}

impl Blob {
    fn cover(game: &mut Game, at: Room) {
        if !has(game, at, BLOB) {
            game.tokens.entry(at).or_default().push(BLOB.to_owned());
        }
    }

    /// Whoever is where the Blob is becomes part of it.
    fn engulf(game: &mut Game) {
        for member in 0..game.party.len() {
            let caught = !game.party[member].dead
                && !game.has_state(member, PERSON)
                && game.room_of(member).is_some_and(|at| has(game, at, BLOB));
            if !caught {
                continue;
            }
            let items: Vec<u32> = game.party[member]
                .inventory
                .items()
                .iter()
                .map(cards::Item::serial)
                .collect();
            for serial in items {
                let explorer = &mut game.party[member];
                explorer.inventory.remove(serial, &mut explorer.stats);
            }
            game.add_state(member, PERSON);
            game.join_villains(member);
            game.notice(format!("{} is a Blob Person", game.name_of(member)));
        }
        game.check_outcome();
    }

    fn grow(&mut self, game: &mut Game) {
        if !self.grown {
            self.grown = true;
            if let Some(at) = self.start {
                Self::cover(game, at);
                for room in game.rooms_beside(at, false) {
                    Self::cover(game, room);
                }
            }
            return;
        }
        let mut next = Vec::new();
        for (&at, tokens) in &game.tokens {
            if tokens.iter().any(|token| token == BLOB) {
                next.extend(game.rooms_beside(at, false));
            }
        }
        next.sort_by_key(|&(area, pos)| (area, pos.x, pos.y));
        for at in next {
            Self::cover(game, at);
        }
    }

    fn beside_blob(game: &Game, member: usize) -> Vec<Room> {
        game.room_of(member).map_or_else(Vec::new, |at| {
            game.rooms_beside(at, false)
                .into_iter()
                .filter(|&room| has(game, room, BLOB))
                .collect()
        })
    }
}

impl HauntScript for Blob {
    fn setup(&mut self, game: &mut Game, _rng: &mut fastrand::Rng) {
        let holder = game.holder_of(BALL);
        self.start = holder.and_then(|holder| game.room_of(holder)).or_else(|| {
            let room = game.haunt.as_ref().map(|haunt| haunt.room.clone())?;
            game.house.find(&room)
        });
        if let Some(holder) = holder {
            game.take_item(holder, BALL);
        }
    }

    fn round_end(&mut self, game: &mut Game, _rng: &mut fastrand::Rng) {
        self.grow(game);
        Self::engulf(game);
        let card = RollCard::new(
            SPREAD,
            game.villain_roller(),
            "The Blob spreads",
            RollDice::Fixed(1),
        )
        .text("Roll 1 die: on a 2 the Blob spreads a second time")
        .pass(2, "The Blob spreads again", "It holds");
        game.roll_card(card);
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
            SPREAD if total >= 2 => {
                self.grow(game);
                Self::engulf(game);
            }
            STUDY if row == 0 => {
                game.change_counter("study", 1);
            }
            FOUND if row == 0 => {
                if let Some(at) = game.room_of(member) {
                    game.tokens.entry(at).or_default().push(SPENT.to_owned());
                    game.grant(member, "ingredient");
                }
            }
            _ => {}
        }
    }

    fn on_enter_room(
        &mut self,
        game: &mut Game,
        _member: usize,
        _area: data::Area,
        _pos: house::Pos,
        _rng: &mut fastrand::Rng,
    ) {
        Self::engulf(game);
    }

    fn speed(&self, game: &Game, member: usize, speed: u32) -> u32 {
        if game.has_state(member, PERSON) {
            2
        } else {
            speed
        }
    }

    fn may_attack(
        &self,
        game: &Game,
        _attacker: Foe,
        defender: Foe,
        _stat: Option<Stat>,
        _weapon: Option<&str>,
    ) -> bool {
        !matches!(defender, Foe::Explorer(member) if game.has_state(member, PERSON))
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        let mut actions = Vec::new();
        if game.role(member) != Role::Hero {
            return actions;
        }
        let players = i64::try_from(game.party.len()).unwrap_or(0);
        let near = !Self::beside_blob(game, member).is_empty();
        if game.counter("study") < players {
            if near && !game.acted(EXAMINE) {
                actions.push(HauntOption::new(EXAMINE, "Examine the Blob (Knowledge 3+)"));
            }
            return actions;
        }
        let fresh = game.room_of(member).is_some_and(|at| !has(game, at, SPENT));
        if fresh && SOURCES.contains(&game.room_id_of(member).as_str()) && !game.acted(SEARCH) {
            actions.push(HauntOption::new(
                SEARCH,
                "Search for an ingredient (Knowledge 3+)",
            ));
        }
        if near && game.held(member, "ingredient") > 0 && game.moves_left > 0 {
            actions.push(HauntOption::new(THROW, "Throw an ingredient in (1 move)"));
        }
        actions
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, _rng: &mut fastrand::Rng) {
        match id {
            EXAMINE => {
                let card = RollCard::new(
                    STUDY,
                    member,
                    "Examine the Blob",
                    RollDice::Trait(Stat::Knowledge, 0),
                )
                .text("Roll Knowledge: 3 or more learns something of it")
                .pass(3, "You learn more", "Nothing new");
                game.roll_card(card);
            }
            SEARCH => {
                let card = RollCard::new(
                    FOUND,
                    member,
                    "Search for an ingredient",
                    RollDice::Trait(Stat::Knowledge, 0),
                )
                .text("Roll Knowledge: 3 or more finds an ingredient")
                .pass(3, "An ingredient", "Nothing here");
                game.roll_card(card);
            }
            THROW => {
                if game.take_item(member, "ingredient") {
                    game.moves_left = game.moves_left.saturating_sub(1);
                    game.change_counter("thrown", 1);
                    game.check_outcome();
                }
            }
            _ => {}
        }
    }
}
