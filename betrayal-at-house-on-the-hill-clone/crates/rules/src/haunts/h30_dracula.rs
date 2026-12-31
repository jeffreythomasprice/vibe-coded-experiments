//! Haunt 30, Tomb of Dracula.

use std::collections::HashMap;

use data::{Area, Stat};
use house::Pos;

use super::{Room, by_distance, heroes_win};
use crate::game::{
    ContestSide, FightReport, Foe, Game, HauntOption, HauntScript, Outcome, RollCard, RollDice,
    parse_place, place_key,
};
use crate::haunt::Role;
use crate::monsters::Mover;

const SUNRISE: &str = "dracula:sun";
const WARD: &str = "dracula:ward:";
const WARDED: &str = "dracula:warded:";
const TOMB: &str = "dracula_tomb";
const PUSH: &str = "push_vampire";
const PULL: &str = "pull_victim";
const DOMINATE: &str = "dominate:";
const DOMINATE_KEY: &str = "dominate_will";

/// What follows a Vampire's win of a contest of wills.
#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
enum After {
    /// The game's Vampire draws the hero into its room.
    Draw(Room),
    /// A player may draw the hero into the Vampire's room.
    Offer(usize, Room),
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Dracula {
    /// Where each Vampire monster was last, to turn it back to.
    last: HashMap<u32, Room>,
    /// The same for the Vampires who are explorers.
    walked: HashMap<usize, Room>,
    /// A Vampire being driven back: which, by whom, and how many rooms more.
    push: Option<(Foe, usize, u32)>,
    /// Who may be pulled where by the Vampire that has bent them.
    pull: Option<(usize, Room)>,
    /// The contest of wills under way, and what comes of the Vampire winning it.
    dominating: Option<(usize, After)>,
    begun: bool,
}

impl Dracula {
    fn vampires(game: &Game) -> Vec<u32> {
        let mut all = game.living_monsters("dracula");
        all.extend(game.living_monsters("bride"));
        all
    }

    /// Whether the room is one a Vampire must brace itself to enter.
    fn warded(game: &Game, room: Room) -> bool {
        game.house.find("chapel") == Some(room)
            || game.holder_of("holy_symbol").is_some_and(|member| {
                game.role(member) == Role::Hero && game.room_of(member) == Some(room)
            })
    }

    fn wake(game: &mut Game, awake: bool) {
        for each in &mut game.monsters {
            if each.kind.def.as_deref() == Some("dracula") {
                each.kind.attacks = awake;
                each.kind.mover = if awake { Mover::Traitor } else { Mover::Nobody };
            }
        }
    }

    /// Whether the character with this id is a man.
    fn male(game: &Game, id: &str) -> Option<bool> {
        game.data
            .characters
            .iter()
            .find(|each| each.id == id)
            .map(|each| each.sex == data::CharacterSex::Male)
    }

    /// The heroes of the other sex in the room or through a door from it, whom a
    /// Vampire in it can dominate.
    fn prey(game: &Game, at: Room, male: bool) -> Vec<usize> {
        let near = game.rooms_beside(at, false);
        game.heroes()
            .into_iter()
            .filter(|&hero| {
                game.room_of(hero)
                    .is_some_and(|room| room == at || near.contains(&room))
            })
            .filter(|&hero| Self::male(game, &game.party[hero].id) == Some(!male))
            .collect()
    }

    /// The room of a Vampire monster, and those it can dominate.
    fn monster_prey(game: &Game, token: u32) -> Option<(Room, Vec<usize>)> {
        if !Self::vampires(game).contains(&token) {
            return None;
        }
        let asleep = game.living_monsters("dracula").contains(&token) && game.counter("turn") < 2;
        let each = game
            .monsters
            .iter()
            .find(|each| each.monster.token == token)?;
        if asleep || each.monster.stunned {
            return None;
        }
        // The count is a man and his bride a woman.
        let male = game.living_monsters("dracula").contains(&token);
        Some((each.at, Self::prey(game, each.at, male)))
    }

