//! The omen tracker: what the top of the screen says about the omens drawn and what the
//! haunt roll has to reach, and what is said about it when it is pointed at.

use ::rules::game::OmenTracker;
use ::rules::haunt::MAX_TOTAL;
use camera::Rect;
use glam::Vec2;

use super::Map;
use crate::ui;

/// What a roll has to total, in words.
fn needs(target: u32) -> String {
    if target > MAX_TOTAL {
        "no roll can hold off the haunt".to_owned()
    } else if target == 0 {
        "any roll holds off the haunt".to_owned()
    } else {
        format!("{target}+ holds off the haunt")
    }
}

impl Map {
    /// The line under the deck counts: how many omens are out and what the haunt roll has
    /// to reach.
    pub(crate) fn omen_line(&self) -> String {
        let tracker = self.game.omen_tracker();
        let drawn = tracker.drawn;
        if tracker.haunted {
            return format!("Omens: {drawn}  The haunt has begun");
        }
        match tracker.due {
            Some(due) => format!("Omens: {drawn}  Haunt roll this turn: {}", needs(due)),
            None => format!(
                "Omens: {drawn} ({} left)  Next roll: {}",
                tracker.left,
                needs(tracker.next)
            ),
        }
    }

    /// What is said of the tracker when the pointer, in UI units, is on its line.
    pub(super) fn omen_tip(&self, at: Vec2, line: Rect) -> Option<(Vec<String>, Rect)> {
        ui::contains(line, at).then(|| (self.omen_lines(&self.game.omen_tracker()), line))
    }

    fn omen_lines(&self, tracker: &OmenTracker) -> Vec<String> {
        let all = self
            .game
            .data
            .cards
            .iter()
            .filter(|card| matches!(card, data::Card::Omen { .. }))
            .count();
        let mut text = vec![format!("Omens drawn: {} of {all}", tracker.drawn)];
        for (card, drawer, room) in &tracker.found {
            let name = self
                .game
                .data
                .card(card)
                .map_or(card.as_str(), |card| card.name());
            let place = self.room_data(room).map_or("a room", |room| &room.name);
            text.push(format!(
                "{name}: {}, in the {place}",
                self.character_name(*drawer)
            ));
        }
        text.push(format!(
            "A turn that draws an omen ends with a haunt roll of {} dice (0, 1 or 2 each); less than the omens drawn starts the haunt.",
            ::rules::haunt::HAUNT_DICE
        ));
        text.push(if tracker.haunted {
            "The haunt has begun, so there are no more haunt rolls.".to_owned()
        } else {
            match tracker.due {
                Some(due) => format!("This turn's roll: {}.", needs(due)),
                None => format!("The next omen's roll: {}.", needs(tracker.next)),
            }
        });
        text
    }
}
