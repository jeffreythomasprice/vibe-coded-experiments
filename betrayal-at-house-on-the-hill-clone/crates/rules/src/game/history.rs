//! Every card that has been drawn and the room it came from, so that it can be read again,
//! and where the things on those cards have got to since.

use cards::Resolution;
use data::{Area, CardKind};
use house::Pos;

use super::Game;

/// A card that was drawn.
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct CardRecord {
    /// The card's id.
    pub card: String,
    pub kind: CardKind,
    /// The id of the room it was drawn in. Not its place, which a room can be moved from.
    pub room: String,
    /// Who drew it, as a place in the party.
    pub drawer: usize,
    /// What came of it, once it was put away. None while it is open, and for a card that
    /// there was nobody to affect.
    pub resolution: Option<Resolution>,
}

/// Where a card is now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardPlace {
    /// Held by the explorer at this place in the party.
    Held(usize),
    /// Carried by the monster with this token.
    Carried(u32),
    /// Lying in a room.
    Floor(Area, Pos),
    Discarded,
    InDeck,
    /// Out of the game, or not yet put anywhere.
    Gone,
}

impl Game {
    /// The cards drawn in the room with this id, in the order they were drawn, each with its
    /// place in [`Game::history`].
    pub fn cards_from<'a>(
        &'a self,
        room: &'a str,
    ) -> impl Iterator<Item = (usize, &'a CardRecord)> + 'a {
        self.history
            .iter()
            .enumerate()
            .filter(move |(_, record)| record.room == room)
    }

    /// Where the card with this id is now.
    pub fn card_place(&self, card: &str) -> CardPlace {
        let holder = self
            .party
            .iter()
            .position(|member| member.inventory.holds(card));
        if let Some(holder) = holder {
            return CardPlace::Held(holder);
        }
        let carrier = self
            .monsters
            .iter()
            .find(|each| each.carried.iter().any(|item| item.id == card));
        if let Some(carrier) = carrier {
            return CardPlace::Carried(carrier.monster.token);
        }
        let floor = self.house.boards().iter().find_map(|board| {
            let area = board.area();
            board.rooms().map(|(pos, _)| (area, pos)).find(|at| {
                let mut lying = self
                    .floors
                    .pile(at)
                    .iter()
                    .chain(self.floors.companions(at));
                lying.any(|item| item.id == card)
            })
        });
        if let Some((area, pos)) = floor {
            CardPlace::Floor(area, pos)
        } else if self.decks.is_discarded(card) {
            CardPlace::Discarded
        } else if self.decks.is_undrawn(card) {
            CardPlace::InDeck
        } else {
            CardPlace::Gone
        }
    }

    /// Notes that `member` has drawn a card, in `room` or else where they are.
    pub(super) fn record_draw(
        &mut self,
        card: &str,
        kind: CardKind,
        member: usize,
        room: Option<String>,
    ) {
        let room = room.unwrap_or_else(|| {
            self.room_of(member)
                .map(|(area, pos)| self.room_name(area, pos))
                .unwrap_or_default()
        });
        self.log_draw(member, card, kind, &room);
        self.history.push(CardRecord {
            card: card.to_owned(),
            kind,
            room,
            drawer: member,
            resolution: None,
        });
    }

    /// Keeps what came of the card with this id, as it is put away.
    pub(super) fn record_outcome(&mut self, card: &str, resolution: Resolution) {
        let record = self
            .history
            .iter_mut()
            .rev()
            .find(|record| record.card == card);
        if let Some(record) = record {
            record.resolution = Some(resolution);
        }
    }
}
