//! What is said about whatever the pointer is over: a button or marker, a figure, or
//! something standing on a floor.

use ::rules::game::{Lasting, Link, MonsterToken, Object};
use camera::Rect;
use cards::{condition_rules, fixture_details};
use data::{Area, Fixture, Stat};
use glam::{Vec2, vec2};
use house::Pos;

use super::{Map, Spot};
use crate::gfx::{SpriteTable, TILE};
use crate::layout::Layout;
use crate::ui::{self, ui_scale};

/// The middle part of a figure's tile that the figure fills.
const FIGURE_SIDE: f32 = 0.15;

fn fixture_lines(fixture: &Lasting<Fixture>) -> Vec<String> {
    let mut text = vec![fixture.name.clone()];
    text.extend(fixture_details(&fixture.rule));
    text
}

fn listed<'a>(what: &str, names: impl Iterator<Item = &'a str>) -> Option<String> {
    let names: Vec<&str> = names.collect();
    (!names.is_empty()).then(|| format!("{what}: {}", names.join(", ")))
}

impl Map {
    /// What to say about what the pointer is over, and where that is, in UI units.
    pub(crate) fn tip_at(
        &self,
        table: &SpriteTable,
        viewport: Vec2,
    ) -> Option<(Vec<String>, Rect)> {
        if self.reading.is_some() {
            return None;
        }
        let at = self.cursor? / ui_scale(viewport);
        if let Some(tip) = self.button_tip(viewport, at) {
            return Some(tip);
        }
        // The bar at the top is over the map, so it is asked before the map is.
        let line = self.status_layout(table, viewport).omen_rect;
        if self.card_layout(table, viewport).is_none()
            && let Some(tip) = self.omen_tip(at, line)
        {
            return Some(tip);
        }
        // Not through a bar, a panel or a card that is over the map.
        self.pointer_on_map(viewport)?;
        let over = |rect: Rect| ui::contains(rect, at);
        let marker = self.wall_markers(viewport);
        if let Some(marker) = marker.into_iter().find(|marker| over(marker.rect)) {
            let mut text = match (marker.token, marker.fixture) {
                (Some(id), _) => self.token_lines(marker.at, id, marker.count),
                (None, Some(fixture)) => {
                    let mut text = fixture_lines(fixture);
                    text.extend(self.used_line(marker.at, fixture.id));
                    text
                }
                (None, None) => return None,
            };
            text.extend(self.travel_lines(marker.at));
            return Some((text, marker.rect));
        }
        if let Some(tip) = self.figure_tip(viewport, at) {
            return Some(tip);
        }
        let stood = self.stood(viewport);
        let found = stood.into_iter().find(|each| over(each.rect))?;
        let mut text = match &found.standing.object {
            Object::Token(id) => self.token_lines(found.at, id, found.standing.count),
            Object::Pile => self.pile_lines(found.at),
        };
        text.extend(self.travel_lines(found.at));
        Some((text, found.rect))
    }

    /// The button of something that can be used in the room.
    fn button_tip(&self, viewport: Vec2, at: Vec2) -> Option<(Vec<String>, Rect)> {
        let buttons = self.fixture_buttons(viewport).into_iter();
        let (id, _, rect) = buttons
            .into_iter()
            .find(|(_, _, rect)| ui::contains(*rect, at))?;
        let here = self
            .game
            .fixtures
            .get(&self.game.room_of(self.game.active)?)?;
        let fixture = here.iter().find(|fixture| fixture.id == id)?;
        Some((fixture_lines(fixture), rect))
    }

