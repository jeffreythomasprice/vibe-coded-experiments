//! Haunt 10, Family Gathering.

use data::{CardKind, Stat};

use super::{Room, heroes_win};
use crate::game::{DefeatResult, Game, HauntScript, Hit, Outcome, RollCard, RollDice};
use crate::monsters::Mover;

/// The rooms that mattered to the Zombies in life.
const ZOMBIE: &str = "place_zombie";
const REST: &str = "zombie_rest:";
const DEAR: [&str; 6] = [
    "master_bedroom",
    "chapel",
    "conservatory",
    "game_room",
    "library",
    "attic",
];

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Family {
    /// Rooms that already hold a Zombie.
    taken: Vec<Room>,
    begun: bool,
    /// The Zombie now moving and the hero it has seen and is going for.
    pursued: Option<(u32, usize)>,
    /// Zombies the traitor has yet to put down, and the rooms to choose from.
    to_place: usize,
    omen: Vec<Room>,
    others: Vec<Room>,
}

impl Family {
    fn zombies(game: &Game) -> Vec<u32> {
        game.living_monsters("zombie")
    }

    /// Asks the traitor for the room of the next Zombie: one with an omen symbol and no
    /// Zombie yet, then one with no event symbol, then any of those.
    fn ask_next(&mut self, game: &mut Game) {
        let Some(traitor) = game.traitor().filter(|_| self.to_place > 0) else {
            return;
        };
        let rooms = if !self.omen.is_empty() {
            self.omen.clone()
        } else if !self.others.is_empty() {
            self.others.clone()
        } else {
            return;
        };
        let prompt = format!("Where does a Zombie rise? ({} to go)", self.to_place);
        game.ask_room(traitor, ZOMBIE, &prompt, rooms, Vec::new());
    }

    /// The closest heroes in line of sight of the room.
    fn seen(game: &Game, at: Room) -> Vec<usize> {
        let sight = game.sight_rooms(at);
        let visible: Vec<(u32, usize)> = game
            .heroes()
            .into_iter()
            .filter(|&hero| game.room_of(hero).is_some_and(|room| sight.contains(&room)))
            .map(|hero| {
                (
                    game.room_of(hero)
                        .map_or(u32::MAX, |room| at.1.distance(room.1)),
                    hero,
                )
            })
            .collect();
        let nearest = visible.iter().map(|each| each.0).min();
        visible
            .into_iter()
            .filter(|each| Some(each.0) == nearest)
            .map(|each| each.1)
            .collect()
    }

    /// Whom the Zombie with this token is bound for: the one it has been after this turn,
    /// or else the closest it can see.
    fn quarry(&self, game: &Game, token: u32) -> Vec<usize> {
        if let Some((_, hero)) = self
            .pursued
            .filter(|&(each, hero)| each == token && !game.party[hero].dead)
        {
            return vec![hero];
        }
        game.monster_room(token)
            .map_or_else(Vec::new, |at| Self::seen(game, at))
    }

    /// The Zombie tries not to stay where it remembers.
    fn linger(&mut self, game: &mut Game, token: u32) {
        if !Self::zombies(game).contains(&token) {
            return;
        }
        let Some(at) = game.monster_room(token) else {
            return;
        };
        let free = game
            .monsters
            .iter()
            .any(|each| each.monster.token == token && each.kind.mover != Mover::Nobody);
        if !free || self.taken.contains(&at) || !DEAR.contains(&game.room_name(at.0, at.1).as_str())
        {
            return;
        }
        let member = game.villain_roller();
        game.roll_card(
            RollCard::new(
                format!("{REST}{token}"),
                member,
                "The Zombie lingers",
                RollDice::Fixed(3),
            )
            .text("A total of 4+ and it moves on. Less, and it stays where it remembers, at peace.")
            .pass(4, "The Zombie moves on", "The Zombie stays"),
        );
    }

    /// The Zombie's roll to move on came out: it stays, or goes on.
    fn rested(&mut self, game: &mut Game, token: u32) {
        let Some(at) = game.monster_room(token) else {
            return;
        };
        if self.taken.contains(&at) || !Self::zombies(game).contains(&token) {
            return;
        }
        self.taken.push(at);
        if let Some(each) = game.monsters.iter_mut().find(|e| e.monster.token == token) {
            each.kind.mover = Mover::Nobody;
            each.kind.attacks = false;
            each.kind.slows = false;
        }
        game.change_counter("trapped", 1);
        game.notice("A Zombie is at peace");
    }
}

