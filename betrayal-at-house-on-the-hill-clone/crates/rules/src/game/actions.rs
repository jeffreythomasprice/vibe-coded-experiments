//! What a haunt lets explorers do on their turn: the actions listed in its data, with
//! their conditions and rolls, and those its code adds.

use cards::{Face, check_face};
use data::{ActionDef, ActionDefOnce, ActionDefWho, ActionRoll, Effect, Outcome, SetupStep, Stat};

use super::{Game, HauntOption, Origin, Source, TASK};
use crate::haunt::Role;

/// The start of the id of the script effect that carries an action's roll back.
pub(super) const ROLLED: &str = "haunt_action:";

impl Game {
    /// What the active character can do now that is the haunt's own.
    pub fn haunt_actions(&self) -> Vec<HauntOption> {
        let member = self.active;
        if !self.idle()
            || self.attacking.is_some()
            || self.everyone_dead()
            || self.party.get(member).is_none_or(|member| member.dead)
            || self.prevented_from_acting(member)
        {
            return Vec::new();
        }
        let mut options: Vec<HauntOption> = self.haunt_def().map_or_else(Vec::new, |def| {
            def.actions
                .iter()
                .filter(|action| self.action_open(action, member))
                .map(|action| HauntOption::new(&action.id, &action.label))
                .collect()
        });
        if let Some(rt) = &self.rt {
            for script in [&rt.script, &rt.extra].into_iter().flatten() {
                options.extend(script.actions(self, member));
            }
        }
        options
    }

    /// Whether the member may do this action of the data now.
    fn action_open(&self, action: &ActionDef, member: usize) -> bool {
        let traitor = self.role(member) != Role::Hero;
        let who = match action.who {
            ActionDefWho::Heroes => !traitor,
            ActionDefWho::Traitor => traitor,
            ActionDefWho::Everyone => true,
        };
        let Some((area, pos)) = self.room_of(member) else {
            return false;
        };
        let room = self.room_name(area, pos);
        who && (action.rooms.is_empty() || action.rooms.contains(&room))
            && action
                .symbol
                .is_none_or(|symbol| self.room_cards.get(&room).copied().flatten() == Some(symbol))
            && action.holds.iter().all(|item| self.held(member, item) > 0)
            && action.token.as_ref().is_none_or(|token| {
                self.tokens
                    .get(&(area, pos))
                    .is_some_and(|tokens| tokens.contains(token))
            })
            && action.with_monster.as_ref().is_none_or(|kind| {
                self.monsters.iter().any(|each| {
                    !each.monster.dead
                        && each.at == (area, pos)
                        && each.kind.def.as_ref() == Some(kind)
                })
            })
            && action
                .state
                .as_ref()
                .is_none_or(|state| self.has_state(member, state))
            && action.when.iter().all(|test| {
                let value = self.counter(&test.counter);
                test.at_least
                    .as_ref()
                    .is_none_or(|amount| value >= self.amount(amount))
                    && test
                        .below
                        .as_ref()
                        .is_none_or(|amount| value < self.amount(amount))
            })
            && self.action_left(action, member)
            && self.haunt_may_use(member, &action.id)
            && action.move_cost <= self.moves_left
            && (!action.uses_attack || !self.attacked)
    }

    /// Whether the action has not been used up.
    fn action_left(&self, action: &ActionDef, member: usize) -> bool {
        let Some(rt) = &self.rt else {
            return false;
        };
        match action.once {
            ActionDefOnce::Free => true,
            ActionDefOnce::Turn => {
                !rt.acted_this_turn.contains(&action.id)
                    && (action.roll.is_none() || !self.attempts.made(TASK))
            }
            ActionDefOnce::Room => {
                !rt.acted_this_turn.contains(&action.id)
                    && (action.roll.is_none() || !self.attempts.made(TASK))
                    && self
                        .room_of(member)
                        .is_some_and(|at| !rt.done_rooms.contains(&(action.id.clone(), at)))
            }
            ActionDefOnce::Game => {
                !rt.done_actions.contains(&action.id)
                    && !rt.acted_this_turn.contains(&action.id)
                    && (action.roll.is_none() || !self.attempts.made(TASK))
            }
        }
    }

