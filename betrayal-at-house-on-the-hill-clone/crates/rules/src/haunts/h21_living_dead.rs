//! Haunt 21, House of the Living Dead.

use std::collections::{BTreeMap, BTreeSet};

use data::{CardKind, Stat, Winner};

use super::{Room, heroes_win};
use crate::game::{AttackInfo, AttackMods, DefeatResult, Foe, Game, HauntScript, Hit, Outcome};
use crate::haunt::Role;

/// Where the Zombies rise, in the order they are filled.
const PICK: &str = "pick_item";
const ELEVATOR: &str = "mystic_elevator";
const GRAVES: [&str; 8] = [
    "crypt",
    "graveyard",
    "entrance_hall",
    "underground_lake",
    "gardens",
    "chapel",
    "conservatory",
    "pentagram_chamber",
];

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct LivingDead {
    begun: bool,
    /// Whose Zombie each of the risen is.
    risen: BTreeMap<u32, usize>,
    /// Whose Zombie last got the better of each hero.
    mauled: BTreeMap<usize, usize>,
    /// Those whose Zombie has killed a hero.
    killers: BTreeSet<usize>,
    /// The explorer who has just won a fight.
    victor: Option<usize>,
    /// The items a hero is choosing among.
    drawn: Vec<String>,
}

impl LivingDead {
    fn is_zombie(game: &Game, token: u32) -> bool {
        game.living_monsters("zombie").contains(&token)
    }
}

impl HauntScript for LivingDead {
    fn setup(&mut self, game: &mut Game, _rng: &mut fastrand::Rng) {
        if let Some(traitor) = game.traitor() {
            let at = game.room_of(traitor);
            game.kill(traitor);
            if let Some((area, pos)) = at {
                game.spawn_haunt_monster("zombie_lord", area, pos, 1);
            }
        }
        let graves: Vec<Room> = game.found(&GRAVES);
        let players = game.party.len();
        let mut used: Vec<Room> = Vec::new();
        for index in 0..players {
            if let Some(&at) = graves.get(index % graves.len().max(1)) {
                game.spawn_haunt_monster("zombie", at.0, at.1, 1);
                if !used.contains(&at) {
                    used.push(at);
                }
            }
        }
        // A second for each room that has one.
        for at in used {
            game.spawn_haunt_monster("zombie", at.0, at.1, 1);
        }
        self.begun = true;
    }

    /// The dead rise, and their player moves them.
    fn on_death(&mut self, game: &mut Game, member: usize) {
        if !self.begun || game.role(member) != Role::Hero {
            return;
        }
        if let Some(&owner) = self.mauled.get(&member)
            && owner != member
        {
            self.killers.insert(owner);
        }
        if let Some((area, pos)) = game.room_of(member) {
            for token in game.spawn_haunt_monster("zombie", area, pos, 1) {
                self.risen.insert(token, member);
            }
        }
    }

    fn monster_controller(&self, _game: &Game, token: u32) -> Option<usize> {
        self.risen.get(&token).copied()
    }

    fn settled(
        &mut self,
        _game: &mut Game,
        attacker: Foe,
        defender: Foe,
        winner: Option<Foe>,
        _rng: &mut fastrand::Rng,
    ) {
        self.victor = match winner {
            Some(Foe::Explorer(member)) => Some(member),
            _ => None,
        };
        let loser = [attacker, defender]
            .into_iter()
            .find(|&each| winner.is_some() && Some(each) != winner);
        if let (Some(Foe::Monster(token)), Some(Foe::Explorer(victim))) = (winner, loser) {
            match self.risen.get(&token) {
                Some(&owner) => self.mauled.insert(victim, owner),
                None => self.mauled.remove(&victim),
            };
        }
    }

    fn turn_end(
        &mut self,
        _game: &mut Game,
        _member: usize,
        _role: Role,
        _rng: &mut fastrand::Rng,
    ) {
        self.mauled.clear();
    }

    /// A hero who would draw an item draws three and keeps one.
    fn before_draw(
        &mut self,
        game: &mut Game,
        member: usize,
        kind: CardKind,
        rng: &mut fastrand::Rng,
    ) -> bool {
        if kind != CardKind::Item || game.role(member) != Role::Hero || !self.drawn.is_empty() {
            return false;
        }
        let drawn = game.draw_items(3, rng);
        match drawn.len() {
            0 => return false,
            1 => game.keep_item(member, &drawn, 0),
            _ => {
                let names = drawn
                    .iter()
                    .map(|id| {
                        let card = game.data.card(id);
                        card.map_or_else(|| id.clone(), |card| card.name().to_owned())
                    })
                    .collect();
                self.drawn = drawn;
                game.ask(member, PICK, "Which item do you keep?", names);
            }
        }
        true
    }

    fn chose(
        &mut self,
        game: &mut Game,
        key: &str,
        option: usize,
        member: usize,
        _rng: &mut fastrand::Rng,
    ) {
        if key == PICK {
            game.keep_item(member, &std::mem::take(&mut self.drawn), option);
        }
    }

    /// The Lord can work the elevator, which the Zombies cannot.
    fn monster_rides(&self, game: &Game, token: u32) -> bool {
        game.house.find(ELEVATOR).is_some() && game.living_monsters("zombie_lord").contains(&token)
    }

    fn attack_modifiers(&mut self, game: &Game, attack: &AttackInfo) -> AttackMods {
        let mut mods = AttackMods::default();
        if attack.stat == Stat::Might
            && let (Foe::Monster(token), Foe::Explorer(victim)) = (attack.attacker, attack.defender)
            && Self::is_zombie(game, token)
            && game.held(victim, "holy_symbol") > 0
        {
            mods.attacker_dice = -2;
        }
        mods
    }

    fn defeat_result(&mut self, game: &Game, hit: &Hit) -> Option<DefeatResult> {
        // A blast has no fight, and is the work of whoever's turn it is.
        let attacker = self.victor.take().unwrap_or(game.active);
        if Self::is_zombie(game, hit.token) {
            let blade = hit.weapon.is_some() && hit.stat == Some(Stat::Might);
            let dynamite = hit.weapon.as_deref() == Some("dynamite");
            (blade || dynamite).then_some(DefeatResult::Kill)
        } else {
            // Only the Medallion can harm the Lord.
            Some(if game.held(attacker, "medallion") > 0 {
                DefeatResult::Damage(hit.margin)
            } else {
                DefeatResult::NoEffect
            })
        }
    }

    fn check_win(&mut self, game: &Game) -> Option<Outcome> {
        if !self.begun {
            return None;
        }
        if game.living_monsters("zombie_lord").is_empty() {
            Some(heroes_win("the Zombie Lord is destroyed"))
        } else if game.living_monsters("zombie").is_empty() {
            Some(heroes_win("every Zombie is destroyed"))
        } else if game.heroes().is_empty() && !self.killers.is_empty() {
            // Those whose Zombie killed a hero share the traitor's win.
            let mut won = Outcome::new(Winner::Traitor, "every hero is dead");
            let winners = game
                .traitor()
                .into_iter()
                .chain(self.killers.iter().copied());
            won.names = winners.map(|each| game.name_of(each)).collect();
            Some(won)
        } else {
            None
        }
    }
}