impl HauntScript for Family {
    fn rolled(
        &mut self,
        game: &mut Game,
        key: &str,
        row: usize,
        _total: u32,
        _member: usize,
        _rng: &mut fastrand::Rng,
    ) {
        if row != 0
            && let Some(token) = key
                .strip_prefix(REST)
                .and_then(|part| part.parse::<u32>().ok())
        {
            self.rested(game, token);
        }
    }

    fn setup(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        if let Some(traitor) = game.traitor() {
            let at = game.room_of(traitor);
            game.take_item(traitor, "madman");
            game.kill(traitor);
            if let Some((area, pos)) = at {
                game.spawn_haunt_monster("madman", area, pos, 1);
            }
        }
        let mut omen = Vec::new();
        let mut others = Vec::new();
        for (id, area, pos) in game.open_rooms() {
            match game.room_cards.get(&id).copied().flatten() {
                Some(CardKind::Omen) => omen.push((area, pos)),
                Some(CardKind::Event) => {}
                _ => others.push((area, pos)),
            }
        }
        if game.traitor().is_some() && !(omen.is_empty() && others.is_empty()) {
            self.omen = omen;
            self.others = others;
            self.to_place = game.party.len();
            self.ask_next(game);
            self.begun = true;
            return;
        }
        rng.shuffle(&mut omen);
        rng.shuffle(&mut others);
        let mut rooms = omen;
        rooms.extend(others);
        for index in 0..game.party.len() {
            if let Some(&(area, pos)) = rooms.get(index % rooms.len().max(1)) {
                game.spawn_haunt_monster("zombie", area, pos, 1);
            }
        }
        self.begun = true;
    }

    fn picked(
        &mut self,
        game: &mut Game,
        key: &str,
        at: Room,
        _member: usize,
        _rng: &mut fastrand::Rng,
    ) {
        if key != ZOMBIE || self.to_place == 0 {
            return;
        }
        self.to_place -= 1;
        game.spawn_haunt_monster("zombie", at.0, at.1, 1);
        // No more than one to a room until every room has one.
        self.omen.retain(|&room| room != at);
        if self.omen.is_empty() {
            self.others.retain(|&room| room != at);
        }
        self.ask_next(game);
    }

    fn monster_turn(&mut self, game: &mut Game, token: u32, _rng: &mut fastrand::Rng) {
        self.pursued = None;
        self.linger(game, token);
    }

    fn monster_moved(&mut self, game: &mut Game, token: u32, _rng: &mut fastrand::Rng) {
        self.linger(game, token);
        if Self::zombies(game).contains(&token)
            && self.pursued.is_none_or(|(each, _)| each != token)
        {
            self.pursued = self.quarry(game, token).first().map(|&hero| (token, hero));
        }
    }

    fn monster_targets(&self, game: &Game, token: u32) -> Option<Vec<Room>> {
        if !Self::zombies(game).contains(&token) {
            return None;
        }
        let rooms: Vec<Room> = self
            .quarry(game, token)
            .into_iter()
            .filter_map(|hero| game.room_of(hero))
            .collect();
        (!rooms.is_empty()).then_some(rooms)
    }

    /// Once it sees a hero it has to close on them, and it goes no further than them.
    fn monster_rooms(&self, game: &Game, token: u32, rooms: &mut Vec<Room>) -> bool {
        if !Self::zombies(game).contains(&token) {
            return false;
        }
        let Some(at) = game.monster_room(token) else {
            return false;
        };
        if game
            .heroes()
            .into_iter()
            .any(|hero| game.room_of(hero) == Some(at))
        {
            rooms.clear();
            return false;
        }
        let targets: Vec<Room> = self
            .quarry(game, token)
            .into_iter()
            .filter_map(|hero| game.room_of(hero))
            .collect();
        if targets.is_empty() {
            return false;
        }
        rooms.retain(|&room| {
            targets
                .iter()
                .any(|&target| game.rooms_between(room, target) < game.rooms_between(at, target))
        });
        true
    }

    /// Only wounds to the body count against the Madman.
    fn defeat_result(&mut self, game: &Game, hit: &Hit) -> Option<DefeatResult> {
        let madman = game.living_monsters("madman").contains(&hit.token);
        (madman && matches!(hit.stat, Some(Stat::Sanity | Stat::Knowledge)))
            .then_some(DefeatResult::NoEffect)
    }

    fn check_win(&mut self, game: &Game) -> Option<Outcome> {
        let all = i64::try_from(Self::zombies(game).len()).unwrap_or(0);
        (self.begun && all > 0 && game.counter("trapped") >= all)
            .then(|| heroes_win("every Zombie is trapped"))
    }
}
