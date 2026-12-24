//! Haunt 44, Death Doth Find Us All. Where a decade leaves a choice of trait, the highest
//! one gives way.

use data::Stat;

use crate::game::{Game, HauntOption, HauntScript};
use crate::haunt::Role;

const RITUAL_ROOMS: [&str; 7] = [
    "catacombs",
    "charred_room",
    "crypt",
    "gallery",
    "kitchen",
    "pentagram_chamber",
    "tower",
];
const MEDALLION: &str = "medallion";
const MARK: &str = "ritual_token";
const SANITY: &str = "ritual_sanity";
const KNOWLEDGE: &str = "ritual_knowledge";

#[derive(Default)]
pub(super) struct Aging {
    /// Each explorer's age in decades, by seat.
    decades: Vec<u32>,
}

impl Aging {
    /// Takes a point from whichever of these is highest.
    fn wear(game: &mut Game, member: usize, stats: &[Stat]) {
        let highest = stats
            .iter()
            .copied()
            .max_by_key(|&stat| game.party[member].stats.get(stat).value());
        if let Some(stat) = highest {
            game.change_trait(member, stat, -1);
        }
    }

    fn grow_older(&mut self, game: &mut Game, member: usize, decades: u32) {
        const BODY: [Stat; 2] = [Stat::Might, Stat::Speed];
        const MIND: [Stat; 2] = [Stat::Sanity, Stat::Knowledge];
        for _ in 0..decades {
            let Some(decade) = self.decades.get_mut(member) else {
                return;
            };
            *decade += 1;
            match *decade {
                ..=1 => {}
                2 => {
                    game.change_trait(member, Stat::Might, 1);
                    game.change_trait(member, Stat::Speed, 1);
                }
                3 => {
                    game.change_trait(member, Stat::Sanity, 1);
                    game.change_trait(member, Stat::Knowledge, 1);
                }
                4 => {
                    game.change_trait(member, Stat::Speed, -1);
                    game.change_trait(member, Stat::Sanity, 1);
                }
                5 => {
                    Self::wear(game, member, &BODY);
                    Self::wear(game, member, &MIND);
                }
                6 => {
                    game.change_trait(member, Stat::Might, -1);
                    game.change_trait(member, Stat::Speed, -1);
                    Self::wear(game, member, &MIND);
                }
                _ => {
                    for stat in Stat::ALL {
                        game.change_trait(member, stat, -1);
                    }
                }
            }
        }
    }

    fn marked(game: &Game, member: usize) -> bool {
        game.room_of(member).is_some_and(|at| {
            game.tokens
                .get(&at)
                .is_some_and(|tokens| tokens.iter().any(|token| token == MARK))
        })
    }
}

impl HauntScript for Aging {
    fn setup(&mut self, game: &mut Game, _rng: &mut fastrand::Rng) {
        self.decades = game
            .party
            .iter()
            .map(|explorer| {
                game.data
                    .characters
                    .iter()
                    .find(|each| each.id == explorer.id)
                    .map_or(3, |each| each.age / 10)
            })
            .collect();
        for hero in game.heroes() {
            self.grow_older(game, hero, 1);
        }
    }

    fn turn_end(&mut self, game: &mut Game, member: usize, _role: Role, rng: &mut fastrand::Rng) {
        if game.traitor() != Some(member) {
            return;
        }
        for hero in game.heroes() {
            let medal = u32::from(game.held(hero, MEDALLION) > 0);
            let decades = game.dice_roll(1, rng).saturating_sub(medal);
            self.grow_older(game, hero, decades);
        }
    }

    /// The traitor feeds on every death, and the Medallion's bearer pays for it.
    fn on_death(&mut self, game: &mut Game, member: usize) {
        if game.role(member) != Role::Hero {
            return;
        }
        let traitor = game.traitor().filter(|&traitor| !game.party[traitor].dead);
        if let Some(traitor) = traitor {
            let mut rng = fastrand::Rng::with_seed(game.counter("ritual") as u64 + member as u64);
            for point in 0..game.dice_roll(3, &mut rng) {
                game.change_trait(traitor, Stat::ALL[point as usize % Stat::ALL.len()], 1);
            }
        }
        if let Some(bearer) = game.holder_of(MEDALLION).filter(|&bearer| bearer != member) {
            self.grow_older(game, bearer, 1);
        }
    }

    fn on_item_gained(&mut self, game: &mut Game, member: usize, item: &str) {
        if item == MEDALLION && game.role(member) != Role::Hero {
            game.take_item(member, MEDALLION);
            if let Some(at) = game.room_of(member) {
                game.drop_at(at, MEDALLION);
            }
        }
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        let ready = game.role(member) == Role::Hero
            && RITUAL_ROOMS.contains(&game.room_id_of(member).as_str())
            && !Self::marked(game, member)
            && !game.acted(SANITY)
            && !game.acted(KNOWLEDGE);
        if !ready {
            return Vec::new();
        }
        vec![
            HauntOption::new(SANITY, "Ritual of Rejuvenation (Sanity 5+)"),
            HauntOption::new(KNOWLEDGE, "Ritual of Rejuvenation (Knowledge 5+)"),
        ]
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, rng: &mut fastrand::Rng) {
        let stat = match id {
            SANITY => Stat::Sanity,
            KNOWLEDGE => Stat::Knowledge,
            _ => return,
        };
        if game.trait_roll(member, stat, 0, rng) >= 5
            && let Some(at) = game.room_of(member)
        {
            game.tokens.entry(at).or_default().push(MARK.to_owned());
            game.change_counter("ritual", 1);
            game.check_outcome();
        }
    }
}
