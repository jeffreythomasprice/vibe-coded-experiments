//! Haunt 17, A Breath of Wind.

use cards::Item;
use data::{CardKind, DamageKind, Stat};

use crate::game::{FightReport, Foe, Game, HauntOption, HauntScript, RollCard, RollDice};
use crate::haunt::Role;

/// Where the Poltergeist finds things for itself.
const HAUNTS: [&str; 7] = [
    "junk_room",
    "storeroom",
    "attic",
    "library",
    "wine_cellar",
    "research_laboratory",
    "operating_laboratory",
];
const WAX: [&str; 4] = ["kitchen", "dining_room", "chapel", "gallery"];
const STUB: &str = "candle_stub";
const LIT: &str = "lit_token";
const FIND: &str = "find_candle";
const LIGHT: &str = "light_candle";
const HIT: &str = "wind_hit:";
const FOUND: &str = "wind_find";
const LIT_KEY: &str = "wind_light";

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Wind {
    /// How many things it carried when last counted.
    carried: usize,
}

impl Wind {
    /// Its Might is what the track says.
    fn feel(game: &mut Game) {
        let power = u32::try_from(game.counter("power"))
            .unwrap_or(0)
            .clamp(0, 8);
        for each in &mut game.monsters {
            if each.kind.def.as_deref() == Some("poltergeist") {
                for (stat, value) in &mut each.kind.stats {
                    if *stat == Stat::Might {
                        *value = power;
                    }
                }
            }
        }
    }

    fn count(&mut self, game: &mut Game, token: u32) {
        let now = game
            .monsters
            .iter()
            .find(|each| each.monster.token == token)
            .map_or(0, |each| each.carried.len());
        let change = now as i64 - self.carried as i64;
        self.carried = now;
        game.change_counter("power", change);
        Self::feel(game);
    }

    fn candle_of(game: &Game, member: usize) -> Option<&'static str> {
        [STUB, "candle"]
            .into_iter()
            .find(|id| game.held(member, id) > 0)
    }

    fn lit(game: &Game, member: usize) -> bool {
        game.room_of(member).is_some_and(|at| {
            game.tokens
                .get(&at)
                .is_some_and(|tokens| tokens.iter().any(|token| token == LIT))
        })
    }

    fn haunt_floor(game: &Game) -> Option<data::Area> {
        let haunt = game.haunt.as_ref()?;
        game.house.find(&haunt.room).map(|at| at.0)
    }
}

impl HauntScript for Wind {
    fn setup(&mut self, game: &mut Game, _rng: &mut fastrand::Rng) {
        let room = game.haunt.as_ref().map(|haunt| haunt.room.clone());
        if let Some((area, pos)) = room.and_then(|room| game.house.find(&room)) {
            game.spawn_haunt_monster("poltergeist", area, pos, 1);
        }
    }

    fn monster_turn(&mut self, game: &mut Game, token: u32, rng: &mut fastrand::Rng) {
        self.count(game, token);
        let Some(at) = game.monster_room(token) else {
            return;
        };
        if HAUNTS.contains(&game.room_name(at.0, at.1).as_str())
            && let Some(card) = game.decks.draw(CardKind::Item, rng)
            && let Some(item) = Item::from_card(&card)
            && let Some(each) = game.monsters.iter_mut().find(|e| e.monster.token == token)
        {
            each.carried.push(item);
            game.notice("The Poltergeist finds something");
            self.count(game, token);
        }
    }

    fn monster_moved(&mut self, game: &mut Game, token: u32, _rng: &mut fastrand::Rng) {
        self.count(game, token);
    }

    fn may_attack(
        &self,
        game: &Game,
        attacker: Foe,
        defender: Foe,
        stat: Option<Stat>,
        weapon: Option<&str>,
    ) -> bool {
        match (attacker, defender, stat) {
            (Foe::Explorer(_), Foe::Monster(_), Some(Stat::Might)) => false,
            (Foe::Explorer(hero), Foe::Monster(_), Some(Stat::Sanity)) => {
                ["ring", "skull_card", "bell"]
                    .iter()
                    .any(|id| game.held(hero, id) > 0)
            }
            (Foe::Explorer(_), Foe::Monster(_), _) => weapon != Some("revolver"),
            _ => true,
        }
    }

