//! Haunt 20, Ghost Bride.

use data::{Area, CharacterSex, Stat};
use house::Pos;

use super::{Room, heroes_win, traitor_wins};
use crate::game::{FightReport, Foe, Game, HauntOption, HauntScript, Outcome, RollCard, RollDice};
use crate::haunt::Role;

const NAMING: [&str; 3] = ["bedroom", "dining_room", "library"];
const REMAINS: &str = "remains";
const NAME: &str = "name_groom";
const LOCATE: &str = "locate_body";
const DIG: &str = "dig_body";
const CHAPEL: &str = "place_chapel";
const CRYPT: &str = "place_crypt";
/// The turn of the wedding on which it is done.
const MARRIED: i64 = 3;

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Bride {
    groom: Option<usize>,
}

impl Bride {
    fn male(game: &Game, member: usize) -> Option<u32> {
        let id = game.party.get(member)?.id.as_str();
        game.data
            .characters
            .iter()
            .find(|each| each.id == id && each.sex == CharacterSex::Male)
            .map(|each| each.age)
    }

    /// The one with the Ring, or else the oldest man, or else anyone.
    fn choose(game: &Game, rng: &mut fastrand::Rng) -> Option<usize> {
        let heroes = game.heroes();
        game.holder_of("ring")
            .filter(|&member| heroes.contains(&member) && Self::male(game, member).is_some())
            .or_else(|| {
                heroes
                    .iter()
                    .copied()
                    .filter_map(|hero| Some((Self::male(game, hero)?, hero)))
                    .max()
                    .map(|(_, hero)| hero)
            })
            .or_else(|| rng.choice(heroes))
    }

    /// The traitor puts the Chapel where the heroes will find it hardest.
    fn place_chapel(game: &mut Game, rng: &mut fastrand::Rng) {
        if game.house.find("chapel").is_none() {
            let asked = game.traitor().is_some_and(|traitor| {
                game.ask_build(
                    traitor,
                    CHAPEL,
                    "Where does the Chapel go? Make it hard for the heroes to reach.",
                    "chapel",
                    None,
                    rng,
                )
            });
            if asked {
                return;
            }
            game.build_room("chapel", rng);
        }
        Self::place_crypt(game, rng);
    }

    /// A hero puts the Crypt in the basement.
    fn place_crypt(game: &mut Game, rng: &mut fastrand::Rng) {
        if game.house.find("crypt").is_none() {
            let places: Vec<(Area, Pos)> = game
                .places_for_room("crypt", rng)
                .into_iter()
                .filter(|place| place.0 == Area::Basement)
                .collect();
            let chooser = game.hero_chooser();
            let asked = game.ask_build(
                chooser,
                CRYPT,
                "Where does the Crypt go? It must be in the basement.",
                "crypt",
                Some(places),
                rng,
            );
            if !asked {
                game.build_room("crypt", rng);
            }
        }
    }

    fn in_chapel(game: &Game, item: &str) -> bool {
        let chapel = game.house.find("chapel");
        game.holder_of(item)
            .is_some_and(|member| game.role(member) == Role::Hero && game.room_of(member) == chapel)
    }
}

impl HauntScript for Bride {
    fn setup(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        Self::place_chapel(game, rng);
        let traitor = game.traitor();
        if let Some((area, pos)) = traitor.and_then(|traitor| game.room_of(traitor)) {
            game.spawn_haunt_monster("ghost_bride", area, pos, 1);
        }
        if game.party.len() >= 5
            && let Some(bride) = game.monsters.last_mut()
        {
            for (stat, value) in &mut bride.kind.stats {
                *value = if *stat == Stat::Speed { 5 } else { 7 };
            }
        }
        self.groom = Self::choose(game, rng);
        if let Some(groom) = self.groom {
            game.notice(format!("The Bride has chosen {}", game.name_of(groom)));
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
        if key == CHAPEL {
            game.build_room_at("chapel", at, rng);
            Self::place_crypt(game, rng);
        } else if key == CRYPT {
            game.build_room_at("crypt", at, rng);
        }
    }

    fn monster_targets(&self, game: &Game, _token: u32) -> Option<Vec<Room>> {
        let groom = self.groom.filter(|&groom| !game.party[groom].dead)?;
        game.room_of(groom).map(|room| vec![room])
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
            (Foe::Explorer(hero), Foe::Monster(_)) => game.held(hero, "ring") > 0,
            _ => true,
        }
    }

