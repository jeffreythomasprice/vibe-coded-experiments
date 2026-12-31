//! Haunt 43, The Star-Sickness.

use data::Stat;

use super::{heroes_win, traitor_wins};
use crate::framework::Secrets;
use crate::game::{Game, HauntOption, HauntScript, Outcome, RollCard, RollDice};
use crate::haunt::Role;
use data::Area;
use house::Pos;

const LAB: &str = "research_laboratory";
const GROVES: [&str; 2] = ["conservatory", "gardens"];
const HERBS: &str = "herbs";
const SERUM: &str = "serum";
const SAFE: &str = "inoculated";
const BREW: &str = "brew";
const ADD: &str = "add_herbs";
const INJECT: &str = "inject:";
const FORCE: &str = "force:";
const FORCE_ALIEN: &str = "force_alien:";
const BODY: &str = "inject_body:";
const ACCEPT: &str = "accept:";
const EXCHANGE: &str = "exchange";
const ALIEN: &str = "star_alien";
const HERB_ROLL: &str = "herbs_roll:";
const SICK: &str = "sick:";
const RESIST: &str = "resist:";
const BREW_ROLL: &str = "brew_roll";
const DUEL_MINE: &str = "duel_mine:";
const DUEL_THEIRS: &str = "duel_theirs:";
const ALIEN_MINE: &str = "alien_mine:";
const ALIEN_THEIRS: &str = "alien_theirs:";

/// A dead traitor on the way to being an Alien.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Changing {
    member: usize,
    at: (Area, Pos),
    /// Their turns that have come round since they died.
    turns: u32,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Sickness {
    begun: bool,
    /// Those whose death was the Serum's doing.
    cured: Vec<usize>,
    changing: Vec<Changing>,
    /// Those who have become traitors, in the order they did.
    traitors: Vec<usize>,
    /// Those the active character is choosing among to swap tokens with.
    partners: Vec<usize>,
    /// What the sickness rolled against each, waiting for them to resist it.
    sickness: Vec<(usize, u32)>,
    /// A forced injection or an Alien's: what the one who forces it rolled.
    duel: Option<(usize, u32)>,
}

impl Sickness {
    fn needed(game: &Game) -> i64 {
        i64::try_from(game.party.len()).unwrap_or(0)
    }

    /// The last of the work in the lab yields the Serum.
    fn finish_brew(game: &mut Game, member: usize) {
        let lab = game.counter("lab");
        let herbs = game.counter("herbs_brought");
        if game.counter("serum") == 0 && lab >= 1 && herbs >= 1 && lab + herbs >= Self::needed(game)
        {
            game.set_counter("serum", 1);
            game.grant(member, SERUM);
        }
    }

    fn inject(&mut self, game: &mut Game, target: usize) {
        if game.role(target) == Role::Hero {
            game.add_state(target, SAFE);
            for stat in Stat::ALL {
                game.party[target].stats.get_mut(stat).heal();
            }
        } else {
            self.cured.push(target);
            game.kill(target);
        }
        game.check_outcome();
    }

    fn note_traitors(&mut self, game: &Game) {
        for member in 0..game.party.len() {
            if game.role(member) != Role::Hero && !self.traitors.contains(&member) {
                self.traitors.push(member);
            }
        }
    }

    fn swap(&mut self, game: &mut Game, member: usize, with: usize, rng: &mut fastrand::Rng) {
        match game.swap_tokens(member, with, rng) {
            Ok(()) => self.note_traitors(game),
            Err(error) => tracing::debug!(%error, "no tokens change hands"),
        }
    }

    /// The first time in a turn that the active character is with others, they swap tokens
    /// with one of them, like it or not. The inoculated are left out of it.
    fn exchange(&mut self, game: &mut Game, member: usize, rng: &mut fastrand::Rng) {
        if member != game.active || !self.partners.is_empty() || game.has_state(member, SAFE) {
            return;
        }
        let here: Vec<usize> = game
            .people_here()
            .into_iter()
            .filter(|&other| !game.has_state(other, SAFE))
            .collect();
        let partners = game
            .rt
            .as_ref()
            .and_then(|rt| rt.secrets.as_ref())
            .map_or_else(Vec::new, |secrets| secrets.partners(member, &here));
        match partners[..] {
            [] => {}
            [only] => self.swap(game, member, only, rng),
            _ => {
                let names = partners.iter().map(|&each| game.name_of(each)).collect();
                self.partners = partners;
                game.ask(member, EXCHANGE, "Exchange tokens with whom?", names);
            }
        }
    }

