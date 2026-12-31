//! Haunt 44, Death Doth Find Us All. Each player says which trait gives way where a decade
//! leaves them the choice.

use data::Stat;

use crate::game::{Game, HauntOption, HauntScript, RollCard, RollDice};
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
const WEAR_BODY: &str = "wear_body";
const WEAR_MIND: &str = "wear_mind";
const FEED: &str = "feed";
const AGE: &str = "aging:decade:";
const BLOOD: &str = "aging:blood";
const RITUAL: &str = "aging:ritual";
const BODY: [Stat; 2] = [Stat::Might, Stat::Speed];
const MIND: [Stat; 2] = [Stat::Sanity, Stat::Knowledge];

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Aging {
    /// Each explorer's age in decades, by seat.
    decades: Vec<u32>,
    /// Deaths the traitor has yet to roll for.
    unfed: u32,
    /// Points the traitor has yet to put on a trait.
    points: u32,
}

impl Aging {
    /// The member chooses which of the two gives way.
    fn wear(game: &mut Game, member: usize, key: &str, stats: [Stat; 2]) {
        let prompt = format!("{}: which trait gives way?", game.name_of(member));
        let options = stats.iter().map(|stat| stat.name().to_owned()).collect();
        game.ask(member, key, &prompt, options);
    }

    fn grow_older(&mut self, game: &mut Game, member: usize, decades: u32) {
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
                    Self::wear(game, member, WEAR_BODY, BODY);
                    Self::wear(game, member, WEAR_MIND, MIND);
                }
                6 => {
                    game.change_trait(member, Stat::Might, -1);
                    game.change_trait(member, Stat::Speed, -1);
                    Self::wear(game, member, WEAR_MIND, MIND);
                }
                _ => {
                    for stat in Stat::ALL {
                        game.change_trait(member, stat, -1);
                    }
                }
            }
        }
    }

    fn ask_feed(&self, game: &mut Game) {
        let Some(traitor) = game.traitor().filter(|_| self.points > 0) else {
            return;
        };
        let prompt = format!("Feed on death: raise which trait? ({} to go)", self.points);
        let options = Stat::ALL.map(|stat| stat.name().to_owned()).to_vec();
        game.ask(traitor, FEED, &prompt, options);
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

    fn plays_when_dead(&self, game: &Game, member: usize) -> bool {
        game.traitor() == Some(member)
    }

    fn turn_end(&mut self, game: &mut Game, member: usize, _role: Role, _rng: &mut fastrand::Rng) {
        if game.traitor() != Some(member) {
            return;
        }
        for hero in game.heroes() {
            let medal = u32::from(game.held(hero, MEDALLION) > 0);
            let text = if medal > 0 {
                "Roll 1 die: that many decades pass, one fewer for the Medallion"
            } else {
                "Roll 1 die: that many decades pass"
            };
            let card = RollCard::new(
                format!("{AGE}{hero}"),
                game.villain_roller(),
                format!("{} ages", game.name_of(hero)),
                RollDice::Fixed(1),
            )
            .text(text)
            .total();
            game.roll_card(card);
        }
    }

    /// The traitor feeds on every death, and the Medallion's bearer pays for it.
    fn on_death(&mut self, game: &mut Game, member: usize) {
        if game.role(member) != Role::Hero {
            return;
        }
        self.unfed += 1;
        if let Some(bearer) = game.holder_of(MEDALLION).filter(|&bearer| bearer != member) {
            self.grow_older(game, bearer, 1);
        }
    }

    fn watch(&mut self, game: &mut Game, _rng: &mut fastrand::Rng) {
        let deaths = std::mem::take(&mut self.unfed);
        let alive = game
            .traitor()
            .is_some_and(|traitor| !game.party[traitor].dead);
        if deaths == 0 || !alive {
            return;
        }
        for _ in 0..deaths {
            let card = RollCard::new(
                BLOOD,
                game.villain_roller(),
                "Feed on death",
                RollDice::Fixed(3),
            )
            .text("Roll 3 dice: that many points to put on traits")
            .total();
            game.roll_card(card);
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
        if let Some(hero) = key.strip_prefix(AGE).and_then(|s| s.parse::<usize>().ok()) {
            let medal = u32::from(game.held(hero, MEDALLION) > 0);
            let decades = total.saturating_sub(medal);
            self.grow_older(game, hero, decades);
        } else if key == BLOOD {
            let asked = self.points > 0;
            self.points += total;
            if !asked {
                self.ask_feed(game);
            }
        } else if key == RITUAL
            && row == 0
            && let Some(at) = game.room_of(member)
        {
            game.tokens.entry(at).or_default().push(MARK.to_owned());
            game.change_counter("ritual", 1);
            game.check_outcome();
        }
    }

    fn chose(
        &mut self,
        game: &mut Game,
        key: &str,
        option: usize,
        member: usize,
        _rng: &mut fastrand::Rng,
    ) {
        let stat = match key {
            WEAR_BODY => BODY.get(option),
            WEAR_MIND => MIND.get(option),
            FEED => Stat::ALL.get(option),
            _ => None,
        };
        let Some(&stat) = stat else {
            return;
        };
        if key == FEED {
            game.change_trait(member, stat, 1);
            self.points = self.points.saturating_sub(1);
            self.ask_feed(game);
        } else {
            game.change_trait(member, stat, -1);
        }
    }

    /// The traitor can never have the Medallion.
    fn may_take(&self, game: &Game, member: usize, item: &str) -> bool {
        item != MEDALLION || game.role(member) == Role::Hero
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

    fn step(&mut self, game: &mut Game, id: &str, member: usize, _rng: &mut fastrand::Rng) {
        let stat = match id {
            SANITY => Stat::Sanity,
            KNOWLEDGE => Stat::Knowledge,
            _ => return,
        };
        let card = RollCard::new(
            RITUAL,
            member,
            "Ritual of Rejuvenation",
            RollDice::Trait(stat, 0),
        )
        .text(format!(
            "Roll {}: 5 or more completes the ritual here",
            stat.name()
        ))
        .pass(5, "The ritual is performed", "The ritual fails");
        game.roll_card(card);
    }
}
