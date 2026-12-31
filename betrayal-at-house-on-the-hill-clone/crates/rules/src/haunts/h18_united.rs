//! Haunt 18, United We Stand.

use data::{Area, DamageKind, Stat};
use house::Pos;

use super::{door, heroes_win, ruin, traitor_wins};
use crate::game::{FightReport, Foe, Game, HauntOption, HauntScript, Outcome, RollCard, RollDice};
use crate::haunt::Role;

/// The roll that opens the front door.
const DOOR: u32 = 4;
const MONSTROUS: &str = "monstrous";
const HEAT: &str = "overheat";
const PULL: &str = "pull_back:";
const FLEE: &str = "slip_out";
const BURN: &str = "burn";
const DRIVE: &str = "drive";
const BLOWN: &str = "blown";
const MOVES: &str = "moves";
const HEATING: &str = "heating";
const PULL_THEIRS: &str = "pull_theirs:";
const PULL_OURS: &str = "pull_ours:";
/// Where the traitor can reach those outside from.
const OPENINGS: [&str; 12] = [
    "entrance_hall",
    "grand_staircase",
    "master_bedroom",
    "bedroom",
    "chapel",
    "dining_room",
    "conservatory",
    "gardens",
    "graveyard",
    "patio",
    "tower",
    "balcony",
];
const STAIRS: &str = "stairs_from_basement";
const HEART: [&str; 3] = ["foyer", "entrance_hall", "grand_staircase"];

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct United {
    /// Who set the furnace, until it blows.
    stoker: Option<usize>,
    /// The turns of the stoker still to end before it does.
    fuse: u32,
    burning: bool,
    begun: bool,
    /// A pull has failed this turn.
    spent: bool,
    /// The moves the traitor rolled for this turn.
    rolled: u32,
    /// How far the Ring's bearer may drive the traitor, and who the bearer is.
    drive: Option<(usize, u32)>,
    /// A pull in progress: the hero pulled, and what the escaped rolled against it.
    pulling: Option<(usize, u32)>,
}

impl United {
    /// The fire takes one more room, of the player's choosing.
    fn spread(game: &mut Game, member: usize, rng: &mut fastrand::Rng) {
        let rooms = ruin::frontier(game);
        match rooms[..] {
            [] => {}
            [only] => Self::burn(game, only, rng),
            _ => game.ask_room(member, BURN, "Which room catches fire?", rooms, Vec::new()),
        }
    }

    fn burn(game: &mut Game, at: (Area, Pos), rng: &mut fastrand::Rng) {
        ruin::ruin(game, at, "burns", false, rng);
        let gone = HEART
            .iter()
            .all(|id| game.house.find(id).is_some_and(|at| game.is_closed(at)));
        if gone {
            for (_, at) in ruin::standing(game) {
                ruin::ruin(game, at, "falls in", false, rng);
            }
        }
    }

    fn absorbed(game: &mut Game) {
        game.change_counter("absorbed", 1);
        if let Some(traitor) = game.traitor() {
            game.change_trait(traitor, Stat::Might, 1);
        }
    }
}

impl HauntScript for United {
    fn setup(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        // A hero searches the stack for the stairs and puts them in the basement.
        let chooser = game.hero_chooser();
        let mut basement = game.places_for_room(STAIRS, rng);
        basement.retain(|at| at.0 == Area::Basement);
        if game.house.find(STAIRS).is_some()
            || !game.ask_build(
                chooser,
                STAIRS,
                "Where do the Stairs from Basement go?",
                STAIRS,
                Some(basement),
                rng,
            )
        {
            game.build_room(STAIRS, rng);
        }
        if let Some(traitor) = game.traitor() {
            game.add_state(traitor, MONSTROUS);
            let track = game.party[traitor].stats.get_mut(Stat::Might);
            // The track has only so many steps, and may step over 5.
            for _ in 0..8 {
                if track.value().is_some_and(|might| might > 5) {
                    track.adjust(-1);
                }
            }
            for _ in 0..8 {
                if track.value().is_some_and(|might| might < 5) {
                    track.adjust(1);
                }
            }
        }
        self.begun = true;
    }