    fn fought(&mut self, game: &mut Game, fight: &FightReport, _rng: &mut fastrand::Rng) -> bool {
        match (fight.winner, fight.loser) {
            (Foe::Explorer(hero), Foe::Monster(token)) => {
                if fight.stat == Stat::Sanity {
                    game.change_counter("power", -i64::from(fight.margin));
                    Self::feel(game);
                } else if let Some(each) =
                    game.monsters.iter_mut().find(|e| e.monster.token == token)
                    && let Some(item) = each.carried.pop()
                {
                    let member = &mut game.party[hero];
                    member.inventory.add(item, &mut member.stats);
                    self.count(game, token);
                }
                true
            }
            (Foe::Monster(_), Foe::Explorer(victim)) => {
                let kind = if fight.stat == Stat::Sanity {
                    DamageKind::Mental
                } else {
                    DamageKind::Physical
                };
                let tag = if kind == DamageKind::Mental {
                    "mental"
                } else {
                    "physical"
                };
                let name = game.name_of(victim);
                let roller = game.villain_roller();
                game.roll_card(
                    RollCard::new(
                        format!("{HIT}{victim}:{tag}"),
                        roller,
                        "Poltergeist's blow",
                        RollDice::Fixed(1),
                    )
                    .text(format!("{name} takes the total as {tag} damage."))
                    .total(),
                );
                true
            }
            _ => false,
        }
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        let mut actions = Vec::new();
        if game.role(member) != Role::Hero {
            return actions;
        }
        if WAX.contains(&game.room_id_of(member).as_str()) && !game.acted(FIND) {
            actions.push(HauntOption::new(FIND, "Find a candle (Speed 3+)"));
        }
        if Self::candle_of(game, member).is_some()
            && !game.acted(LIGHT)
            && !Self::lit(game, member)
            && game.room_of(member).map(|at| at.0) == Self::haunt_floor(game)
        {
            actions.push(HauntOption::new(
                LIGHT,
                "Set the candle down (Knowledge 5+)",
            ));
        }
        actions
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, _rng: &mut fastrand::Rng) {
        match id {
            FIND => game.roll_card(
                RollCard::new(
                    FOUND,
                    member,
                    "Find a candle",
                    RollDice::Trait(Stat::Speed, 0),
                )
                .text("Look for a candle: Speed 3+ finds a candle stub.")
                .pass(3, "You find a candle stub", "No candle turns up"),
            ),
            LIGHT => {
                if Self::candle_of(game, member).is_none() {
                    return;
                }
                game.roll_card(
                    RollCard::new(
                        LIT_KEY,
                        member,
                        "Set the candle down",
                        RollDice::Trait(Stat::Knowledge, 0),
                    )
                    .text("Light the candle where you stand: Knowledge 5+ keeps it lit.")
                    .pass(
                        5,
                        "The candle burns steadily",
                        "The flame gutters out",
                    ),
                );
            }
            _ => {}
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
        if let Some(rest) = key.strip_prefix(HIT) {
            let mut parts = rest.splitn(2, ':');
            let victim = parts.next().and_then(|v| v.parse::<usize>().ok());
            let kind = if parts.next() == Some("mental") {
                DamageKind::Mental
            } else {
                DamageKind::Physical
            };
            if let Some(victim) = victim {
                game.damage(victim, kind, total);
            }
        } else if key == FOUND {
            if row == 0 {
                game.grant(member, STUB);
            }
        } else if key == LIT_KEY {
            let Some(candle) = Self::candle_of(game, member) else {
                return;
            };
            game.take_item(member, candle);
            if row == 0
                && let Some(at) = game.room_of(member)
            {
                game.tokens.entry(at).or_default().push(LIT.to_owned());
                game.change_counter("candles", 1);
                game.check_outcome();
            }
        }
    }
}