    /// Those with the dead traitor's body in the room can put an end to it.
    fn bodies_beside<'a>(
        &'a self,
        game: &'a Game,
        member: usize,
    ) -> impl Iterator<Item = &'a Changing> {
        self.changing
            .iter()
            .filter(move |each| game.room_of(member) == Some(each.at))
    }
}

impl HauntScript for Sickness {
    /// Two tokens each, of which the one numbered 1 makes a traitor.
    fn setup(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        let players = game.party.len();
        let mut tokens: Vec<u32> = (1..=2 * players as u32).collect();
        rng.shuffle(&mut tokens);
        let hands: Vec<Vec<u32>> = tokens.chunks(2).map(<[u32]>::to_vec).collect();
        let secrets = Secrets::from_hands(hands);
        let first = secrets.holder_of_one();
        if let Some(rt) = &mut game.rt {
            rt.secrets = Some(secrets);
        }
        if let Some(haunt) = &mut game.haunt {
            haunt.traitor = first;
        }
        if let Some(first) = first {
            game.set_role(first, Role::HiddenTraitor);
            for other in 0..players {
                if other != first && game.role(other) == Role::HiddenTraitor {
                    game.set_role(other, Role::Hero);
                }
            }
            self.traitors.push(first);
        }
        // The revealer searches the stack for the lab and puts it in a legal place.
        let revealer = game.haunt.as_ref().map_or(0, |haunt| haunt.revealer);
        if game.house.find(LAB).is_none()
            && !game.ask_build(
                revealer,
                LAB,
                "Where does the Research Laboratory go?",
                LAB,
                None,
                rng,
            )
        {
            game.build_room(LAB, rng);
        }
        self.begun = true;
    }

    fn picked(
        &mut self,
        game: &mut Game,
        key: &str,
        at: (Area, Pos),
        _member: usize,
        rng: &mut fastrand::Rng,
    ) {
        if key == LAB {
            game.build_room_at(LAB, at, rng);
        }
    }

    fn plays_when_dead(&self, game: &Game, member: usize) -> bool {
        self.changing.iter().any(|each| each.member == member)
            || game
                .haunt
                .as_ref()
                .is_some_and(|haunt| haunt.revealer == member)
    }

    fn turn_start(&mut self, game: &mut Game, member: usize, _role: Role, rng: &mut fastrand::Rng) {
        self.partners.clear();
        if let Some(place) = self.changing.iter().position(|each| each.member == member) {
            // The first turn is missed; on the next the Alien is there.
            self.changing[place].turns += 1;
            if self.changing[place].turns > 1 {
                let (area, pos) = self.changing.remove(place).at;
                game.spawn_haunt_monster(ALIEN, area, pos, 1);
                game.notice("The traitor has become an Alien");
            }
        } else if !game.party[member].dead {
            self.exchange(game, member, rng);
        }
    }

    fn on_enter_room(
        &mut self,
        game: &mut Game,
        member: usize,
        _area: Area,
        _pos: Pos,
        rng: &mut fastrand::Rng,
    ) {
        self.exchange(game, member, rng);
    }