    fn sanity(game: &Game, token: u32) -> u32 {
        game.monsters
            .iter()
            .find(|each| each.monster.token == token)
            .and_then(|each| each.kind.stat(Stat::Sanity))
            .unwrap_or(0)
    }

    /// Begins a contest of wills, the Vampire's call against the hero's Sanity, with roll
    /// aids for those who have them. [`Self::settle`] hears the result.
    fn dominate(
        &mut self,
        game: &mut Game,
        call: ContestSide,
        hero: usize,
        after: After,
        rng: &mut fastrand::Rng,
    ) {
        self.dominating = Some((hero, after));
        let will = game.hero_side(hero, Stat::Sanity);
        game.start_contest(DOMINATE_KEY, Vec::new(), call, will, rng);
    }

    /// A contest of wills is over. A hero who loses it loses Speed, and may be drawn to the
    /// Vampire.
    fn settle(&mut self, game: &mut Game, call: u32, will: u32, rng: &mut fastrand::Rng) {
        let Some((hero, after)) = self.dominating.take() else {
            return;
        };
        if call <= will {
            game.notice(format!("{} resists", game.name_of(hero)));
            return;
        }
        let drop = i32::try_from(call - will).unwrap_or(1);
        game.party[hero].stats.get_mut(Stat::Speed).adjust(-drop);
        game.notice(format!("{} falls under its sway", game.name_of(hero)));
        if game.party[hero].stats.get(Stat::Speed).is_dead() {
            Self::turn(game, hero);
            if let Some(at) = game.room_of(hero) {
                self.walked.insert(hero, at);
            }
            return;
        }
        match after {
            After::Draw(at) => game.place_explorer(hero, at, rng),
            After::Offer(chooser, at) => self.offer_pull(game, chooser, hero, at),
        }
    }

    /// Asks whether to draw the hero into the Vampire's room.
    fn offer_pull(&mut self, game: &mut Game, chooser: usize, hero: usize, to: Room) {
        if game.room_of(hero) == Some(to) {
            return;
        }
        self.pull = Some((hero, to));
        let prompt = format!("Draw {} into the Vampire's room?", game.name_of(hero));
        game.ask(
            chooser,
            PULL,
            &prompt,
            vec!["Yes".to_owned(), "No".to_owned()],
        );
    }

    fn room_of_foe(game: &Game, foe: Foe) -> Option<Room> {
        match foe {
            Foe::Explorer(member) => game.room_of(member),
            Foe::Monster(token) => game.monster_room(token),
        }
    }

    /// Asks the bearer of the Holy Symbol where to drive the Vampire next.
    fn ask_push(&mut self, game: &mut Game) {
        let Some((vampire, hero, left)) = self.push else {
            return;
        };
        let (Some(from), Some(at)) = (game.room_of(hero), Self::room_of_foe(game, vampire)) else {
            return;
        };
        let now = game.rooms_between(from, at).unwrap_or(0);
        let away: Vec<Room> = game
            .rooms_beside(at, false)
            .into_iter()
            .filter(|&room| game.rooms_between(from, room).is_some_and(|far| far > now))
            .collect();
        if left == 0 || away.is_empty() {
            self.push = None;
            return;
        }
        game.ask_room(
            hero,
            PUSH,
            &format!("Drive the Vampire back ({left} more)"),
            away,
            vec!["Leave it there".to_owned()],
        );
    }

    /// The hero rises again as a Vampire.
    fn turn(game: &mut Game, member: usize) {
        game.join_villains(member);
        game.party[member].stats.get_mut(Stat::Speed).heal();
        for stat in Stat::ALL {
            game.party[member].stats.get_mut(stat).adjust(1);
        }
        game.notice(format!("{} is a Vampire now", game.name_of(member)));
    }