    /// Does the action with this id for the active character.
    pub fn do_haunt_action(&mut self, id: &str, rng: &mut fastrand::Rng) {
        if !self.haunt_actions().iter().any(|option| option.id == id) {
            return;
        }
        let member = self.active;
        let action = self
            .haunt_def()
            .and_then(|def| def.actions.iter().find(|action| action.id == id))
            .cloned();
        let Some(action) = action else {
            if let Some(rt) = &mut self.rt {
                rt.acted_this_turn.insert(id.to_owned());
            }
            self.with_scripts(|script, game| script.step(game, id, member, rng));
            self.check_outcome();
            self.advance(rng);
            return;
        };
        if let Some(rt) = &mut self.rt
            && action.once != ActionDefOnce::Free
        {
            rt.acted_this_turn.insert(action.id.clone());
        }
        self.moves_left = self.moves_left.saturating_sub(action.move_cost);
        if action.move_cost > 0 {
            self.stepped = true;
            self.lingering |= self.moves_left == 0;
            self.refresh_reach();
        }
        self.attacked |= action.uses_attack;
        match &action.roll {
            Some(roll) => {
                if action.once != ActionDefOnce::Free {
                    self.attempts.attempt(TASK);
                }
                let face = self.action_face(&action, roll, member);
                self.queue.push_back(Source::Face {
                    face: Box::new(face),
                    member,
                    origin: Origin::Other,
                });
            }
            None => self.finish_action(&action, true, member, rng),
        }
        self.check_outcome();
        self.advance(rng);
    }

    /// The card an action's roll is made on.
    fn action_face(&self, action: &ActionDef, roll: &ActionRoll, member: usize) -> Face {
        let room = self
            .room_of(member)
            .map(|(area, pos)| self.room_name(area, pos))
            .unwrap_or_default();
        let (mut dice, mut total) = (0, 0);
        for bonus in &roll.bonus {
            let times = if let Some(item) = &bonus.holds {
                i64::from(self.held(member, item) > 0)
            } else if let Some(wanted) = &bonus.room {
                i64::from(*wanted == room)
            } else if let Some(counter) = &bonus.counter {
                self.counter(counter)
            } else {
                1
            };
            dice += bonus.dice * times;
            total += bonus.total * times;
        }
        let need = (self.amount(&roll.at_least) - total).max(0) as u32;
        let outcome = |at_least, result: &str| Outcome {
            at_least,
            effects: vec![Effect::Script {
                id: format!("{ROLLED}{}:{result}", action.id),
            }],
            text: None,
        };
        let outcomes = vec![outcome(need, "ok"), outcome(0, "no")];
        let text = if action.text.is_empty() {
            format!("A roll of {need}+ is needed.")
        } else {
            action.text.clone()
        };
        let mut face = check_face(
            &action.label,
            &text,
            roll.stat.unwrap_or(Stat::Might),
            outcomes,
        );
        if let Some(fixed) = &roll.dice {
            face.check = Vec::new();
            face.roll = Some((self.amount(fixed) + dice).max(0) as u32);
        } else if dice != 0 {
            face.dice_modifiers.push((room, dice as i32));
        }
        face
    }

    /// The roll of an action has come out.
    pub(super) fn action_rolled(&mut self, rest: &str, member: usize, rng: &mut fastrand::Rng) {
        let Some((id, result)) = rest.rsplit_once(':') else {
            return;
        };
        let action = self
            .haunt_def()
            .and_then(|def| def.actions.iter().find(|action| action.id == id))
            .cloned();
        if let Some(action) = action {
            self.finish_action(&action, result == "ok", member, rng);
        }
    }

    fn finish_action(
        &mut self,
        action: &ActionDef,
        made: bool,
        member: usize,
        rng: &mut fastrand::Rng,
    ) {
        if made {
            let at = self.room_of(member);
            if let Some(rt) = &mut self.rt {
                match action.once {
                    ActionDefOnce::Room => {
                        if let Some(at) = at {
                            rt.done_rooms.insert((action.id.clone(), at));
                        }
                    }
                    ActionDefOnce::Game => {
                        rt.done_actions.insert(action.id.clone());
                    }
                    ActionDefOnce::Turn | ActionDefOnce::Free => {}
                }
            }
        }
        let steps: &[SetupStep] = if made {
            &action.success
        } else {
            &action.failure
        };
        self.run_steps_for(steps, member, rng);
        if !made && action.failure.is_empty() {
            self.notice(format!("{}: it does not work", action.label));
        }
        if action.ends_turn {
            self.turn_over |= member == self.active;
        }
        self.check_outcome();
    }
}
