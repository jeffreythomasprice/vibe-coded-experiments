//! Haunt 37, Checkmate.

use data::{Area, Stat};
use house::Pos;

use super::{Room, heroes_win, traitor_wins};
use crate::game::{Game, HauntOption, HauntScript, RollCard, RollDice};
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
const DEATH: &str = "checkmate:death:";
const REDO: &str = "checkmate:redo:";
const HERO: &str = "checkmate:hero:";
const SEAL_ROLL: &str = "checkmate:seal";

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Checkmate {
    /// The heroes the traitor may put Death with.
    seats: Vec<usize>,
    /// Death's total so far, by token, while the game is played.
    theirs: Vec<(u32, u32)>,
}

impl Checkmate {
    /// Death sits down to play: its roll first, then the hero's.
    fn play(&mut self, game: &mut Game, death: u32) {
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
        let roller = game.villain_roller();
        self.theirs.retain(|each| each.0 != death);
        self.theirs.push((death, 0));
        game.roll_card(
            RollCard::new(
                format!("{DEATH}{death}:{player}"),
                roller,
                "Death's moves",
                RollDice::Fixed(dice),
            )
            .text(format!(
                "Death rolls {dice} dice against {}; blank dice are rolled again.",
                game.name_of(player)
            ))
            .total(),
        );
    }

    /// The hero's side of the game, once Death's dice are done.
    fn answer(&mut self, game: &mut Game, death: u32, player: usize) {
        let book = i32::from(game.held(player, "book") > 0);
        game.roll_card(
            RollCard::new(
                format!("{HERO}{death}:{player}"),
                player,
                "Play Death at chess",
                RollDice::Trait(Stat::Knowledge, book),
            )
            .text("Beat Death's total to win; fall short and the heroes suffer.")
            .total(),
        );
    }

    fn scored(&mut self, game: &mut Game, death: u32, mine: u32) {
        let theirs = self
            .theirs
            .iter()
            .find(|each| each.0 == death)
            .map_or(0, |each| each.1);
        self.theirs.retain(|each| each.0 != death);
        game.note_card(format!("Death rolls {theirs} against {mine}"));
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

    fn monster_turn(&mut self, game: &mut Game, token: u32, _rng: &mut fastrand::Rng) {
        self.play(game, token);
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
        let numbers = |rest: &str| {
            let mut parts = rest.split(':').map(|part| part.parse::<u32>().ok());
            (parts.next().flatten(), parts.next().flatten())
        };
        if let Some(rest) = key.strip_prefix(DEATH) {
            let (Some(death), Some(player)) = numbers(rest) else {
                return;
            };
            let blanks = game
                .card
                .as_ref()
                .and_then(|card| card.resolution.rolled())
                .map_or(0, |rolled| {
                    rolled.faces.iter().filter(|&&face| face == 0).count()
                });
            if let Some(each) = self.theirs.iter_mut().find(|each| each.0 == death) {
                each.1 = total;
            }
            if blanks > 0 {
                let roller = game.villain_roller();
                game.roll_card(
                    RollCard::new(
                        format!("{REDO}{death}"),
                        roller,
                        "Death cheats",
                        RollDice::Fixed(u32::try_from(blanks).unwrap_or(1)),
                    )
                    .text("Death rolls its blank dice again; the total is added.")
                    .total(),
                );
            }
            self.answer(game, death, player as usize);
        } else if let Some(rest) = key.strip_prefix(REDO) {
            if let (Some(death), _) = numbers(rest)
                && let Some(each) = self.theirs.iter_mut().find(|each| each.0 == death)
            {
                each.1 += total;
            }
        } else if let Some(rest) = key.strip_prefix(HERO) {
            if let (Some(death), _) = numbers(rest) {
                self.scored(game, death, total);
            }
        } else if key == SEAL_ROLL && row == 0 && game.take_item(member, SEAL) {
            game.change_counter("broken", 1);
        }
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

    fn step(&mut self, game: &mut Game, id: &str, member: usize, _rng: &mut fastrand::Rng) {
        if id == BREAK {
            game.roll_card(
                RollCard::new(
                    SEAL_ROLL,
                    member,
                    "Break a Holy Seal",
                    RollDice::Trait(Stat::Sanity, 0),
                )
                .text("Sanity 4+ breaks the seal, weakening Death.")
                .pass(4, "The seal breaks", "The seal holds"),
            );
        }
    }
}