    /// The sickness works on everyone at the end of the revealer's turn.
    fn turn_end(&mut self, game: &mut Game, member: usize, _role: Role, _rng: &mut fastrand::Rng) {
        if !game.party[member].dead && GROVES.contains(&game.room_id_of(member).as_str()) {
            game.roll_card(
                RollCard::new(
                    format!("{HERB_ROLL}{member}"),
                    member,
                    "Gather herbs",
                    RollDice::Trait(Stat::Knowledge, 0),
                )
                .text("A roll of 3+ finds herbs for the Serum.")
                .pass(3, "You find herbs", "You find nothing useful"),
            );
        }
        if game
            .haunt
            .as_ref()
            .is_none_or(|haunt| haunt.revealer != member)
        {
            return;
        }
        let turn = u32::try_from(game.change_counter("turn", 1)).unwrap_or(1);
        for each in 0..game.party.len() {
            if game.party[each].dead || game.has_state(each, SAFE) {
                continue;
            }
            let name = game.name_of(each);
            game.roll_card(
                RollCard::new(
                    format!("{SICK}{each}"),
                    game.villain_roller(),
                    "The sickness",
                    RollDice::Fixed(turn),
                )
                .text(format!(
                    "The sickness grows with every turn. {name} must then resist it with Might."
                ))
                .total(),
            );
            game.roll_card(
                RollCard::new(
                    format!("{RESIST}{each}"),
                    each,
                    "Resist the sickness",
                    RollDice::Trait(Stat::Might, 0),
                )
                .text("You take physical damage equal to the sickness minus this roll.")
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
        if key.starts_with(HERB_ROLL) {
            if row == 0 {
                game.grant(member, HERBS);
            }
        } else if let Some(each) = seat(SICK) {
            self.sickness.push((each, total));
        } else if let Some(each) = seat(RESIST) {
            let Some(place) = self.sickness.iter().position(|(who, _)| *who == each) else {
                return;
            };
            let (_, sickness) = self.sickness.remove(place);
            if sickness > total {
                game.damage(each, data::DamageKind::Physical, sickness - total);
            }
        } else if key == BREW_ROLL {
            if row == 0 {
                game.change_counter("lab", 1);
                Self::finish_brew(game, member);
            }
        } else if key.starts_with(DUEL_MINE) || key.starts_with(ALIEN_MINE) {
            self.duel = Some((member, total));
        } else if let Some(target) = seat(DUEL_THEIRS) {
            let (actor, mine) = self.duel.take().unwrap_or((game.active, 0));
            if mine > total {
                self.inject(game, target);
            } else if total > mine {
                game.damage(actor, data::DamageKind::Physical, total - mine);
            }
        } else if let Some(alien) = key
            .strip_prefix(ALIEN_THEIRS)
            .and_then(|s| s.parse::<u32>().ok())
        {
            let (actor, mine) = self.duel.take().unwrap_or((game.active, 0));
            if mine > total {
                game.kill_monster(alien);
            } else if total > mine {
                game.damage(actor, data::DamageKind::Physical, total - mine);
            }
        }
    }

    fn on_death(&mut self, game: &mut Game, member: usize) {
        if game.role(member) != Role::Hero
            && !self.cured.contains(&member)
            && let Some(at) = game.room_of(member)
        {
            let name = game.name_of(member);
            let room = game.room_name(at.0, at.1).replace('_', " ");
            game.notice(format!("{name} is changing into something in the {room}"));
            self.changing.push(Changing {
                member,
                at,
                turns: 0,
            });
        }
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        let mut actions = Vec::new();
        if game.room_id_of(member) == LAB && game.counter("serum") == 0 {
            if !game.acted(BREW) {
                actions.push(HauntOption::new(BREW, "Work on the Serum (Knowledge 5+)"));
            }
            if game.held(member, HERBS) > 0 {
                actions.push(HauntOption::new(ADD, "Add the herbs"));
            }
        }
        if game.held(member, SERUM) == 0 {
            return actions;
        }
        for other in 0..game.party.len() {
            if game.party[other].dead
                || game.has_state(other, SAFE)
                || game.room_of(other) != game.room_of(member)
            {
                continue;
            }
            let name = game.name_of(other);
            if game.moves_left > 0 {
                actions.push(HauntOption::new(
                    format!("{INJECT}{other}"),
                    format!("Offer {name} the Serum (1 move)"),
                ));
            }
            if other != member && !game.attacked {
                actions.push(HauntOption::new(
                    format!("{FORCE}{other}"),
                    format!("Force the Serum on {name} (Speed)"),
                ));
            }
        }
        for alien in game.living_monsters(ALIEN) {
            if !game.attacked && game.monster_room(alien) == game.room_of(member) {
                actions.push(HauntOption::new(
                    format!("{FORCE_ALIEN}{alien}"),
                    format!("Inject Alien {alien} (Speed)"),
                ));
            }
        }
        if game.moves_left > 0 {
            for body in self.bodies_beside(game, member) {
                actions.push(HauntOption::new(
                    format!("{BODY}{}", body.member),
                    format!("Inject {} (1 move)", game.name_of(body.member)),
                ));
            }
        }
        actions
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, _rng: &mut fastrand::Rng) {
        let seat = |prefix: &str| {
            id.strip_prefix(prefix)
                .and_then(|s| s.parse::<usize>().ok())
        };
        if id == BREW {
            let others = (0..game.party.len())
                .filter(|&other| {
                    other != member
                        && !game.party[other].dead
                        && game.room_of(other) == game.room_of(member)
                })
                .count() as i32;
            // The Book helps whoever it is in the room with.
            let held = (0..game.party.len()).any(|each| {
                !game.party[each].dead
                    && game.room_of(each) == game.room_of(member)
                    && game.held(each, "book") > 0
            });
            let lying = game.room_of(member).is_some_and(|at| {
                game.pile_at(at.0, at.1)
                    .iter()
                    .any(|item| item.id == "book")
            });
            let book = i32::from(held || lying);
            game.roll_card(
                RollCard::new(
                    BREW_ROLL,
                    member,
                    "Work on the Serum",
                    RollDice::Trait(Stat::Knowledge, others + book),
                )
                .text(
                    "A roll of 5+ gets the Serum closer. Others in the room and the Book add dice.",
                )
                .pass(5, "The work goes well", "The work comes to nothing"),
            );
        } else if id == ADD {
            if game.take_item(member, HERBS) {
                game.change_counter("herbs_brought", 1);
                Self::finish_brew(game, member);
            }
        } else if let Some(target) = seat(INJECT) {
            game.moves_left = game.moves_left.saturating_sub(1);
            if target == member {
                self.inject(game, target);
            } else {
                let prompt = format!("{} offers you the Serum", game.name_of(member));
                let options = vec!["Take it".to_owned(), "Refuse".to_owned()];
                game.ask(target, &format!("{ACCEPT}{target}"), &prompt, options);
            }
        } else if let Some(target) = seat(FORCE) {
            game.attacked = true;
            let name = game.name_of(target);
            game.roll_card(
                RollCard::new(
                    format!("{DUEL_MINE}{target}"),
                    member,
                    "Force the Serum",
                    RollDice::Trait(Stat::Speed, 0),
                )
                .text(format!(
                    "{name} then rolls Speed too. If you roll more, they are injected; if they do, you take the difference."
                ))
                .total(),
            );
            game.roll_card(
                RollCard::new(
                    format!("{DUEL_THEIRS}{target}"),
                    target,
                    "Resist the Serum",
                    RollDice::Trait(Stat::Speed, 0),
                )
                .text("Roll more than they did and you take nothing and are left alone.")
                .total(),
            );
        } else if let Some(alien) = id
            .strip_prefix(FORCE_ALIEN)
            .and_then(|s| s.parse::<u32>().ok())
        {
            game.attacked = true;
            game.roll_card(
                RollCard::new(
                    format!("{ALIEN_MINE}{alien}"),
                    member,
                    "Inject the Alien",
                    RollDice::Trait(Stat::Speed, 0),
                )
                .text("The Alien rolls 4 dice. If you roll more, it dies; if it does, you take the difference.")
                .total(),
            );
            game.roll_card(
                RollCard::new(
                    format!("{ALIEN_THEIRS}{alien}"),
                    game.villain_roller(),
                    "The Alien fights back",
                    RollDice::Fixed(4),
                )
                .text("The Alien's roll against yours.")
                .total(),
            );
        } else if let Some(body) = seat(BODY) {
            game.moves_left = game.moves_left.saturating_sub(1);
            self.changing.retain(|each| each.member != body);
            game.notice(format!("{} will not rise", game.name_of(body)));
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
        if key == EXCHANGE {
            if let Some(&with) = self.partners.get(option) {
                self.swap(game, member, with, rng);
            }
        } else if let Some(target) = key.strip_prefix(ACCEPT).and_then(|s| s.parse().ok())
            && option == 0
        {
            self.inject(game, target);
        }
    }

    fn check_win(&mut self, game: &Game) -> Option<Outcome> {
        if !self.begun {
            return None;
        }
        self.note_traitors(game);
        if game.heroes().is_empty() {
            let mut outcome = traitor_wins("nobody is left uninfected");
            // Whoever turned last has lost, if anyone turned before them.
            if let [earlier @ .., _] = &self.traitors[..] {
                outcome.names = earlier.iter().map(|&each| game.name_of(each)).collect();
            }
            return Some(outcome);
        }
        let all_safe = (0..game.party.len())
            .filter(|&each| !game.party[each].dead)
            .all(|each| game.has_state(each, SAFE));
        (game.counter("serum") > 0 && all_safe).then(|| heroes_win("everyone left is inoculated"))
    }
}
