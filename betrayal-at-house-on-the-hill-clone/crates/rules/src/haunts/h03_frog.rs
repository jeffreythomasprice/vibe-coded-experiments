//! Haunt 3, Frog-Leg Stew. The Witch casts the spell that suits where she is.

use data::{Area, DamageKind, Stat};
use house::Pos;

use super::{Room, heroes_win, traitor_wins};
use crate::game::{FightReport, Foe, Game, HauntOption, HauntScript, Outcome, RollCard, RollDice};
use crate::haunt::Role;

const ROOTS: [&str; 3] = ["conservatory", "larder", "kitchen"];
const ROOT: &str = "root_token";
const FROG: &str = "frog";
const UNFROG: &str = "unfrog";
const WINGS: &str = "wings_of_raven";
const RESIST: &str = "frog_resist:";
const SPELL: &str = "frog_spell:";
const BOLT: &str = "frog_bolt:";
const REVERSE: &str = "frog_unfrog";

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Frog {
    begun: bool,
    cat_out: bool,
    /// The Witch, while her player picks where Wings of Raven takes her.
    winging: Option<u32>,
}

impl Frog {
    fn root(game: &mut Game, at: Room) {
        game.tokens.entry(at).or_default().push(ROOT.to_owned());
    }

    fn frog_here(game: &Game, member: usize) -> Option<usize> {
        game.in_state(FROG)
            .into_iter()
            .find(|&frog| game.room_of(frog) == game.room_of(member))
    }

    fn croak(&mut self, game: &mut Game, hero: usize) {
        game.drop_everything(hero);
        game.add_state(hero, FROG);
        for stat in [Stat::Might, Stat::Knowledge] {
            game.party[hero].stats.get_mut(stat).to_lowest();
        }
        game.notice(format!("{} is a Frog", game.name_of(hero)));
        if !self.cat_out
            && let Some(haunt) = &game.haunt
            && let Some((area, pos)) = game.house.find(&haunt.room)
        {
            self.cat_out = true;
            game.spawn_haunt_monster("cat", area, pos, 1);
        }
    }

    fn cast(&mut self, game: &mut Game, witch: u32, rng: &mut fastrand::Rng) {
        let Some(at) = game.monster_room(witch) else {
            return;
        };
        let prey: Vec<usize> = game
            .heroes()
            .into_iter()
            .filter(|&hero| !game.has_state(hero, FROG))
            .collect();
        if let Some(&hero) = prey.iter().find(|&&hero| game.room_of(hero) == Some(at)) {
            let name = game.name_of(hero);
            game.roll_card(
                RollCard::new(
                    format!("{RESIST}{hero}"),
                    hero,
                    "Resist the spell",
                    RollDice::Trait(Stat::Sanity, 0),
                )
                .text(format!(
                    "The Witch casts a spell on {name}. The Witch then rolls 6 dice, and {name} \
                     is turned into a Frog if she rolls more than this Sanity roll."
                ))
                .total(),
            );
            return;
        }
        let sight = game
            .house
            .board(at.0)
            .map(|board| board.line_of_sight(at.1, |_| false))
            .unwrap_or_default();
        let seen = prey.iter().copied().find(|&hero| {
            game.room_of(hero)
                .is_some_and(|room| room.0 == at.0 && sight.contains(&room.1))
        });
        if let Some(hero) = seen {
            let name = game.name_of(hero);
            let roller = game.villain_roller();
            game.roll_card(
                RollCard::new(
                    format!("{BOLT}{hero}"),
                    roller,
                    "The Witch's bolt",
                    RollDice::Fixed(2),
                )
                .text(format!("{name} takes the total as physical damage."))
                .total(),
            );
        } else if game.manual_monsters
            && !prey.is_empty()
            && let Some(traitor) = game.traitor()
        {
            // Any room in the house, as her player says.
            let rooms: Vec<Room> = game
                .open_rooms()
                .into_iter()
                .map(|(_, area, pos)| (area, pos))
                .filter(|&room| room != at)
                .collect();
            if !rooms.is_empty() {
                self.winging = Some(witch);
                game.ask_room(
                    traitor,
                    WINGS,
                    "Wings of Raven: which room does the Witch move to?",
                    rooms,
                    Vec::new(),
                );
            }
        } else if let Some(to) = rng.choice(prey).and_then(|hero| game.room_of(hero)) {
            game.move_monster(witch, to);
        }
    }
}

impl HauntScript for Frog {
    fn setup(&mut self, game: &mut Game, _rng: &mut fastrand::Rng) {
        self.begun = true;
        for at in game.found(&ROOTS) {
            Self::root(game, at);
        }
    }

    fn on_room_discovered(
        &mut self,
        game: &mut Game,
        area: Area,
        pos: Pos,
        _rng: &mut fastrand::Rng,
    ) {
        if ROOTS.contains(&game.room_name(area, pos).as_str()) {
            Self::root(game, (area, pos));
        }
    }