    /// The figure or monster's marker under the pointer, the nearest if they overlap.
    fn figure_tip(&self, viewport: Vec2, at: Vec2) -> Option<(Vec<String>, Rect)> {
        let layout = Layout::new(&self.game.house);
        let around = |spot: &Spot| Rect {
            min: self.world_to_ui(spot.at + vec2(TILE * FIGURE_SIDE, 0.0), viewport),
            max: self.world_to_ui(spot.at + vec2(TILE * (1.0 - FIGURE_SIDE), TILE), viewport),
        };
        enum Who<'a> {
            Explorer(usize),
            Monster(&'a MonsterToken),
            Token((Area, Pos), &'a str),
        }
        let mut found: Vec<(u32, Who<'_>, Rect)> = Vec::new();
        for (index, member) in self.game.party.iter().enumerate() {
            let hidden = self.hidden_now(index);
            if let Some(spot) = Spot::of(&layout, &member.mob).filter(|_| !member.dead && !hidden) {
                found.push((spot.near.row, Who::Explorer(index), around(&spot)));
            }
        }
        for figure in &self.game.figures {
            if let Some(spot) = Spot::of(&layout, &figure.mob) {
                let who = Who::Token(figure.at, &figure.token);
                found.push((spot.near.row, who, around(&spot)));
            }
        }
        for tag in self.monster_tags(viewport) {
            let (row, rect) = match &tag.spot {
                Some(spot) => (spot.near.row, around(spot)),
                None => (0, ui::layout::rect(tag.at - tag.size / 2.0, tag.size)),
            };
            found.push((row, Who::Monster(tag.monster), rect));
        }
        let (_, who, rect) = found
            .into_iter()
            .filter(|(_, _, rect)| ui::contains(*rect, at))
            .max_by_key(|&(row, ..)| row)?;
        let (room, mut text) = match who {
            Who::Explorer(index) => (self.game.room_of(index)?, self.explorer_lines(index)),
            Who::Monster(monster) => (monster.at, self.monster_lines(monster)),
            Who::Token(room, id) => (room, self.token_lines(room, id, 1)),
        };
        text.extend(self.travel_lines(room));
        Some((text, rect))
    }

    fn used_line(&self, at: (Area, Pos), fixture: u32) -> Option<String> {
        let here = self.game.room_of(self.game.active) == Some(at);
        (here && self.game.used_this_turn(fixture)).then(|| "Used this turn.".to_owned())
    }

    fn token_lines(&self, at: (Area, Pos), id: &str, count: usize) -> Vec<String> {
        let Some(token) = self.game.data.token(id) else {
            return vec![id.to_owned()];
        };
        let mut text = vec![match count {
            0 | 1 => token.name.clone(),
            _ => format!("{} (x{count})", token.name),
        }];
        text.extend(token.text.clone());
        if let Some(fixture) = self.token_fixture(at, id) {
            text.extend(fixture_details(&fixture.rule));
            text.extend(self.used_line(at, fixture.id));
        }
        let ends = self
            .game
            .links
            .iter()
            .filter(|link| Link::token(link.kind) == id)
            .filter_map(|link| link.other(at));
        for (area, pos) in ends {
            let board = self.game.house.board(area);
            if let Some(room) = board.and_then(|board| board.room(pos)) {
                text.push(format!("Leads to the {}.", room.tile.name));
            }
        }
        text
    }

    fn pile_lines(&self, at: (Area, Pos)) -> Vec<String> {
        let mut text = vec!["Items on the floor".to_owned()];
        let pile = self.game.pile_at(at.0, at.1);
        text.extend(pile.iter().map(|item| item.name.clone()));
        text
    }

    fn explorer_lines(&self, index: usize) -> Vec<String> {
        let Some(member) = self.game.party.get(index) else {
            return Vec::new();
        };
        let mut text = vec![member.name.clone()];
        match self.side_label(index) {
            Some("Traitor") => text.push("The traitor".to_owned()),
            Some(_) => text.push("A hero".to_owned()),
            None => {}
        }
        let stats = Stat::ALL.map(|stat| {
            let value = member.stats.get(stat).value().unwrap_or(0);
            format!("{} {value}", stat.name())
        });
        text.extend(stats.chunks(2).map(|pair| pair.join(", ")));
        for condition in &member.conditions {
            text.push(format!(
                "{}: {}",
                condition.name,
                condition_rules(&condition.rule)
            ));
        }
        let items = member.inventory.items().iter();
        text.extend(listed("Holds", items.map(|item| item.name.as_str())));
        text
    }

    fn monster_lines(&self, monster: &MonsterToken) -> Vec<String> {
        let mut text = vec![format!(
            "{} (#{})",
            monster.kind.name, monster.monster.token
        )];
        if !monster.kind.stats.is_empty() {
            let stats: Vec<String> = monster
                .kind
                .stats
                .iter()
                .map(|(stat, value)| format!("{} {value}", stat.name()))
                .collect();
            text.push(stats.join(", "));
        }
        if let Some(hp) = monster.monster.hp {
            text.push(format!("Hit points: {hp}"));
        }
        if monster.monster.stunned {
            text.push("Stunned".to_owned());
        }
        if self.game.hears_music_box(monster.monster.token) {
            text.push("The Music Box may hold it: Sanity 4+ each turn".to_owned());
        }
        let carried = monster.carried.iter().map(|item| item.name.as_str());
        text.extend(listed("Carries", carried));
        let def = self.game.haunt_def().and_then(|def| {
            let id = monster.kind.def.as_ref()?;
            def.monsters.iter().find(|each| &each.id == id)
        });
        text.extend(
            def.map(|def| def.text.clone())
                .filter(|said| !said.is_empty()),
        );
        text
    }

    /// What it would cost to get to the room of the thing pointed at, when a click would
    /// take the active character there.
    fn travel_lines(&self, (area, pos): (Area, Pos)) -> Vec<String> {
        let free = self.game.card.is_none()
            && self.game.reveal.is_none()
            && self.game.asking().is_none()
            && !self.veiled();
        match self
            .game
            .move_cost(area, pos)
            .filter(|&cost| free && cost > 0)
        {
            Some(cost) => vec![
                format!("Distance: {cost}"),
                format!("Remaining speed: {}", self.game.moves_left),
            ],
            None => Vec::new(),
        }
    }
}