    fn fought(&mut self, game: &mut Game, fight: &FightReport, _rng: &mut fastrand::Rng) -> bool {
        match (fight.winner, fight.loser) {
            (Foe::Monster(_), Foe::Explorer(victim)) if Some(victim) == self.groom => {
                let drop = match fight.margin {
                    0 => 0,
                    1..3 => 1,
                    3..5 => 2,
                    _ => 3,
                };
                game.change_trait(victim, Stat::Might, -drop);
                true
            }
            _ => false,
        }
    }

    fn on_death(&mut self, game: &mut Game, member: usize) {
        if Some(member) != self.groom || game.counter("wedding") > 0 {
            return;
        }
        game.set_counter("wedding", 1);
        if let Some(chapel) = game.house.find("chapel")
            && let Some(&bride) = game.living_monsters("ghost_bride").first()
        {
            game.move_monster(bride, chapel);
        }
        game.notice("The wedding begins");
    }

    fn turn_end(&mut self, game: &mut Game, member: usize, _role: Role, _rng: &mut fastrand::Rng) {
        if game.traitor() == Some(member)
            && game.counter("wedding") > 0
            && game.change_counter("wedding", 1) > MARRIED
        {
            game.finish(traitor_wins("the Ghost Bride is married"));
        }
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        let mut actions = Vec::new();
        if game.role(member) != Role::Hero || [NAME, LOCATE, DIG].iter().any(|id| game.acted(id)) {
            return actions;
        }
        let room = game.room_id_of(member);
        if game.counter("name") == 0 {
            if NAMING.contains(&room.as_str()) || game.held(member, "book") > 0 {
                actions.push(HauntOption::new(
                    NAME,
                    "Learn the groom's name (Knowledge 5+)",
                ));
            }
        } else if room == "crypt" && game.counter("found") == 0 {
            actions.push(HauntOption::new(LOCATE, "Find the body (Knowledge 4+)"));
        } else if room == "crypt" && game.counter("dug") == 0 {
            actions.push(HauntOption::new(DIG, "Dig up the body (Might 4+)"));
        }
        actions
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, _rng: &mut fastrand::Rng) {
        let (stat, needed, title) = match id {
            NAME => (Stat::Knowledge, 5, "Learn the groom's name"),
            LOCATE => (Stat::Knowledge, 4, "Find the body"),
            DIG => (Stat::Might, 4, "Dig up the body"),
            _ => return,
        };
        let card = RollCard::new(
            format!("bride:{id}"),
            member,
            title,
            RollDice::Trait(stat, 0),
        )
        .text(format!("Roll {}: {needed} or more succeeds", stat.name()))
        .pass(needed, "You succeed", "No luck");
        game.roll_card(card);
    }

    fn rolled(
        &mut self,
        game: &mut Game,
        key: &str,
        row: usize,
        _total: u32,
        member: usize,
        _rng: &mut fastrand::Rng,
    ) {
        let Some(id) = key.strip_prefix("bride:") else {
            return;
        };
        let counter = match id {
            NAME => "name",
            LOCATE => "found",
            DIG => "dug",
            _ => return,
        };
        if row == 0 {
            game.set_counter(counter, 1);
            if id == DIG {
                game.grant(member, REMAINS);
            }
        }
    }

    fn check_win(&mut self, game: &Game) -> Option<Outcome> {
        (Self::in_chapel(game, REMAINS) && Self::in_chapel(game, "ring"))
            .then(|| heroes_win("the Ghost Bride rests in peace"))
    }
}