    fn picked(
        &mut self,
        game: &mut Game,
        key: &str,
        at: Room,
        _member: usize,
        _rng: &mut fastrand::Rng,
    ) {
        if key == WINGS
            && let Some(witch) = self.winging.take()
        {
            game.move_monster(witch, at);
        }
    }

    /// Casting the spell takes her turn, so she does not walk from where she was.
    fn monster_steps(&self, _game: &Game, token: u32, steps: u32) -> u32 {
        if self.winging == Some(token) {
            0
        } else {
            steps
        }
    }

    fn monster_turn(&mut self, game: &mut Game, token: u32, rng: &mut fastrand::Rng) {
        if game.living_monsters("witch").contains(&token) {
            self.cast(game, token, rng);
        }
    }

    fn monster_targets(&self, game: &Game, token: u32) -> Option<Vec<Room>> {
        game.living_monsters("cat").contains(&token).then(|| {
            game.in_state(FROG)
                .into_iter()
                .filter_map(|frog| game.room_of(frog))
                .collect()
        })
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
            (Foe::Monster(token), Foe::Explorer(member)) => {
                // The Cat is after Frogs, and the Witch leaves them to it.
                game.living_monsters("cat").contains(&token) == game.has_state(member, FROG)
            }
            (Foe::Explorer(member), Foe::Explorer(other)) => {
                !(game.has_state(other, FROG) && game.role(member) != Role::Hero)
            }
            (Foe::Explorer(_), Foe::Monster(token)) => {
                game.counter("mortal") > 0 || !game.living_monsters("witch").contains(&token)
            }
            _ => true,
        }
    }

    fn fought(&mut self, game: &mut Game, fight: &FightReport, _rng: &mut fastrand::Rng) -> bool {
        match (fight.winner, fight.loser) {
            (Foe::Monster(cat), Foe::Explorer(frog))
                if game.living_monsters("cat").contains(&cat) && game.has_state(frog, FROG) =>
            {
                game.notice(format!("The Cat eats {}", game.name_of(frog)));
                game.kill(frog);
                true
            }
            _ => false,
        }
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        if game.role(member) == Role::Hero
            && game.held(member, "book") > 0
            && !game.has_state(member, FROG)
            && !game.acted(UNFROG)
            && Self::frog_here(game, member).is_some()
        {
            vec![HauntOption::new(
                UNFROG,
                "Turn the Frog back (Knowledge 4+)",
            )]
        } else {
            Vec::new()
        }
    }

    fn may_use(&self, game: &Game, member: usize, _action: &str) -> bool {
        !game.has_state(member, FROG)
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, _rng: &mut fastrand::Rng) {
        if id != UNFROG || Self::frog_here(game, member).is_none() {
            return;
        }
        game.roll_card(
            RollCard::new(
                REVERSE,
                member,
                "Turn the Frog back",
                RollDice::Trait(Stat::Knowledge, 0),
            )
            .text("Read the spell from the book: Knowledge 4+ turns the Frog back.")
            .pass(4, "The Frog is a hero again", "Nothing happens"),
        );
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
        if let Some(hero) = key
            .strip_prefix(RESIST)
            .and_then(|s| s.parse::<usize>().ok())
        {
            let name = game.name_of(hero);
            let roller = game.villain_roller();
            game.roll_card(
                RollCard::new(
                    format!("{SPELL}{hero}"),
                    roller,
                    "The Witch's spell",
                    RollDice::Fixed(6),
                )
                .text(format!(
                    "{name} rolled {total} for Sanity. Rolling more than that turns {name} into a Frog."
                ))
                .pass(total + 1, "A Frog!", "The spell fails"),
            );
        } else if let Some(hero) = key
            .strip_prefix(SPELL)
            .and_then(|s| s.parse::<usize>().ok())
        {
            if row == 0 && !game.party[hero].dead && !game.has_state(hero, FROG) {
                self.croak(game, hero);
            }
        } else if let Some(hero) = key.strip_prefix(BOLT).and_then(|s| s.parse::<usize>().ok()) {
            game.damage(hero, DamageKind::Physical, total);
        } else if key == REVERSE
            && row == 0
            && let Some(frog) = Self::frog_here(game, member)
        {
            game.remove_state(frog, FROG);
            for stat in Stat::ALL {
                game.party[frog].stats.get_mut(stat).heal();
            }
        }
    }

    fn check_win(&mut self, game: &Game) -> Option<Outcome> {
        if !self.begun {
            return None;
        }
        if game.living_monsters("witch").is_empty() {
            return Some(heroes_win("the Witch is dead"));
        }
        let heroes = game.heroes();
        (!heroes.is_empty() && heroes.iter().all(|&hero| game.has_state(hero, FROG)))
            .then(|| traitor_wins("every hero is a Frog"))
    }
}
