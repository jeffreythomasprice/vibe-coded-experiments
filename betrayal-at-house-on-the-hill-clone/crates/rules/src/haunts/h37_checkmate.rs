//! Haunt 37, Checkmate.

use data::{Area, Stat};
use house::Pos;

use super::{Room, heroes_win, traitor_wins};
use crate::game::{Game, HauntOption, HauntScript};
use crate::haunt::Role;

/// The rooms that hold Holy Seals.
const SEALED: [&str; 5] = [
    "vault",
    "crypt",
    "research_laboratory",
    "operating_laboratory",
    "game_room",
];
const SEAL: &str = "holy_seal";
const BREAK: &str = "break_seal";
const SEAT: &str = "death_sits_with";
/// What Death rolls before any seal is broken.
const SKILL: u32 = 8;

#[derive(Default)]
pub(super) struct Checkmate {
    /// The heroes the traitor may put Death with.
    seats: Vec<usize>,
}

impl Checkmate {
    /// Death's dice, rerolling the blank ones once.
    fn cheat(dice: u32, rng: &mut fastrand::Rng) -> u32 {
        let mut faces = cards::dice::roll(dice, rng);
        for face in &mut faces {
            if *face == 0 {
                *face = cards::dice::roll(1, rng)[0];
            }
        }
        cards::dice::total(&faces)
    }

    fn play(game: &mut Game, death: u32, rng: &mut fastrand::Rng) {
        let at = game.monster_room(death);
        let player = game
            .heroes()
            .into_iter()
            .filter(|&hero| game.room_of(hero) == at)
            .max_by_key(|&hero| game.party[hero].stats.get(Stat::Knowledge).value());
        let Some(player) = player else {
            game.finish(traitor_wins("nobody sits down to the game"));
            return;
        };
        let weight = if game.party.len() <= 4 { 2 } else { 1 };
        let broken = u32::try_from(game.counter("broken")).unwrap_or(0);
        let dice = SKILL.saturating_sub(broken * weight).max(1);
        let theirs = Self::cheat(dice, rng);
        let book = i32::from(game.held(player, "book") > 0);
        let mine = game.trait_roll(player, Stat::Knowledge, book, rng);
        game.notice(format!("Death rolls {theirs} against {mine}"));
        if mine > theirs {
            game.finish(heroes_win("checkmate"));
            return;
        }
        let (sanity, might) = match theirs - mine {
            0 => return,
            1..3 => (1, 0),
            3..5 => (0, 1),
            _ => (1, 1),
        };
        for hero in game.heroes() {
            game.change_trait(hero, Stat::Sanity, -sanity);
            game.change_trait(hero, Stat::Might, -might);
        }
    }
}

impl Checkmate {
    /// Death is put in the room of the hero.
    fn sit(game: &mut Game, hero: Option<usize>) {
        if let Some((area, pos)) = hero.and_then(|hero| game.room_of(hero)) {
            game.spawn_haunt_monster("death", area, pos, 1);
        }
    }
}

impl HauntScript for Checkmate {
    fn setup(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        self.seats = game.heroes();
        match game.traitor().filter(|_| self.seats.len() > 1) {
            Some(traitor) => {
                let names = self.seats.iter().map(|&hero| game.name_of(hero)).collect();
                game.ask(traitor, SEAT, "Which hero does Death sit down with?", names);
            }
            None => {
                let hero = rng.choice(self.seats.iter().copied());
                Self::sit(game, hero);
            }
        }
        for at in game.found(&SEALED) {
            game.drop_at(at, SEAL);
        }
    }

    fn chose(
        &mut self,
        game: &mut Game,
        key: &str,
        option: usize,
        _member: usize,
        _rng: &mut fastrand::Rng,
    ) {
        if key == SEAT {
            Self::sit(game, self.seats.get(option).copied());
        }
    }

    fn on_room_discovered(
        &mut self,
        game: &mut Game,
        area: Area,
        pos: Pos,
        _rng: &mut fastrand::Rng,
    ) {
        if SEALED.contains(&game.room_name(area, pos).as_str()) {
            game.drop_at((area, pos), SEAL);
        }
    }

    fn monster_turn(&mut self, game: &mut Game, token: u32, rng: &mut fastrand::Rng) {
        Self::play(game, token, rng);
    }

    /// The traitor may not come near the board.
    fn may_enter(&self, game: &Game, member: Option<usize>, room: Room) -> bool {
        let board = game
            .living_monsters("death")
            .first()
            .and_then(|&death| game.monster_room(death));
        Some(room) != board || member.is_none_or(|member| game.role(member) == Role::Hero)
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        if game.role(member) == Role::Hero && game.held(member, SEAL) > 0 && !game.acted(BREAK) {
            vec![HauntOption::new(BREAK, "Break a Holy Seal (Sanity 4+)")]
        } else {
            Vec::new()
        }
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, rng: &mut fastrand::Rng) {
        if id == BREAK
            && game.trait_roll(member, Stat::Sanity, 0, rng) >= 4
            && game.take_item(member, SEAL)
        {
            game.change_counter("broken", 1);
        }
    }
}
