//! Reading a room again: its printed text, the cards drawn in it, and each of those
//! cards. Nothing here changes the game.

use ::rules::game::{CardPlace, CardRecord, Origin};
use cards::{Face, Resolution};
use data::CardKind;
use glam::Vec2;

use super::Map;
use crate::card_view::{CardContext, CardLayout, Control};
use crate::gfx::{Color, DrawList, SpriteTable};
use crate::layout::Layout;
use crate::map_view::Screen;
use crate::room_card_view::{CardLine, RoomControl, RoomInfo, RoomLayout};
use crate::ui::{theme, ui_scale};

/// What is open to be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Reading {
    /// The room's id.
    pub room: String,
    /// The card from it that is open, as a place in `Game::history`.
    pub card: Option<usize>,
    /// The first of the room's cards shown.
    pub scroll: usize,
}

impl Map {
    /// Opens the room with this id to be read.
    pub(crate) fn read_room(&mut self, room: String) {
        // A panel is drawn over everything, and would hide it.
        self.pinned = None;
        self.peek = None;
        self.reading = Some(Reading {
            room,
            card: None,
            scroll: 0,
        });
    }

    /// Opens the placed room under the pointer, if the map is free to be looked over.
    pub(super) fn read_room_at_cursor(&mut self, viewport: Vec2) {
        if self.game.card.is_some() || self.game.reveal.is_some() {
            return;
        }
        let Some(at) = self.pointer_on_map(viewport) else {
            return;
        };
        let world = self.camera().screen_to_world(at, viewport);
        let Some((area, pos)) = Layout::new(&self.game.house).pick(world) else {
            return;
        };
        let room = self.game.room_name(area, pos);
        if !room.is_empty() {
            self.read_room(room);
        }
    }

    /// Opens a room that had nothing to draw, once no card is in the way. One whose own
    /// card is up has been read already.
    pub(super) fn say_nothing_drawn(&mut self) {
        let Some(room) = &self.unread else {
            return;
        };
        match &self.game.card {
            None => {
                if let Some(room) = self.unread.take() {
                    self.read_room(room);
                }
            }
            Some(card) => {
                if let Origin::Fixture { at, .. } = card.origin
                    && self.game.room_name(at.0, at.1) == *room
                {
                    self.unread = None;
                }
            }
        }
    }

    /// From a card to its room, and from a room to the map.
    pub(super) fn stop_reading_one_step(&mut self) {
        match &mut self.reading {
            Some(reading) if reading.card.is_some() => reading.card = None,
            _ => self.reading = None,
        }
    }

    pub(super) fn room_data(&self, id: &str) -> Option<&data::Room> {
        self.game.data.rooms.iter().find(|room| room.id == id)
    }

    pub(super) fn character_name(&self, member: usize) -> &str {
        self.looks
            .get(member)
            .map_or("Someone", |look| look.character.name.as_str())
    }

    /// Where the thing on a card is, in words.
    fn whereabouts(&self, card: &str) -> String {
        match self.game.card_place(card) {
            CardPlace::Held(member) => format!("held by {}", self.character_name(member)),
            CardPlace::Carried(monster) => format!("carried by monster {monster}"),
            CardPlace::Floor(area, pos) => {
                let id = self.game.room_name(area, pos);
                let name = self.room_data(&id).map_or("a room", |room| &room.name);
                format!("on the floor of the {name}")
            }
            CardPlace::Discarded => "discarded".to_owned(),
            CardPlace::InDeck => "back in the deck".to_owned(),
            CardPlace::Gone => "out of play".to_owned(),
        }
    }

    fn card_line(&self, place: usize, record: &CardRecord) -> CardLine {
        let name = self
            .game
            .data
            .card(&record.card)
            .map_or_else(|| record.card.clone(), |card| Face::drawn(card).name);
        let drawer = self.character_name(record.drawer);
        let (kind, lines) = match record.kind {
            CardKind::Event => ("Event", vec![format!("Drawn by {drawer}")]),
            kind => (
                if kind == CardKind::Item {
                    "Item"
                } else {
                    "Omen"
                },
                vec![
                    format!("Found by {drawer}"),
                    format!("Now: {}", self.whereabouts(&record.card)),
                ],
            ),
        };
        CardLine {
            place,
            picture: self.item_pictures.get(&record.card).copied(),
            title: format!("{name} ({kind})"),
            lines,
        }
    }

