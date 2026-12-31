//! Haunt 11, Let Them In.

use data::{Area, Stat};
use house::Pos;

use super::{Room, heroes_win};
use crate::game::{DefeatResult, Foe, Game, HauntOption, HauntScript, Hit, Outcome};
use crate::haunt::Role;

const WAITING: &str = "specter_token";
const OPEN: &str = "open_window";

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Specters {
    released: bool,
}

impl Specters {
    fn waiting(game: &Game) -> Vec<Room> {
        let mut rooms: Vec<Room> = game
            .tokens
            .iter()
            .filter(|(_, tokens)| tokens.iter().any(|token| token == WAITING))
            .map(|(&at, _)| at)
            .collect();
        rooms.sort_by_key(|&(area, pos)| (area, pos.x, pos.y));
        rooms
    }

    fn wait_at(game: &mut Game, at: Room) {
        game.tokens.entry(at).or_default().push(WAITING.to_owned());
    }

    fn windowed(game: &Game, at: Room) -> bool {
        game.house
            .board(at.0)
            .is_some_and(|board| board.has_outside_window(at.1))
    }

    fn let_in(&mut self, game: &mut Game, at: Room) {
        if let Some(tokens) = game.tokens.get_mut(&at)
            && let Some(place) = tokens.iter().position(|token| token == WAITING)
        {
            tokens.remove(place);
            self.released = true;
            game.spawn_haunt_monster("specter", at.0, at.1, 1);
            game.notice("A Specter comes in");
        }
    }

    fn madman_at_work(&mut self, game: &mut Game, token: u32) {
        if game.living_monsters("madman").contains(&token)
            && let Some(at) = game.monster_room(token)
        {
            self.let_in(game, at);
        }
    }
}

impl HauntScript for Specters {
    fn setup(&mut self, game: &mut Game, _rng: &mut fastrand::Rng) {
        if let Some(traitor) = game.traitor() {
            game.take_item(traitor, "madman");
            if let Some((area, pos)) = game.room_of(traitor) {
                game.spawn_haunt_monster("madman", area, pos, 1);
            }
        }
        let windows: Vec<Room> = game
            .open_rooms()
            .into_iter()
            .filter(|(id, area, pos)| id == "entrance_hall" || Self::windowed(game, (*area, *pos)))
            .map(|(_, area, pos)| (area, pos))
            .collect();
        for at in windows {
            Self::wait_at(game, at);
        }
    }

    fn on_room_discovered(
        &mut self,
        game: &mut Game,
        area: Area,
        pos: Pos,
        _rng: &mut fastrand::Rng,
    ) {
        if Self::windowed(game, (area, pos)) {
            Self::wait_at(game, (area, pos));
        }
    }

    fn monster_turn(&mut self, game: &mut Game, token: u32, _rng: &mut fastrand::Rng) {
        self.madman_at_work(game, token);
    }

    fn monster_moved(&mut self, game: &mut Game, token: u32, _rng: &mut fastrand::Rng) {
        self.madman_at_work(game, token);
    }

    fn monster_targets(&self, game: &Game, token: u32) -> Option<Vec<Room>> {
        let waiting = Self::waiting(game);
        (game.living_monsters("madman").contains(&token) && !waiting.is_empty()).then_some(waiting)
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
            // The Madman has other things to do until they are all in.
            (Foe::Monster(token), _) if game.living_monsters("madman").contains(&token) => {
                Self::waiting(game).is_empty()
            }
            (Foe::Explorer(member), Foe::Monster(token))
                if game.living_monsters("specter").contains(&token) =>
            {
                game.held(member, "ring") > 0
            }
            _ => true,
        }
    }

    /// The Ring banishes what it beats.
    fn defeat_result(&mut self, game: &Game, hit: &Hit) -> Option<DefeatResult> {
        let specter = game.living_monsters("specter").contains(&hit.token);
        (specter && game.held(game.active, "ring") > 0).then_some(DefeatResult::Kill)
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        let here = game.room_of(member);
        if game.role(member) != Role::Hero
            && game.moves_left > 0
            && here.is_some_and(|here| Self::waiting(game).contains(&here))
        {
            vec![HauntOption::new(OPEN, "Open the window (1 move)")]
        } else {
            Vec::new()
        }
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, _rng: &mut fastrand::Rng) {
        if id == OPEN
            && let Some(at) = game.room_of(member)
        {
            game.moves_left = game.moves_left.saturating_sub(1);
            self.let_in(game, at);
        }
    }

    fn check_win(&mut self, game: &Game) -> Option<Outcome> {
        (self.released
            && Self::waiting(game).is_empty()
            && game.living_monsters("specter").is_empty())
        .then(|| heroes_win("every Specter is banished"))
    }
}
