//! How monsters work (rulebook pages 18–19).

use data::Stat;

/// Who moves a monster.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub enum Mover {
    /// The traitor's player, or the game when there is none to.
    #[default]
    Traitor,
    Game,
    /// It stays where it is.
    Nobody,
}

/// What a monster can do and be, unless a haunt says otherwise.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct Kind {
    pub name: String,
    /// The stats it has, with their values. A monster may have only some of the four; it
    /// cannot be attacked with one it lacks. Speed is rolled for moving.
    pub stats: Vec<(Stat, u32)>,
    /// Defeat means stun, not death, unless a haunt says it is killed.
    pub dies_when_defeated: bool,
    /// Monsters can't carry items unless the haunt says so.
    pub carries_items: bool,
    /// Monsters can't explore new rooms unless the haunt says so.
    pub explores: bool,
    /// Whether it slows the heroes it shares a room with.
    pub slows: bool,
    /// Whether opponents never slow it.
    pub unslowed: bool,
    /// Hit points it starts with, if the damage of lost fights is taken off them.
    pub hp: Option<u32>,
    /// Traits an attack on it does nothing with.
    pub immune_stats: Vec<Stat>,
    /// Weapons (item card ids) an attack on it does nothing with.
    pub immune_items: Vec<String>,
    /// It moves through walls: to any room next to it.
    pub passes_walls: bool,
    /// Monsters of this kind roll Speed once for all of them.
    pub group_moves: bool,
    /// It moves this many rooms rather than rolling Speed.
    pub fixed_moves: Option<u32>,
    /// The id of the haunt's monster it was made from, if it was.
    pub def: Option<String>,
    pub mover: Mover,
    pub attacks: bool,
    /// It has to attack an explorer in its room, if it can.
    pub must_attack: bool,
    pub attackable: bool,
    /// The traits it can be attacked with, if fewer than those it has.
    pub attacked_with: Vec<Stat>,
    /// The traits it attacks with, if fewer than those it has.
    pub attacks_with: Vec<Stat>,
}

impl Kind {
    /// A monster of the usual kind, with these stats.
    pub fn new(name: &str, stats: Vec<(Stat, u32)>) -> Self {
        Self {
            name: name.to_owned(),
            stats,
            dies_when_defeated: false,
            carries_items: false,
            explores: false,
            slows: true,
            unslowed: false,
            hp: None,
            immune_stats: Vec::new(),
            immune_items: Vec::new(),
            passes_walls: false,
            group_moves: true,
            fixed_moves: None,
            def: None,
            mover: Mover::default(),
            attacks: true,
            must_attack: false,
            attackable: true,
            attacked_with: Vec::new(),
            attacks_with: Vec::new(),
        }
    }

    pub fn stat(&self, stat: Stat) -> Option<u32> {
        self.stats
            .iter()
            .find(|&&(each, _)| each == stat)
            .map(|&(_, value)| value)
    }

    /// The stats it has, which attacks on it must use one of.
    pub fn has(&self) -> Vec<Stat> {
        self.stats.iter().map(|&(stat, _)| stat).collect()
    }
}

/// One monster token.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct Monster {
    /// Numbered for easy tracking.
    pub token: u32,
    pub stunned: bool,
    /// Whether the current monster turn is one it misses.
    missing: bool,
    pub dead: bool,
    /// Hit points left, for a monster that has them.
    pub hp: Option<u32>,
}

impl Monster {
    pub fn new(token: u32) -> Self {
        Self {
            token,
            stunned: false,
            missing: false,
            dead: false,
            hp: None,
        }
    }

    /// Takes `damage` off its hit points, and kills it at 0. Says whether it is dead.
    pub fn wound(&mut self, damage: u32) -> bool {
        let left = self.hp.unwrap_or(0).saturating_sub(damage);
        self.hp = Some(left);
        if left == 0 {
            self.dead = true;
        }
        self.dead
    }

    /// Flipped over to the side with the "S".
    pub fn stun(&mut self) {
        self.stunned = true;
    }

    /// Defeated: stunned, or killed if the haunt says that is what happens.
    pub fn defeat(&mut self, kind: &Kind) {
        if kind.hp.is_some() {
            self.wound(1);
        } else if kind.dies_when_defeated {
            self.dead = true;
        } else {
            self.stun();
        }
    }

    /// Starts its turn, and says whether it acts: "a stunned monster misses its next
    /// turn".
    pub fn begin_turn(&mut self) -> bool {
        self.missing = self.stunned;
        !self.missing && !self.dead
    }