    fn turn_start(
        &mut self,
        game: &mut Game,
        _member: usize,
        role: Role,
        _rng: &mut fastrand::Rng,
    ) {
        self.spent = false;
        if role == Role::Traitor {
            let speed = (game.party.len() + 1)
                .saturating_sub(usize::try_from(game.counter("absorbed")).unwrap_or(0));
            let dice = u32::try_from(speed).unwrap_or(1).min(cards::dice::MAX_DICE);
            // Until the dice are rolled, the one move.
            self.rolled = 1;
            game.roll_card(
                RollCard::new(MOVES, _member, "The monster's speed", RollDice::Fixed(dice))
                    .text("The total is how many rooms the monster can move this turn.")
                    .total(),
            );
        }
    }

    fn speed(&self, game: &Game, member: usize, speed: u32) -> u32 {
        if game.traitor() == Some(member) {
            self.rolled
        } else {
            speed
        }
    }

    fn plays_when_dead(&self, _game: &Game, member: usize) -> bool {
        self.stoker == Some(member) && !self.burning
    }

    fn turn_end(&mut self, game: &mut Game, member: usize, role: Role, rng: &mut fastrand::Rng) {
        if role == Role::Traitor {
            game.remove_state(member, BLOWN);
        }
        if self.burning {
            // The dead heroes' players do not spread it.
            if role == Role::Traitor || !game.party[member].dead {
                Self::spread(game, member, rng);
            }
        } else if self.stoker == Some(member) {
            if self.fuse > 0 {
                self.fuse -= 1;
            } else if let Some(at) = game.house.find("furnace_room") {
                self.burning = true;
                ruin::ruin(game, at, "explodes", false, rng);
            }
        }
        game.check_outcome();
    }

    fn blast(&mut self, game: &mut Game, rooms: &[(Area, Pos)]) {
        if let Some(traitor) = game.traitor()
            && game.room_of(traitor).is_some_and(|at| rooms.contains(&at))
        {
            game.add_state(traitor, BLOWN);
        }
    }

    /// The Ring's bearer may drive the traitor off instead of hurting them.
    fn fought(&mut self, game: &mut Game, fight: &FightReport, _rng: &mut fastrand::Rng) -> bool {
        let (Foe::Explorer(hero), Foe::Explorer(traitor)) = (fight.winner, fight.loser) else {
            return false;
        };
        if game.traitor() != Some(traitor)
            || fight.attacker != fight.winner
            || fight.stat != Stat::Sanity
            || game.held(hero, "ring") == 0
        {
            return false;
        }
        let Some(start) = game.room_of(traitor) else {
            return false;
        };
        let mut rooms = vec![start];
        let mut edge = vec![start];
        for _ in 0..fight.margin {
            let mut next = Vec::new();
            for at in edge {
                for room in game.rooms_beside(at, false) {
                    if !rooms.contains(&room) && !game.is_closed(room) {
                        rooms.push(room);
                        next.push(room);
                    }
                }
            }
            edge = next;
        }
        rooms.remove(0);
        if rooms.is_empty() {
            return false;
        }
        self.drive = Some((traitor, fight.margin));
        game.ask_room(
            hero,
            DRIVE,
            "Drive the monster where?",
            rooms,
            vec!["Hurt it instead".to_owned()],
        );
        true
    }