    /// The layout of the room being read, when it is the room and not one of its cards.
    pub(crate) fn room_layout(&self, table: &SpriteTable, viewport: Vec2) -> Option<RoomLayout> {
        let reading = self.reading.as_ref().filter(|r| r.card.is_none())?;
        let room = self.room_data(&reading.room)?;
        let info = RoomInfo {
            banner: None,
            name: room.name.clone(),
            text: room.text.clone(),
            details: Vec::new(),
            cards: self
                .game
                .cards_from(&reading.room)
                .map(|(place, record)| self.card_line(place, record))
                .collect(),
        };
        Some(RoomLayout::new(
            &info,
            reading.scroll,
            table,
            self.font,
            viewport,
        ))
    }

    /// The room that is on top of the room stack, when the open card showed it, to go
    /// beside the card: what is printed on it and what is known of it.
    pub(crate) fn peeked_room_layout(
        &self,
        resolution: &Resolution,
        table: &SpriteTable,
        viewport: Vec2,
    ) -> Option<RoomLayout> {
        let room = self.room_data(resolution.peeked_rooms().first()?)?;
        let areas: Vec<&str> = room.areas.iter().map(|area| area.title()).collect();
        let draws = match room.card {
            Some(CardKind::Event) => "Draws an event card",
            Some(CardKind::Item) => "Draws an item card",
            Some(CardKind::Omen) => "Draws an omen card",
            None => "Draws no card",
        };
        let info = RoomInfo {
            banner: Some("Top of the room stack".to_owned()),
            name: room.name.clone(),
            text: room.text.clone(),
            details: vec![
                format!("Goes on: {}", areas.join(", ")),
                draws.to_owned(),
                format!("Doors: {}", room.doors.len()),
            ],
            cards: Vec::new(),
        };
        let layout = RoomLayout::new(&info, 0, table, self.font, viewport);
        Some(layout.without_buttons())
    }

    /// The layout of the card being read again, with the color of whoever drew it.
    pub(crate) fn review_layout(
        &self,
        table: &SpriteTable,
        viewport: Vec2,
    ) -> Option<(CardLayout, Color)> {
        let record = self.game.history.get(self.reading.as_ref()?.card?)?;
        let resolution = record.resolution.as_ref();
        let roller = resolution
            .and_then(|resolution| resolution.rolled())
            .map(|rolled| self.character_name(rolled.member));
        let context = CardContext {
            font: self.font,
            member: None,
            roller,
            names: self
                .looks
                .iter()
                .map(|look| look.character.name.as_str())
                .collect(),
            picture: self.item_pictures.get(&record.card).copied(),
            split: 0,
            settled: true,
            dice: Vec::new(),
            review: true,
            waiting: None,
            cheats: false,
        };
        let layout = match resolution {
            Some(resolution) => {
                let layout = CardLayout::new(resolution, &context, table, viewport);
                match self.peeked_room_layout(resolution, table, viewport) {
                    Some(room) => layout.with_room(room, viewport),
                    None => layout,
                }
            }
            None => {
                let face = Face::drawn(self.game.data.card(&record.card)?);
                CardLayout::of_face(&face, &context, table, viewport)
            }
        };
        let edge = self
            .looks
            .get(record.drawer)
            .map_or(theme::EDGE, |look| look.color);
        Some((layout, edge))
    }

    /// A click while reading: on one of the buttons or cards, or off it all to close it.
    pub(super) fn click_reading(&mut self, table: &SpriteTable, cursor: Vec2, viewport: Vec2) {
        let at = cursor / ui_scale(viewport);
        if let Some((layout, _)) = self.review_layout(table, viewport) {
            match layout.control_at(at) {
                Some(Control::Back) => self.stop_reading_one_step(),
                None if !layout.covers(at) => self.reading = None,
                _ => {}
            }
            return;
        }
        if self.press_scrollbar(table, cursor, viewport) {
            return;
        }
        let layout = self.room_layout(table, viewport);
        let control = layout.as_ref().and_then(|layout| layout.control_at(at));
        let off = layout.is_none_or(|layout| !layout.covers(at));
        let Some(reading) = &mut self.reading else {
            return;
        };
        match control {
            Some(RoomControl::Card(place)) => reading.card = Some(place),
            Some(RoomControl::Close) => self.reading = None,
            None if off => self.reading = None,
            None => {}
        }
    }

    /// Draws what is being read.
    pub(crate) fn draw_reading(&self, ui: &mut DrawList, screen: &Screen) {
        let pointer = self.cursor.map(|at| at / ui_scale(screen.viewport()));
        if let Some((layout, edge)) = self.review_layout(ui.table(), screen.viewport()) {
            layout.draw(ui, self.font, edge, pointer);
        } else if let Some(layout) = self.room_layout(ui.table(), screen.viewport()) {
            layout.draw(ui, self.font, pointer);
        }
    }
}
