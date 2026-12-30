//! The screen's side of what an explorer does besides moving: attacking, declining a card as
//! the traitor, helping someone free themselves, taking a link between rooms, picking things
//! up from a pile, and giving an item to someone. Each is a button; what asks a question
//! (whom to attack, whom to give to) shows its answers as buttons in the same column.

use camera::Rect;
use glam::{Vec2, vec2};
use protocol::Command;

use super::Map;
use crate::ui::layout;
use crate::ui::widgets::button_width;

/// One thing a button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    /// Look over the items held, to use, give or drop.
    Items,
    Attack,
    /// The hidden traitor turns their token over.
    RevealTraitor,
    /// The traitor searches for the Stairs From Basement.
    BasementStairs,
    /// Exchange secret tokens with this explorer.
    Exchange(usize),
    /// The traitor chooses not to be affected by the open card.
    Decline,
    /// Try to free this explorer (a place in the party) from this condition.
    Help(usize, u32),
    /// Take the link at this place.
    Link(usize),
    /// Pick up this place of the pile in the room.
    Take(usize),
    /// An answer to the attack being made.
    Choose(usize),
    /// Give the item being given to this explorer.
    GiveTo(usize),
    /// Back out of the question being asked.
    Back,
    /// What the haunt lets them do, by its place in the list.
    Haunt(usize),
    /// Look at one's own secret tokens.
    Tokens,
    /// Cheat: a fight's roll comes to this total for the attacker (`true`) or the defender.
    Force(bool, u32),
}

const ROW: f32 = 22.0;
const WIDTH: f32 = 220.0;

impl Map {
    /// The question being asked in the button column, if one is.
    pub(crate) fn question(&self) -> Option<String> {
        if let Some(attacking) = &self.game.attacking {
            if self.game.asking().is_some_and(|ask| ask.placing.is_some()) {
                return Some(format!("{} (Q/E: turn it)", attacking.prompt));
            }
            return Some(attacking.prompt.clone());
        }
        let serial = self.giving?;
        let item = self
            .game
            .party
            .get(self.game.active)?
            .inventory
            .get(serial)?;
        Some(format!("Give the {} to whom?", item.name))
    }