    /// "At the end of the monster's next turn, flip it back." A monster stunned during
    /// its own turn has not yet missed one, so it stays stunned through the next.
    pub fn end_turn(&mut self) {
        if self.missing {
            self.stunned = false;
            self.missing = false;
        }
    }

    /// Whether it slows heroes: stunned monsters do not.
    pub fn slows(&self, kind: &Kind) -> bool {
        kind.slows && !self.stunned && !self.dead
    }
}

/// Rolling for the moves of a group of monsters of one type: once for all of them.
pub fn group_moves(speed: u32, rng: &mut fastrand::Rng) -> u32 {
    let thrown =
        crate::roll::Roll::throw(crate::roll::Kind::Fixed, crate::roll::Pool::new(speed), rng);
    crate::movement::monster_moves(thrown.total())
}

/// Whether a monster can use the effect of a room: monsters ignore harmful text, and get
/// nothing from text that raises a trait.
pub fn room_text_applies(harmful: bool, raises_a_trait: bool) -> bool {
    !harmful && !raises_a_trait
}

/// Which side of a "once during each traitor and monster set of turns" action: the
/// Mystic Elevator moves the first time either the traitor or a monster enters it each
/// round.
#[derive(Debug, Clone, Copy, Default, serde::Deserialize, serde::Serialize)]
pub struct VillainRound {
    elevator_moved: bool,
}

impl VillainRound {
    /// `true` the first time it is asked in a round.
    /// Whether the elevator can still move this round, without moving it.
    pub fn move_elevator_allowed(&self) -> bool {
        !self.elevator_moved
    }

    pub fn move_elevator(&mut self) -> bool {
        !std::mem::replace(&mut self.elevator_moved, true)
    }

    pub fn new_round(&mut self) {
        self.elevator_moved = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bat() -> Kind {
        Kind::new("Bat", vec![(Stat::Speed, 4), (Stat::Might, 3)])
    }

    #[test]
    fn a_monster_has_only_the_stats_it_is_given() {
        let kind = Kind::new("Banshee", vec![(Stat::Speed, 5)]);
        assert_eq!(kind.has(), vec![Stat::Speed]);
        assert_eq!(kind.stat(Stat::Speed), Some(5));
        assert_eq!(kind.stat(Stat::Might), None);
    }

    #[test]
    fn by_default_monsters_cannot_carry_items_or_explore() {
        let kind = bat();
        assert!(!kind.carries_items);
        assert!(!kind.explores);
        assert!(!kind.dies_when_defeated);
    }

    #[test]
    fn a_stunned_monster_misses_its_next_turn_and_then_recovers() {
        let kind = bat();
        let mut monster = Monster::new(1);
        monster.defeat(&kind);
        assert!(monster.stunned);
        assert!(!monster.slows(&kind));
        assert!(!monster.begin_turn(), "it misses this turn");
        monster.end_turn();
        assert!(
            !monster.stunned,
            "flipped back at the end of the turn it missed"
        );
        assert!(monster.begin_turn());
        assert!(monster.slows(&kind));
    }

    #[test]
    fn a_monster_stunned_on_its_own_turn_misses_the_next_one() {
        let kind = bat();
        let mut monster = Monster::new(1);
        assert!(monster.begin_turn());
        monster.stun();
        monster.end_turn();
        assert!(monster.stunned, "that turn was not one it missed");
        assert!(!monster.begin_turn());
        monster.end_turn();
        assert!(!monster.stunned);
        assert!(monster.slows(&kind));
    }

    #[test]
    fn a_haunt_can_make_defeat_death() {
        let mut kind = bat();
        kind.dies_when_defeated = true;
        let mut monster = Monster::new(2);
        monster.defeat(&kind);
        assert!(monster.dead);
        assert!(!monster.begin_turn());
    }

    #[test]
    fn a_group_rolls_once_and_moves_at_least_one() {
        let mut rng = fastrand::Rng::with_seed(9);
        for _ in 0..50 {
            assert!(group_moves(1, &mut rng) >= 1);
            assert!(group_moves(3, &mut rng) <= 6);
        }
    }

    #[test]
    fn monsters_use_only_the_helpful_text_that_does_not_raise_a_trait() {
        assert!(room_text_applies(false, false));
        assert!(!room_text_applies(true, false), "harmful text is ignored");
        assert!(!room_text_applies(false, true), "no trait gains from rooms");
    }

    #[test]
    fn the_elevator_moves_once_in_each_round_of_the_traitor_and_monsters() {
        let mut round = VillainRound::default();
        assert!(round.move_elevator());
        assert!(!round.move_elevator());
        round.new_round();
        assert!(round.move_elevator());
    }
}