    fn weaken(game: &mut Game) {
        for member in 0..game.party.len() {
            if game.role(member) != Role::Hero && !game.party[member].dead {
                for stat in Stat::ALL {
                    game.party[member].stats.get_mut(stat).adjust(-1);
                }
            }
        }
        for token in Self::vampires(game) {
            let Some(each) = game.monsters.iter_mut().find(|e| e.monster.token == token) else {
                continue;
            };
            for (_, value) in &mut each.kind.stats {
                *value = value.saturating_sub(1);
            }
            if each.kind.stats.iter().any(|&(_, value)| value == 0) {
                game.kill_monster(token);
            }
        }
        game.bury();
    }
}

impl HauntScript for Dracula {
    fn setup(&mut self, game: &mut Game, _rng: &mut fastrand::Rng) {
        let Some(traitor) = game.traitor() else {
            return;
        };
        for stat in Stat::ALL {
            game.party[traitor].stats.get_mut(stat).adjust(1);
        }
        let near: Vec<Room> = (0..game.party.len())
            .filter_map(|each| game.room_of(each))
            .collect();
        let pair = game.found(&["crypt", "graveyard"]);
        let tombs = if pair.is_empty() {
            let from = near.first().copied();
            // How far each room is from whoever is closest to it.
            let mut rooms: Vec<(u32, Room)> = from.map_or_else(Vec::new, |from| {
                by_distance(game, from, None)
                    .into_iter()
                    .filter(|(_, room)| !near.contains(room))
                    .map(|(_, room)| {
                        let closest = near
                            .iter()
                            .filter_map(|&one| game.rooms_between(one, room))
                            .min()
                            .unwrap_or(u32::MAX);
                        (closest, room)
                    })
                    .collect()
            });
            rooms.sort_by_key(|&(distance, _)| std::cmp::Reverse(distance));
            let farthest = rooms.first().map_or(0, |first| first.0);
            let wanted = 4.min(farthest);
            let far: Vec<Room> = rooms
                .iter()
                .filter(|&&(distance, _)| distance >= wanted)
                .map(|&(_, room)| room)
                .collect();
            far
        } else {
            pair
        };
        if tombs.len() > 1 {
            game.ask_room(traitor, TOMB, "Where does Dracula lie?", tombs, Vec::new());
            game.ask_in_secret();
        } else if let Some(&(area, pos)) = tombs.first() {
            game.spawn_haunt_monster("dracula", area, pos, 1);
        }
        if let Some((area, pos)) = game.room_of(traitor) {
            game.spawn_haunt_monster("bride", area, pos, 1);
        }
        for token in Self::vampires(game) {
            if let Some(at) = game.monster_room(token) {
                self.last.insert(token, at);
            }
        }
        if let Some(at) = game.room_of(traitor) {
            self.walked.insert(traitor, at);
        }
        Self::wake(game, false);
        self.begun = true;
    }

    fn plays_when_dead(&self, game: &Game, member: usize) -> bool {
        game.traitor() == Some(member)
    }

    fn turn_start(
        &mut self,
        game: &mut Game,
        member: usize,
        _role: Role,
        _rng: &mut fastrand::Rng,
    ) {
        if game.traitor() != Some(member) {
            return;
        }
        let turn = game.change_counter("turn", 1);
        if turn >= 2 {
            Self::wake(game, true);
        }
        if game.counter("sun") > 0 {
            Self::weaken(game);
        } else {
            let dice = u32::try_from(game.party.len()).unwrap_or(0);
            let need = u32::try_from(turn).unwrap_or(0);
            let card = RollCard::new(
                SUNRISE,
                game.villain_roller(),
                "Dawn",
                RollDice::Fixed(dice),
            )
            .text(format!(
                "Roll one die per player: less than {need} (the turn) and the sun comes up"
            ))
            .pass(need, "The night holds", "The sun comes up");
            game.roll_card(card);
        }
    }

    /// The game's Vampires dominate when that is the better blow, or the only one.
    fn monster_strike(&mut self, game: &mut Game, token: u32, rng: &mut fastrand::Rng) -> bool {
        let Some((at, prey)) = Self::monster_prey(game, token) else {
            return false;
        };
        let here = game
            .heroes()
            .into_iter()
            .any(|h| game.room_of(h) == Some(at));
        let worth: Vec<usize> = prey
            .into_iter()
            .filter(|&hero| {
                let stats = &game.party[hero].stats;
                !here || stats.get(Stat::Sanity).value() <= stats.get(Stat::Might).value()
            })
            .collect();
        let Some(hero) = rng.choice(worth) else {
            return false;
        };
        let call = game.dice_side("The Vampire", Stat::Sanity, Self::sanity(game, token));
        self.dominate(game, call, hero, After::Draw(at), rng);
        true
    }