    /// The buttons for what the active character can do, in UI units, under those for what
    /// the room lets them do.
    pub(crate) fn action_buttons(&self, viewport: Vec2) -> Vec<(Action, String, Rect)> {
        let above = self.end_turn_button(viewport);
        let used = self.fixture_buttons(viewport).len();
        let mut wanted: Vec<(Action, String)> = Vec::new();
        // The unseen have their choices shown only as they peek, but for questions
        // already being asked.
        if self.veiled() && self.game.attacking.is_none() && self.giving.is_none() {
            return Vec::new();
        }
        if let Some(attacking) = &self.game.attacking {
            wanted.extend(
                attacking
                    .labels
                    .iter()
                    .enumerate()
                    .map(|(i, label)| (Action::Choose(i), label.clone())),
            );
            if let (true, Some((attack, defence))) =
                (self.game.cheats().enabled, self.game.due_dice())
            {
                for (attacker, dice) in [(true, attack), (false, defence)] {
                    let side = if attacker { "Attacker" } else { "Defender" };
                    // Every total the dice can come to; a roll is forced one side at a time.
                    wanted.extend(
                        (0..=2 * dice).map(|total| {
                            (Action::Force(attacker, total), format!("{side} {total}"))
                        }),
                    );
                }
            }
        } else if self.giving.is_some() {
            wanted.extend(
                self.game
                    .people_here()
                    .into_iter()
                    .map(|index| (Action::GiveTo(index), self.game.party[index].name.clone())),
            );
            wanted.push((Action::Back, "Never mind".to_owned()));
        } else if self.game.can_decline() {
            wanted.push((Action::Decline, "Ignore it".to_owned()));
        } else if self.game.card.is_none() {
            if self.can_open_items() {
                wanted.push((Action::Items, "Items".to_owned()));
            }
            if self.game.can_attack() {
                wanted.push((Action::Attack, "Attack".to_owned()));
            }
            if self.game.basement_stuck() {
                wanted.push((
                    Action::BasementStairs,
                    "Find the basement stairs".to_owned(),
                ));
            }
            for (place, option) in self.game.haunt_actions().into_iter().enumerate() {
                wanted.push((Action::Haunt(place), option.label));
            }
            if self.game.can_reveal_traitor(self.game.active) {
                wanted.push((Action::RevealTraitor, "Reveal yourself".to_owned()));
            }
            for index in self.game.exchange_partners() {
                let name = &self.game.party[index].name;
                wanted.push((Action::Exchange(index), format!("Trade tokens with {name}")));
            }
            if self.game.idle() {
                for (victim, id, name) in self.game.freeable_here() {
                    if self.game.can_free() {
                        let who = &self.game.party[victim].name;
                        wanted.push((Action::Help(victim, id), format!("Free {who} of {name}")));
                    }
                }
                for (place, there) in self.game.links_here() {
                    let name = self.game.links[place].name();
                    let to = self.game.room_name(there.0, there.1);
                    wanted.push((Action::Link(place), format!("Take the {name} to {to}")));
                }
                if self.game.can_pick_up() {
                    for (place, item) in self.game.pile_here().iter().enumerate() {
                        wanted.push((Action::Take(place), format!("Take the {}", item.name)));
                    }
                }
            }
        }
        if self.game.haunt.is_some()
            && self.game.attacking.is_none()
            && self.giving.is_none()
            && !self.game.tokens_held(self.game.active).is_empty()
        {
            wanted.push((Action::Tokens, "Look at your tokens".to_owned()));
        }
        wanted
            .into_iter()
            .enumerate()
            .map(|(i, (action, label))| {
                let width = button_width(&label, WIDTH);
                let min = vec2(
                    above.max.x - width,
                    above.max.y + 6.0 + (used + i) as f32 * ROW,
                );
                (action, label, layout::rect(min, vec2(width, ROW - 4.0)))
            })
            .collect()
    }

    /// Does what a button asks.
    pub(super) fn do_action(&mut self, action: Action) {
        match action {
            Action::Items => self.open_items(None),
            Action::Attack => self.send(Command::BeginAttack),
            Action::Decline if self.card_waits_for().is_some() => {}
            Action::Decline => self.send(Command::DeclineCard),
            Action::BasementStairs => self.send(Command::PlaceBasementStairs),
            Action::RevealTraitor => self.send(Command::RevealTraitor),
            Action::Exchange(with) => self.send(Command::ExchangeTokens { with }),
            Action::Help(victim, condition) => {
                self.send(Command::FreeOther { victim, condition });
            }
            Action::Link(place) => self.send(Command::TakeLink { place }),
            Action::Take(place) => self.send(Command::PickUp { place }),
            Action::Choose(place) => self.send(Command::AttackChoose { place }),
            Action::GiveTo(to) => {
                if let Some(serial) = self.giving.take() {
                    self.send(Command::GiveItem { serial, to });
                }
            }
            Action::Back => self.giving = None,
            Action::Haunt(place) => {
                if let Some(option) = self.game.haunt_actions().get(place) {
                    let id = option.id.clone();
                    self.send(Command::HauntAction { id });
                }
            }
            Action::Tokens => self.look_at_tokens(),
            Action::Force(attacker, total) => {
                let left = protocol::UNFORCED;
                let totals = if attacker {
                    vec![total, left]
                } else {
                    vec![left, total]
                };
                self.send(Command::Cheat(protocol::Cheat::RollAs { totals }));
            }
        }
        self.apply_events();
    }

    /// Whether the cursor is on one of the action buttons, and which.
    pub(super) fn action_at(&self, cursor: Vec2, viewport: Vec2) -> Option<Action> {
        let at = cursor / crate::ui::ui_scale(viewport);
        self.action_buttons(viewport)
            .into_iter()
            .find(|(_, _, rect)| crate::ui::contains(*rect, at))
            .map(|(action, ..)| action)
    }
}
