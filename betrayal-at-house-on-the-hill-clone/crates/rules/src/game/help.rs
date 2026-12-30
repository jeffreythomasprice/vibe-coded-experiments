//! Explorers helping or hindering each other's acts: freeing someone from what holds them,
//! and what a condition stops its holder doing.

use data::Prevents;

use super::Game;

/// The key under which a task roll is written down for the turn: "you may only attempt
/// one task roll a turn, even when different traits could do it".
pub const TASK: &str = "task";

impl Game {
    /// Whether something on the member keeps them from acting: using items, fixtures or
    /// attacking.
    pub fn prevented_from_acting(&self, member: usize) -> bool {
        self.effects_of(member).no_act
            || self.party.get(member).is_some_and(|member| {
                member
                    .conditions
                    .iter()
                    .any(|condition| condition.rule.prevents.contains(&Prevents::Act))
            })
    }

    /// Whom the active character could help free, with the condition's id and name.
    pub fn freeable_here(&self) -> Vec<(usize, u32, String)> {
        if !self.idle() || self.prevented_from_acting(self.active) {
            return Vec::new();
        }
        let here = self.room_of(self.active);
        (0..self.party.len())
            .filter(|&other| other != self.active && !self.party[other].dead)
            .filter(|&other| self.room_of(other) == here)
            .filter(|&other| self.can_interact(self.active, other))
            .flat_map(|other| {
                self.party[other]
                    .conditions
                    .iter()
                    .filter(|condition| condition.rule.freeable_by_others.is_some())
                    .map(move |condition| (other, condition.id, condition.name.clone()))
            })
            .collect()
    }

    /// Whether the active character can try to free someone now: it is a task roll, one a
    /// turn.
    pub fn can_free(&self) -> bool {
        !self.freeable_here().is_empty() && !self.attempts.made(TASK)
    }

    /// The active character rolls to free another from a condition. A success lets them
    /// go; a failure leaves them held, and the roll is the active character's task for the
    /// turn.
    pub fn free_other(&mut self, victim: usize, condition: u32, rng: &mut fastrand::Rng) {
        if !self.can_free() {
            return;
        }
        let Some(freeing) = self
            .party
            .get(victim)
            .and_then(|member| member.conditions.iter().find(|each| each.id == condition))
            .and_then(|each| each.rule.freeable_by_others)
        else {
            return;
        };
        self.attempts.attempt(TASK);
        let helper = self.party[self.active].name.clone();
        let held = self.party[victim].name.clone();
        let card = super::RollCard::new(
            format!("{}free:{victim}:{condition}", super::ENGINE),
            self.active,
            format!("Free {held}"),
            super::RollDice::Trait(freeing.check, 0),
        )
        .text(format!(
            "{helper} tries to free {held} with {}. {}+ frees them.",
            freeing.check.name(),
            freeing.at_least
        ))
        .pass(freeing.at_least, "Freed!", "Still held.");
        self.roll_card(card);
        self.advance(rng);
    }

    /// The roll to free someone has come out: a success lets them go.
    pub(super) fn freeing_rolled(&mut self, rest: &str, row: usize) {
        let mut parts = rest.splitn(2, ':');
        let victim = parts.next().and_then(|part| part.parse::<usize>().ok());
        let condition = parts.next().and_then(|part| part.parse::<u32>().ok());
        let (Some(victim), Some(condition)) = (victim, condition) else {
            return;
        };
        if row == 0
            && let Some(member) = self.party.get_mut(victim)
        {
            member.conditions.retain(|each| each.id != condition);
            self.refresh_reach();
        }
    }
}