    fn monster_options(&self, game: &Game, token: u32) -> Vec<HauntOption> {
        Self::monster_prey(game, token).map_or_else(Vec::new, |(_, prey)| {
            prey.into_iter()
                .map(|hero| {
                    HauntOption::new(
                        format!("{DOMINATE}{hero}"),
                        format!("Dominate {}", game.name_of(hero)),
                    )
                })
                .collect()
        })
    }

    fn monster_option(&mut self, game: &mut Game, token: u32, id: &str, rng: &mut fastrand::Rng) {
        let hero = id
            .strip_prefix(DOMINATE)
            .and_then(|s| s.parse::<usize>().ok());
        let (Some(hero), Some(at), Some(traitor)) =
            (hero, game.monster_room(token), game.traitor())
        else {
            return;
        };
        let call = game.dice_side("The Vampire", Stat::Sanity, Self::sanity(game, token));
        self.dominate(game, call, hero, After::Offer(traitor, at), rng);
    }

    /// Those who have become Vampires dominate on their own turns.
    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        let (Some(at), Some(male)) = (
            game.room_of(member),
            Self::male(game, &game.party[member].id),
        ) else {
            return Vec::new();
        };
        if game.role(member) == Role::Hero || game.attacked {
            return Vec::new();
        }
        Self::prey(game, at, male)
            .into_iter()
            .map(|hero| {
                HauntOption::new(
                    format!("{DOMINATE}{hero}"),
                    format!("Dominate {}", game.name_of(hero)),
                )
            })
            .collect()
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, rng: &mut fastrand::Rng) {
        let hero = id
            .strip_prefix(DOMINATE)
            .and_then(|s| s.parse::<usize>().ok());
        let (Some(hero), Some(at)) = (hero, game.room_of(member)) else {
            return;
        };
        game.attacked = true;
        let call = game.hero_side(member, Stat::Sanity);
        self.dominate(game, call, hero, After::Offer(member, at), rng);
    }

    fn contested(
        &mut self,
        game: &mut Game,
        key: &str,
        _args: &[u32],
        first: u32,
        second: u32,
        rng: &mut fastrand::Rng,
    ) {
        if key == DOMINATE_KEY {
            self.settle(game, first, second, rng);
        }
    }

    fn chose(
        &mut self,
        game: &mut Game,
        key: &str,
        option: usize,
        _member: usize,
        rng: &mut fastrand::Rng,
    ) {
        if key == PULL {
            if let Some((hero, to)) = self.pull.take()
                && option == 0
            {
                game.place_explorer(hero, to, rng);
            }
        } else if key == PUSH {
            self.push = None;
        }
    }

    fn picked(
        &mut self,
        game: &mut Game,
        key: &str,
        at: Room,
        _member: usize,
        rng: &mut fastrand::Rng,
    ) {
        if key == TOMB {
            game.spawn_haunt_monster("dracula", at.0, at.1, 1);
            if let Some(token) = game.living_monsters("dracula").first().copied() {
                self.last.insert(token, at);
            }
            Self::wake(game, game.counter("turn") >= 2);
            return;
        }
        if key != PUSH {
            return;
        }
        let Some((vampire, _, left)) = &mut self.push else {
            return;
        };
        *left = left.saturating_sub(1);
        match *vampire {
            Foe::Explorer(member) => {
                game.place_explorer(member, at, rng);
                self.walked.insert(member, at);
            }
            Foe::Monster(token) => {
                game.move_monster(token, at);
                self.last.insert(token, at);
            }
        }
        self.ask_push(game);
    }