    fn chose(
        &mut self,
        game: &mut Game,
        key: &str,
        _option: usize,
        _member: usize,
        _rng: &mut fastrand::Rng,
    ) {
        if key == DRIVE
            && let Some((traitor, harm)) = self.drive.take()
        {
            game.damage(traitor, DamageKind::Mental, harm);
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
        if key == STAIRS {
            game.build_room_at(STAIRS, at, rng);
        } else if key == BURN {
            Self::burn(game, at, rng);
        } else if key == DRIVE
            && let Some((traitor, _)) = self.drive.take()
        {
            game.place_explorer(traitor, at, rng);
        }
    }

    fn on_death(&mut self, game: &mut Game, member: usize) {
        let near = game
            .traitor()
            .filter(|&traitor| !game.party[traitor].dead)
            .is_some_and(|traitor| game.room_of(traitor) == game.room_of(member));
        if game.role(member) == Role::Hero && near && !self.burning {
            Self::absorbed(game);
        }
    }

    fn may_attack(
        &self,
        game: &Game,
        attacker: Foe,
        defender: Foe,
        stat: Option<Stat>,
        _weapon: Option<&str>,
    ) -> bool {
        let traitor = game.traitor().map(Foe::Explorer);
        // Only the Ring reaches it through the mind.
        let ringed = matches!(attacker, Foe::Explorer(hero) if game.held(hero, "ring") > 0);
        Some(defender) != traitor || stat != Some(Stat::Sanity) || ringed
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        let mut actions = Vec::new();
        if game.role(member) == Role::Hero {
            if game.room_id_of(member) == "furnace_room"
                && self.stoker.is_none()
                && !game.acted(HEAT)
            {
                actions.push(HauntOption::new(
                    HEAT,
                    "Overheat the furnace (Knowledge 5+)",
                ));
            }
            actions.extend(door::actions(game, member, DOOR));
            return actions;
        }
        if game.has_state(member, BLOWN) {
            return actions;
        }
        if OPENINGS.contains(&game.room_id_of(member).as_str()) && !self.spent {
            for hero in game.escaped() {
                actions.push(HauntOption::new(
                    format!("{PULL}{hero}"),
                    format!("Pull {} back in (Might)", game.name_of(hero)),
                ));
            }
        }
        let open = game.rt.as_ref().is_some_and(|rt| rt.exit_open);
        if open && game.counter("absorbed") >= 2 && game.room_id_of(member) == "entrance_hall" {
            actions.push(HauntOption::new(FLEE, "Escape the house"));
        }
        actions
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, rng: &mut fastrand::Rng) {
        if id == HEAT {
            game.roll_card(
                RollCard::new(
                    HEATING,
                    member,
                    "Overheat the furnace",
                    RollDice::Trait(Stat::Knowledge, 0),
                )
                .text("A roll of 5+ sets the furnace to blow.")
                .pass(5, "The furnace begins to overheat", "Nothing comes of it"),
            );
        } else if let Some(hero) = id.strip_prefix(PULL).and_then(|s| s.parse::<usize>().ok()) {
            let outside = game.escaped();
            let might = outside
                .iter()
                .filter_map(|&each| game.party[each].stats.get(Stat::Might).value())
                .max()
                .unwrap_or(1);
            let name = game.name_of(hero);
            let bonus = outside.len().saturating_sub(1);
            game.roll_card(
                RollCard::new(
                    format!("{PULL_THEIRS}{hero}:{bonus}"),
                    member,
                    "Those outside hold on",
                    RollDice::Fixed(might),
                )
                .text(format!(
                    "Those outside resist with their best Might, and 1 more for each other hero out there ({bonus}). The monster then rolls Might to pull {name} back."
                ))
                .total(),
            );
        } else if id == FLEE {
            game.finish(traitor_wins("the monster gets out into the world"));
        } else {
            door::step(game, id, member, DOOR, rng);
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
        if key == MOVES {
            self.rolled = total.max(1);
        } else if key == HEATING {
            if row == 0 {
                self.stoker = Some(member);
                self.fuse = 1;
                game.set_counter("furnace", 1);
            }
        } else if let Some(rest) = key.strip_prefix(PULL_THEIRS) {
            let mut parts = rest.split(':').map(|part| part.parse::<u32>().ok());
            if let (Some(Some(hero)), Some(Some(bonus))) = (parts.next(), parts.next()) {
                let theirs = total + bonus;
                self.pulling = Some((hero as usize, theirs));
                game.roll_card(
                    RollCard::new(
                        format!("{PULL_OURS}{hero}"),
                        member,
                        "Pull them back",
                        RollDice::Trait(Stat::Might, 0),
                    )
                    .text(format!(
                        "Your Might must beat {theirs} to pull them back in."
                    ))
                    .pass(
                        theirs + 1,
                        "You haul them back in",
                        "They keep their hold",
                    ),
                );
            }
        } else if key.starts_with(PULL_OURS) {
            let Some((hero, _)) = self.pulling.take() else {
                return;
            };
            if row == 0 {
                if let Some(at) = game.room_of(member) {
                    game.unescape(hero, at, _rng);
                }
            } else {
                self.spent = true;
            }
        }
    }

    fn check_win(&mut self, game: &Game) -> Option<Outcome> {
        if !self.begun {
            return None;
        }
        let traitor = game.traitor()?;
        if game.party[traitor].dead {
            return Some(heroes_win("the monster is destroyed"));
        }
        let out = game.escaped().len();
        (out == 0 && game.heroes().len() <= 1)
            .then(|| traitor_wins("nobody will believe the one who is left"))
    }
}