    fn rolled(
        &mut self,
        game: &mut Game,
        key: &str,
        row: usize,
        _total: u32,
        _member: usize,
        rng: &mut fastrand::Rng,
    ) {
        if key == SUNRISE {
            if row == 1 {
                game.set_counter("sun", 1);
                game.note_card("The sun comes up");
            }
        } else if let Some(rest) = key.strip_prefix(WARD) {
            let mut parts = rest.split(':');
            let who = parts.next().and_then(|part| part.parse::<usize>().ok());
            let (Some(who), Some(at)) = (who, parse_place(&mut parts)) else {
                return;
            };
            match self.walked.get(&who).copied() {
                Some(back) if row == 1 => {
                    game.place_explorer(who, back, rng);
                }
                _ => {
                    self.walked.insert(who, at);
                }
            }
        } else if let Some(rest) = key.strip_prefix(WARDED) {
            let mut parts = rest.split(':');
            let token = parts.next().and_then(|part| part.parse::<u32>().ok());
            let (Some(token), Some(at)) = (token, parse_place(&mut parts)) else {
                return;
            };
            match self.last.get(&token).copied() {
                Some(back) if row == 1 => game.move_monster(token, back),
                _ => {
                    self.last.insert(token, at);
                }
            }
        }
    }

    /// Vampires who are explorers brace themselves as the others do.
    fn on_enter_room(
        &mut self,
        game: &mut Game,
        member: usize,
        area: Area,
        pos: Pos,
        _rng: &mut fastrand::Rng,
    ) {
        if game.role(member) == Role::Hero {
            return;
        }
        let at = (area, pos);
        if Self::warded(game, at) {
            let card = RollCard::new(
                format!("{WARD}{member}:{}", place_key(at)),
                member,
                "Warded room",
                RollDice::Trait(Stat::Sanity, 0),
            )
            .text("Roll Sanity: less than 6 and the Vampire cannot enter")
            .pass(
                6,
                "The Vampire forces its way in",
                "The Vampire cannot bring itself to enter",
            );
            game.roll_card(card);
        } else {
            self.walked.insert(member, at);
        }
    }

    fn monster_moved(&mut self, game: &mut Game, token: u32, _rng: &mut fastrand::Rng) {
        if !Self::vampires(game).contains(&token) {
            return;
        }
        let Some(at) = game.monster_room(token) else {
            return;
        };
        if Self::warded(game, at) {
            let card = RollCard::new(
                format!("{WARDED}{token}:{}", place_key(at)),
                game.villain_roller(),
                "Warded room",
                RollDice::Fixed(Self::sanity(game, token)),
            )
            .text("Roll the Vampire's Sanity: less than 6 and it cannot enter")
            .pass(
                6,
                "The Vampire forces its way in",
                "The Vampire cannot bring itself to enter",
            );
            game.roll_card(card);
        } else {
            self.last.insert(token, at);
        }
    }

    fn fought(&mut self, game: &mut Game, fight: &FightReport, _rng: &mut fastrand::Rng) -> bool {
        let staked = matches!(fight.winner, Foe::Explorer(hero) if game.role(hero) == Role::Hero)
            && fight.weapon.as_deref() == Some("spear")
            && fight.stat == Stat::Might;
        // The Holy Symbol drives back the Vampire its bearer beats.
        if !staked
            && let Foe::Explorer(hero) = fight.winner
            && game.role(hero) == Role::Hero
            && game.held(hero, "holy_symbol") > 0
            && match fight.loser {
                Foe::Explorer(other) => game.role(other) != Role::Hero,
                Foe::Monster(token) => Self::vampires(game).contains(&token),
            }
        {
            self.push = Some((fight.loser, hero, fight.margin));
            self.ask_push(game);
        }
        match fight.loser {
            Foe::Monster(token) if staked && Self::vampires(game).contains(&token) => {
                game.kill_monster(token);
                true
            }
            Foe::Explorer(vampire) if staked && game.role(vampire) != Role::Hero => {
                game.kill(vampire);
                true
            }
            _ => false,
        }
    }

    fn check_win(&mut self, game: &Game) -> Option<Outcome> {
        (self.begun && Self::vampires(game).is_empty())
            .then(|| heroes_win("Dracula and his Bride are destroyed"))
    }
}
