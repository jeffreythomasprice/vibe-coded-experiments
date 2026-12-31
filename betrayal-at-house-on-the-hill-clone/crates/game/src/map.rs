//! The map screen's state and how input changes it. The rules of the game are in
//! `rules::game`, which `Map` holds and shows; drawing is in `map_view`.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use camera::{Camera, CameraController, Rect};
use cards::{Answer, Target};
use client::{Client, ClientError};
use data::{Area, Facing, GameData, Pose, TokenShown};
use glam::{Vec2, vec2};
use house::{HouseError, Location, Pos};
use mobs::{Mob, Motion};
use protocol::Command;

use crate::card_view::{CardContext, CardLayout, Control};
use crate::colors;
use crate::gfx::{Color, FontId, SpriteId, SpriteTable, TILE};
use crate::layout::Layout;
use crate::minimap::{MINIMAP_PAD, Minimap};
use crate::panel_view::PANEL_GAP;
use crate::room_view::RoomView;
use crate::ui::dice::{DiceRoll, FightDice};
use crate::ui::{self, ui_scale};

mod actions;
mod flow;
mod haunt;
mod info;
mod items;
mod log;
mod omens;
mod options;
mod reading;
mod reveal;
mod scrolling;
mod tips;
mod tokens;

pub(crate) use info::InfoDialog;
pub(crate) use items::ItemsDialog;
pub(crate) use log::LogDialog;
pub(crate) use options::OptionsMenu;
pub(crate) use reading::Reading;

/// How far, in device pixels, the pointer may stray for a press of the right button to
/// still be a click and not a drag.
const CLICK_SLOP: f32 = 4.0;

/// How much one press of a zoom key, or one notch of the wheel, zooms.
/// How fast the view glides to someone, in world pixels a second: three times as fast
/// as anyone walks.
const GLIDE_SPEED: f32 = 3.0 * mobs::SPEED * TILE;

/// Seconds a finished game is left to be seen, so that its last move is, before the end
/// screen comes over it.
const END_WAIT: f32 = 1.5;
const KEY_ZOOM: f32 = 1.25;
const WHEEL_ZOOM: f32 = 1.15;
/// The End turn button, in UI units.
const END_TURN_SIZE: Vec2 = vec2(80.0, 18.0);

/// The keys the map responds to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Key {
    Left,
    Right,
    Up,
    Down,
    ZoomIn,
    ZoomOut,
    TurnLeft,
    TurnRight,
    EndTurn,
    /// Closes whatever is on top, or opens the options menu if nothing is.
    Cancel,
    /// Held by an unseen player to see themselves.
    Peek,
}

impl Key {
    /// Which way a held key pans.
    fn direction(self) -> Vec2 {
        match self {
            Self::Left => vec2(-1.0, 0.0),
            Self::Right => vec2(1.0, 0.0),
            Self::Up => vec2(0.0, -1.0),
            Self::Down => vec2(0.0, 1.0),
            _ => Vec2::ZERO,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum MapError {
    #[error(transparent)]
    Client(#[from] ClientError),
    #[error("character {0} is not in the data")]
    UnknownCharacter(String),
}

/// The character being played.
pub(crate) struct PlayerCharacter {
    pub(crate) name: String,
    pub(crate) portrait: SpriteId,
    frames: Vec<(Pose, SpriteId)>,
}

impl PlayerCharacter {
    fn new(character: &data::Character, table: &mut SpriteTable) -> Self {
        Self::of(&character.id, character.name.clone(), table)
    }

    /// The figure drawn under `id`, which may be a character or a monster.
    fn of(id: &str, name: String, table: &mut SpriteTable) -> Self {
        let frames = Facing::ALL
            .into_iter()
            .flat_map(Pose::facing)
            .map(|pose| {
                let name = format!("mobs/{}", pose.sprite_name(id));
                (pose, table.resolve(&name))
            })
            .collect();
        Self {
            name,
            portrait: table.resolve(&format!("portraits/{id}")),
            frames,
        }
    }

    /// The sprite of this pose.
    pub(crate) fn frame(&self, pose: Pose) -> Option<SpriteId> {
        let found = self.frames.iter().find(|(p, _)| *p == pose);
        found.map(|&(_, sprite)| sprite)
    }
}

/// How one of those playing looks: the other half of an explorer of the rules, at the
/// same place in the lists.
pub(crate) struct Look {
    pub(crate) character: PlayerCharacter,
    /// Their outline, their mark on the minimap and the edge of their portrait.
    pub(crate) color: Color,
}

/// Where a member shows in the world.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Spot {
    /// The top left of their sprite.
    pub(crate) at: Vec2,
    /// The cell they are leaving and the one they are stepping to; the same when still.
    pub(crate) from: Location,
    pub(crate) to: Location,
    /// Whichever of those is on the nearer row.
    pub(crate) near: Location,
}

impl Spot {
    pub(crate) fn of(layout: &Layout, mob: &Mob) -> Option<Self> {
        let (from, to, progress) = match mob.motion() {
            Motion::At(at) => (at, at, 0.0),
            Motion::Moving { from, to, progress } => (from, to, progress),
        };
        let place = |at: Location| {
            let column = layout.column(at.area)?;
            Some(column.origin(at.pos) + vec2(at.col as f32, at.row as f32) * TILE)
        };
        let (start, end) = place(from).zip(place(to))?;
        Some(Self {
            at: start.lerp(end, progress),
            from,
            to,
            near: if end.y > start.y { to } else { from },
        })
    }

    pub(crate) fn center(self) -> Vec2 {
        self.at + Vec2::splat(TILE / 2.0)
    }
}

pub(crate) struct Map {
    /// The line to the server, and the copy of the game it has sent. Changes go through it
    /// as commands.
    pub(crate) game: Client,
    /// The server, for a test to arrange what no player could.
    #[cfg(test)]
    pub(crate) host: Option<server::LocalHost>,
    /// How each of `game.party` looks, in the same order.
    pub(crate) looks: Vec<Look>,
    pub(crate) font: FontId,
    /// The boards over a blocked door.
    pub(crate) boards: SpriteId,
    /// The death end of a stat track.
    pub(crate) skull: SpriteId,
    /// Over the portrait of a hero who got out of the house.
    pub(crate) escaped: SpriteId,
    /// Points at the present value on a stat track.
    pub(crate) arrow: SpriteId,
    /// The picture of each item card, by its id.
    pub(crate) item_pictures: HashMap<String, SpriteId>,
    pub(crate) views: BTreeMap<(Area, Pos), RoomView>,
    /// In device pixels, when the pointer is over the page.
    pub(crate) cursor: Option<Vec2>,
    /// Something to tell the player for a while, and the seconds it has left.
    notice: Option<(String, f32)>,
    camera: CameraController,
    fitted: bool,
    held: HashSet<Key>,
    /// Where the pointer was last, while dragging the map.
    drag: Option<Vec2>,
    /// Where the right button went down, while it may still be a click.
    pressed_at: Option<Vec2>,
    /// The room, or card from it, that is being read.
    pub(crate) reading: Option<Reading>,
    /// The active character's items, being looked over.
    pub(crate) items: Option<ItemsDialog>,
    /// The event log, being read.
    pub(crate) log_dialog: Option<LogDialog>,
    /// The options menu, which Esc opens.
    pub(crate) options: Option<OptionsMenu>,
    /// The info about the house, the haunt and the party.
    pub(crate) info: Option<InfoDialog>,
    /// The player has chosen to leave for the title; the scene takes it.
    leave_requested: bool,
    /// A room found with nothing to draw, to be said once no card is in the way.
    unread: Option<String>,
    /// The left button went down on the minimap and is still held.
    scrubbing: bool,
    /// A scrollbar's thumb being dragged.
    scroll_drag: Option<scrolling::ScrollDrag>,
    /// What is left of the wheel's notches, which the list scrolls by whole items.
    wheel_rest: f32,
    pub(crate) dice: Option<DiceRoll>,
    /// The dice an attack on the open card's explorer rolled, until theirs are thrown.
    pub(crate) attack_dice: Option<Vec<u8>>,
    /// The dice of the fight just rolled, for a while.
    pub(crate) fight: Option<FightDice>,
    /// The first stat's share of damage being split on the open card.
    pub(crate) split: u32,
    /// The pick the player has said they are ready to make: the open card is read first,
    /// and its button starts the pick on the map.
    pick_ready: Option<Target>,
    /// The view should move to the active character, who just became so.
    pan_to_active: bool,
    /// Whose stats are held open by a click, as a place in `party`.
    pub(crate) pinned: Option<usize>,
    /// Whose stats show because the pointer is on their portrait or panel.
    peek: Option<usize>,
    /// Someone who was moved, whom the view should glide to once no card is open.
    look: Option<usize>,
    /// The item (by serial) that is being given, while the player picks whom to.
    pub(crate) giving: Option<u32>,
    /// What is to be read before the game goes on, the one showing first.
    pub(crate) sheets: VecDeque<crate::sheet_view::Sheet>,
    /// The secret question whose player has said the screen is theirs.
    passed: Option<(usize, String)>,
    /// The figures of the monsters and of the Evil Twins, by what they are drawn as.
    pub(crate) monster_looks: HashMap<String, PlayerCharacter>,
    /// The monster the view last went to.
    watched_monster: Option<u32>,
    /// The view as it was before an unseen explorer's turn, to go back to.
    view_before_unseen: Option<CameraController>,
    /// Seconds the finished game has been left to be looked at, before the end screen.
    end_wait: f32,
    /// The end screen has been put up.
    ended: bool,
}

impl Map {
    /// `chosen` are those playing, as places in `data.characters`, in the order they sit,
    /// and `game` is the line to the server that has them playing.
    pub fn new(
        data: &GameData,
        table: &mut SpriteTable,
        font: FontId,
        chosen: &[usize],
        game: Client,
    ) -> Result<Self, MapError> {
        let shades = colors::party_colors(data, chosen);
        let colored: HashMap<&str, Color> = chosen
            .iter()
            .zip(shades)
            .filter_map(|(&index, color)| Some((data.characters.get(index)?.id.as_str(), color)))
            .collect();
        let looks = game
            .party
            .iter()
            .map(|explorer| {
                let character = data
                    .characters
                    .iter()
                    .find(|character| character.id == explorer.id)
                    .ok_or_else(|| MapError::UnknownCharacter(explorer.id.clone()))?;
                Ok(Look {
                    character: PlayerCharacter::new(character, table),
                    color: colored
                        .get(explorer.id.as_str())
                        .copied()
                        .unwrap_or_default(),
                })
            })
            .collect::<Result<Vec<_>, MapError>>()?;

        let camera = CameraController::new(Layout::new(&game.house).content());
        // The Girl waiting to be taken in is pictured by her card.
        let girl = ("girl_token".to_owned(), table.resolve("icons/girl"));
        let mut map = Self {
            game,
            #[cfg(test)]
            host: None,
            looks,
            font,
            boards: table.resolve("things/blocked_door"),
            skull: table.resolve("icons/skull"),
            escaped: table.resolve("icons/escaped"),
            arrow: table.resolve("icons/arrow"),
            item_pictures: data
                .all_icons()
                .into_iter()
                .map(|icon| {
                    let sprite = table.resolve(&format!("icons/{}", icon.id));
                    (icon.id, sprite)
                })
                .collect::<Vec<_>>()
                .into_iter()
                .chain([girl])
                .collect(),
            views: BTreeMap::new(),
            cursor: None,
            notice: None,
            camera,
            fitted: false,
            held: HashSet::new(),
            drag: None,
            pressed_at: None,
            reading: None,
            items: None,
            log_dialog: None,
            options: None,
            info: None,
            leave_requested: false,
            unread: None,
            scrubbing: false,
            scroll_drag: None,
            wheel_rest: 0.0,
            dice: None,
            attack_dice: None,
            fight: None,
            split: 0,
            pick_ready: None,
            pan_to_active: false,
            pinned: None,
            peek: None,
            look: None,
            giving: None,
            sheets: VecDeque::new(),
            passed: None,
            // Tokens that walk are drawn like monsters, and filed with them.
            monster_looks: data
                .every_token()
                .filter(|token| token.shown == TokenShown::Figure)
                .map(|token| {
                    let id = token.art_id();
                    let look = PlayerCharacter::of(&id, token.name.clone(), table);
                    (id, look)
                })
                .collect(),
            watched_monster: None,
            view_before_unseen: None,
            end_wait: 0.0,
            ended: false,
        };
        map.add_views(table);
        map.apply_events();
        Ok(map)
    }

    /// Looks up the sprites of any room placed since the last call.
    fn add_views(&mut self, table: &mut SpriteTable) {
        self.add_monster_looks(table);
        for board in self.game.house.boards() {
            for (pos, room) in board.rooms() {
                self.views
                    .entry((board.area(), pos))
                    .or_insert_with(|| RoomView::new(room.plan.clone(), table));
            }
        }
    }

    pub fn camera(&self) -> Camera {
        self.camera.camera()
    }

    /// Moves the camera and the party; `dt` is the seconds since the last call.
    pub fn update(&mut self, dt: f32, viewport: Vec2) {
        self.follow(&Layout::new(&self.game.house));
        if !self.fitted {
            self.camera.fit(viewport);
            self.fitted = true;
        }
        // The view stays put while a room is being read, even if the turn has passed.
        if self.reading.is_none() && std::mem::take(&mut self.pan_to_active) {
            // The new turn's view wins over wherever someone was moved to.
            self.look = None;
            self.glide_to_member(self.game.active);
        }
        let direction: Vec2 = self.held.iter().map(|key| key.direction()).sum();
        self.camera.pan(direction, dt, viewport);
        let before = Layout::new(&self.game.house);
        self.game.pump(dt);
        self.apply_events_in(Some((&before, viewport)));
        self.watch_monster();
        self.close_stale_items();
        self.age_notice(dt);
        if let Some(dice) = &mut self.dice {
            dice.update(dt);
        }
        if let Some(fight) = &mut self.fight {
            fight.update(dt);
            if fight.stale() && self.game.attacking.is_none() {
                self.fight = None;
            }
        }
        // Once the cards are put away, the view goes to whoever they moved.
        if self.game.card.is_none()
            && self.reading.is_none()
            && let Some(index) = self.look.take()
            && !self.unseen(index)
        {
            self.glide_to_member(index);
        }
        self.camera.update(dt, viewport);
    }

    /// Tells the camera where things are now.
    fn follow(&mut self, layout: &Layout) {
        self.camera.set_content(layout.content());
    }

    pub(crate) fn minimap(&self, viewport: Vec2) -> Minimap {
        Minimap::new(Layout::new(&self.game.house).content(), viewport)
    }

    /// Where the End turn button is, in UI units: under the minimap.
    pub(crate) fn end_turn_button(&self, viewport: Vec2) -> Rect {
        let panel = self.minimap(viewport).rect;
        let max_x = panel.max.x + MINIMAP_PAD;
        let min = vec2(max_x - END_TURN_SIZE.x, panel.max.y + MINIMAP_PAD + 6.0);
        Rect {
            min,
            max: min + END_TURN_SIZE,
        }
    }

    fn on_end_turn(&self, cursor: Vec2, viewport: Vec2) -> bool {
        let at = cursor / ui_scale(viewport);
        let button = self.end_turn_button(viewport);
        at.cmpge(button.min).all() && at.cmple(button.max).all()
    }

    /// The pointer, unless it is over the minimap, a portrait, a button or a panel rather
    /// than the map, or a card is in the way.
    pub(crate) fn pointer_on_map(&self, viewport: Vec2) -> Option<Vec2> {
        let minimap = self.minimap(viewport);
        let carded = self.game.card.is_some() && self.picking().is_none();
        self.cursor.filter(|&cursor| {
            !self.dialog_open()
                && !self.scrubbing
                && !carded
                && !minimap.contains(cursor)
                && !self.on_end_turn(cursor, viewport)
                && self.action_at(cursor, viewport).is_none()
                && !self.on_panel(cursor, viewport)
                && self.portrait_at(cursor, viewport).is_none()
        })
    }

    /// Whether a dialog or sheet is over the main screen, which then takes no hovering.
    pub(crate) fn dialog_open(&self) -> bool {
        self.reading.is_some()
            || self.items.is_some()
            || self.log_dialog.is_some()
            || self.options.is_some()
            || self.info.is_some()
            || self.sheet().is_some()
    }

    /// Whose stat panel is showing, as a place in `party`.
    pub(crate) fn shown_panel(&self) -> Option<usize> {
        if self.items.is_some()
            || self.log_dialog.is_some()
            || self.options.is_some()
            || self.info.is_some()
        {
            return None;
        }
        self.pinned.or(self.peek)
    }

    /// Whether the point, in device pixels, is on the panel or the gap above it.
    fn on_panel(&self, cursor: Vec2, viewport: Vec2) -> bool {
        let panel = self
            .shown_panel()
            .and_then(|index| self.stat_panel(index, viewport));
        panel.is_some_and(|panel| {
            let at = cursor / ui_scale(viewport);
            let mut rect = panel.rect;
            rect.min.y -= PANEL_GAP;
            ui::contains(rect, at)
        })
    }

    /// Whose portrait the pointer is over, as a place in `party`.
    pub(crate) fn hovered_portrait(&self, viewport: Vec2) -> Option<usize> {
        if self.dialog_open() {
            return None;
        }
        self.portrait_at(self.cursor?, viewport)
    }

    /// Whose portrait is at a point in device pixels, as a place in `party`.
    fn portrait_at(&self, cursor: Vec2, viewport: Vec2) -> Option<usize> {
        let at = cursor / ui_scale(viewport);
        let portraits = self.portraits(viewport);
        portraits
            .into_iter()
            .find(|&(_, min, size)| at.cmpge(min).all() && at.cmple(min + size).all())
            .map(|(index, ..)| index)
    }

    /// Sets the view gliding to the member at `index`, if it has anywhere to be seen.
    fn glide_to_member(&mut self, index: usize) {
        let layout = Layout::new(&self.game.house);
        let member = self.game.party.get(index);
        if let Some(spot) = member.and_then(|member| Spot::of(&layout, &member.mob)) {
            self.camera.glide_to(spot.center(), GLIDE_SPEED);
        }
    }

    /// Centers the view on the member at `index` in `party`.
    fn look_at(&mut self, index: usize, viewport: Vec2) {
        let layout = Layout::new(&self.game.house);
        let member = self.game.party.get(index);
        if let Some(spot) = member.and_then(|member| Spot::of(&layout, &member.mob)) {
            self.camera.center_on(spot.center(), viewport);
        }
    }

    pub fn cursor_moved(&mut self, to: Option<Vec2>, viewport: Vec2) {
        self.drag_scrollbar(to, viewport);
        if let (Some(from), Some(to)) = (self.drag, to) {
            self.camera.drag(to - from, viewport);
            self.drag = Some(to);
        }
        if self.scrubbing
            && let Some(to) = to
        {
            let world = self.minimap(viewport).world_at(to);
            self.camera.center_on(world, viewport);
        }
        self.cursor = to;
        if let (Some(from), Some(to)) = (self.pressed_at, to)
            && from.distance(to) > CLICK_SLOP
        {
            self.pressed_at = None;
        }
        if self.reading.is_some()
            || self.items.is_some()
            || self.log_dialog.is_some()
            || self.options.is_some()
            || self.info.is_some()
        {
            return;
        }
        match to.and_then(|to| self.portrait_at(to, viewport)) {
            Some(index) => self.peek = Some(index),
            // The panel stays while the pointer is on it.
            None => {
                if !to.is_some_and(|to| self.on_panel(to, viewport)) {
                    self.peek = None;
                }
            }
        }
    }

    /// The left button was released.
    pub fn release(&mut self) {
        self.scrubbing = false;
        self.scroll_drag = None;
    }

    /// The right button was pressed or released. Held and moved it drags the map; clicked
    /// on a room it opens it.
    pub fn set_dragging(&mut self, dragging: bool, viewport: Vec2) {
        self.drag = self.cursor.filter(|_| dragging);
        if dragging {
            self.pressed_at = self.cursor;
        } else if self.pressed_at.take().is_some() {
            self.read_room_at_cursor(viewport);
        }
    }

    /// Zooms about the pointer by `notches` of the wheel; positive is closer.
    pub fn wheel(&mut self, notches: f32, viewport: Vec2) {
        if self.scroll_by_wheel(notches) {
            return;
        }
        let anchor = self.pointer_on_map(viewport).unwrap_or(viewport / 2.0);
        self.camera
            .zoom_by(WHEEL_ZOOM.powf(notches), anchor, viewport);
    }

    /// `repeat` is set for the presses the system makes while a key is held.
    pub fn key(&mut self, key: Key, pressed: bool, repeat: bool, viewport: Vec2) {
        if !pressed {
            self.held.remove(&key);
            return;
        }
        // The menu and the dialogs, once open, take the keys that would act on the game
        // under them.
        if self.options.is_some() {
            if !repeat {
                self.options_key(key == Key::Cancel);
            }
            return;
        }
        if self.log_dialog.is_some() || self.info.is_some() {
            if !repeat && matches!(key, Key::EndTurn | Key::Cancel) {
                self.log_dialog = None;
                self.info = None;
            }
            return;
        }
        // A sheet takes the keys that would act on the game under it. A cover is not put
        // away by Space, which is too easily pressed again.
        if let Some(sheet) = self.sheet()
            && matches!(
                key,
                Key::EndTurn | Key::Cancel | Key::TurnLeft | Key::TurnRight
            )
        {
            let page = matches!(sheet, crate::sheet_view::Sheet::Page { .. });
            if key == Key::EndTurn && page && !repeat {
                self.turn_sheet(crate::sheet_view::SheetControl::Done);
            }
            return;
        }
        // Once it is over, the view can be moved and what is open put away, and no more.
        if self.game.finished() {
            match key {
                Key::ZoomIn => self.camera.zoom_by(KEY_ZOOM, viewport / 2.0, viewport),
                Key::ZoomOut => self
                    .camera
                    .zoom_by(KEY_ZOOM.recip(), viewport / 2.0, viewport),
                Key::Left | Key::Right | Key::Up | Key::Down => {
                    self.held.insert(key);
                }
                Key::EndTurn if !repeat && self.reading.is_some() => self.reading = None,
                Key::Cancel if !repeat && (self.reading.is_some() || self.game.card.is_some()) => {
                    self.cancel();
                }
                _ => {}
            }
            return;
        }
        match key {
            Key::ZoomIn => self.camera.zoom_by(KEY_ZOOM, viewport / 2.0, viewport),
            Key::ZoomOut => self
                .camera
                .zoom_by(KEY_ZOOM.recip(), viewport / 2.0, viewport),
            Key::TurnLeft if !repeat => self.turn_either(3, viewport),
            Key::TurnRight if !repeat => self.turn_either(1, viewport),
            Key::TurnLeft | Key::TurnRight => {}
            // Puts away what is being read, and does not end the turn under it.
            Key::EndTurn if !repeat && (self.reading.is_some() || self.items.is_some()) => {
                self.reading = None;
                self.items = None;
            }
            // The card has been read: on to what it asks for.
            Key::EndTurn if !repeat && self.pick_waits_to_start() => self.begin_pick(),
            Key::EndTurn if !repeat => self.end_turn(),
            Key::EndTurn => {}
            Key::Cancel if !repeat => {
                if !self.cancel() {
                    self.open_options();
                }
            }
            Key::Cancel => {}
            Key::Left | Key::Right | Key::Up | Key::Down | Key::Peek => {
                self.held.insert(key);
            }
        }
    }

    /// Ends the turn as soon as nothing is left to deal with.
    fn end_turn(&mut self) {
        self.send(Command::EndTurn);
        self.apply_events();
    }

    /// Closes what is on top: a pick being asked for, then a held panel, then a card
    /// that has been resolved. Returns whether there was anything to close; if not, Esc is
    /// for the options menu.
    fn cancel(&mut self) -> bool {
        if self.items.take().is_some() {
            return true;
        }
        if self.reading.is_some() {
            self.stop_reading_one_step();
            return true;
        }
        match self.game.targeting() {
            // A room that has been rolled to move has to move, and a fall has to land.
            Some(
                Target::Spot(_)
                | Target::AnyRoom
                | Target::Link { .. }
                | Target::OneOf(_)
                | Target::Explorer
                | Target::Adjacent { .. }
                | Target::NewRoom(_)
                | Target::Room {
                    optional: false, ..
                },
            ) => {
                return false;
            }
            Some(_) => {
                self.answer(Answer::Cancel);
                return true;
            }
            None => {}
        }
        if self.game.attacking.is_some() {
            self.send(Command::CancelAttack);
        } else if self.giving.take().is_some() {
        } else if self.pinned.is_some() {
            self.pinned = None;
            self.peek = None;
        } else if self.game.card.is_some() && self.settled() && self.card_waits_for().is_none() {
            self.dismiss();
        } else {
            return false;
        }
        true
    }

    /// Forgets held keys and buttons, whose release may never arrive.
    pub fn release_all(&mut self) {
        self.held.clear();
        self.drag = None;
        self.pressed_at = None;
        self.scrubbing = false;
        self.scroll_drag = None;
    }

    /// What the open card wants picked on the map, once its card has been read and the
    /// player has pressed the button that starts the pick.
    pub(crate) fn picking(&self) -> Option<Target> {
        let target = self.game.targeting()?;
        (self.pick_ready.as_ref() == Some(&target)).then_some(target)
    }

    /// Whether the open card is waiting to be read before it asks for a pick.
    fn pick_waits_to_start(&self) -> bool {
        self.game.targeting().is_some() && self.picking().is_none()
    }

    /// Starts the pick the open card asked for, if it is one this seat makes.
    pub(super) fn begin_pick(&mut self) {
        if self.card_waits_for().is_some() || !self.settled() {
            return;
        }
        self.pick_ready = self.game.targeting();
    }

    /// Whose the open card is, when it is not one of this seat's characters to act on.
    pub(crate) fn card_waits_for(&self) -> Option<usize> {
        let owner = self.game.card_owner()?;
        (!self.game.controls(owner)).then_some(owner)
    }

    /// The layout of the open card, if it is one that shows.
    pub(crate) fn card_layout(&self, table: &SpriteTable, viewport: Vec2) -> Option<CardLayout> {
        let card = self.game.card.as_ref()?;
        if self.picking().is_some() {
            return None;
        }
        let resolution = &card.resolution;
        let member = resolution
            .member()
            .and_then(|index| self.game.party.get(index).zip(self.looks.get(index)));
        let roller = resolution
            .rolled()
            .and_then(|rolled| self.looks.get(rolled.member));
        let picture = resolution.face().icon.as_ref();
        let context = CardContext {
            font: self.font,
            member: member.map(|(_, look)| (look.character.name.as_str(), look.color)),
            roller: roller.map(|look| look.character.name.as_str()),
            names: self
                .looks
                .iter()
                .map(|look| look.character.name.as_str())
                .collect(),
            picture: picture.and_then(|id| self.item_pictures.get(id).copied()),
            split: self.split,
            settled: self.settled(),
            cheats: self.game.cheats().enabled,
            review: false,
            waiting: self.card_waits_for().map(|index| {
                self.looks
                    .get(index)
                    .map_or("someone", |look| look.character.name.as_str())
            }),
            dice: member
                .map(|(member, _)| {
                    let kind = if resolution.face().banner == cards::Banner::Event {
                        data::RollKind::Event
                    } else {
                        data::RollKind::Trait
                    };
                    resolution
                        .face()
                        .check
                        .iter()
                        .map(|&stat| {
                            let value = member.stats.get(stat).value().unwrap_or(0);
                            (stat, value + member.inventory.extra_dice(stat, kind))
                        })
                        .collect()
                })
                .unwrap_or_default(),
        };
        let layout = CardLayout::new(resolution, &context, table, viewport);
        Some(match self.peeked_room_layout(resolution, table, viewport) {
            Some(room) => layout.with_room(room, viewport),
            None => layout,
        })
    }

    /// A click while a panel shows: on it, on a portrait, or elsewhere while it is held.
    /// Returns whether that was all the click was.
    fn click_panel(&mut self, cursor: Vec2, viewport: Vec2) -> bool {
        if self.on_panel(cursor, viewport)
            && let Some(index) = self.shown_panel()
        {
            let at = cursor / ui_scale(viewport);
            let slots = self.stat_panel(index, viewport);
            let slots = slots.map(|panel| panel.slots).unwrap_or_default();
            // The items of whoever's turn it is can be used, given and dropped.
            if index == self.game.active
                && self.can_open_items()
                && let Some(slot) = slots.iter().find(|slot| ui::contains(slot.rect, at))
            {
                self.open_items(Some(slot.serial));
            } else {
                self.pinned = Some(index);
            }
            return true;
        }
        if let Some(index) = self.portrait_at(cursor, viewport) {
            self.pinned = Some(index);
            // Going to the unseen would show where they are.
            if !self.hidden_now(index) {
                self.look_at(index, viewport);
            }
            return true;
        }
        let held = self.pinned.take().is_some();
        if held {
            self.peek = None;
        }
        held
    }

    /// A click while a card is open: one of its buttons, or off it to put it away.
    fn click_card(&mut self, table: &SpriteTable, cursor: Vec2, viewport: Vec2) {
        let Some(layout) = self.card_layout(table, viewport) else {
            return;
        };
        let at = cursor / ui_scale(viewport);
        // Nothing is pressed by accident while the dice are still going.
        if !self.settled() {
            return;
        }
        match layout.control_at(at) {
            Some(Control::Answer(answer)) => self.answer(answer),
            Some(Control::Share(share)) => self.split = share,
            Some(Control::Continue) => self.dismiss(),
            Some(Control::BeginPick) => self.begin_pick(),
            Some(Control::Force(total)) => {
                self.send(Command::Cheat(protocol::Cheat::RollAs {
                    totals: vec![total],
                }));
            }
            Some(Control::ForceAttack(total)) => {
                self.send(Command::Cheat(protocol::Cheat::RollAs {
                    totals: vec![protocol::UNFORCED, total],
                }));
            }
            None if !layout.covers(at) => self.dismiss(),
            // Only on a card being read again, which is not this one.
            Some(Control::Back) | None => {}
        }
    }

    /// Passes a click to whatever is on top under the pointer: a panel, a card, a button,
    /// the minimap or the map. There, it sends whoever's turn it is to the room clicked,
    /// or else starts discovering a room at the empty position clicked (see `reveal`),
    /// which ends their turn. Moving costs speed, and running out of it ends the turn too.
    pub fn click(&mut self, table: &mut SpriteTable, viewport: Vec2) -> Result<(), HouseError> {
        let result = self.click_at_cursor(table, viewport);
        self.apply_events();
        self.add_views(table);
        result
    }

    fn click_at_cursor(
        &mut self,
        table: &mut SpriteTable,
        viewport: Vec2,
    ) -> Result<(), HouseError> {
        let Some(cursor) = self.cursor else {
            return Ok(());
        };
        if self.sheet().is_some() {
            self.click_sheet(table, cursor, viewport);
            return Ok(());
        }
        if self.options.is_some() {
            self.click_options(table, cursor, viewport);
            return Ok(());
        }
        if self.info.is_some() {
            self.click_info(table, cursor, viewport);
            return Ok(());
        }
        if self.log_dialog.is_some() {
            self.click_log(table, cursor, viewport);
            return Ok(());
        }
        if self.reading.is_some() {
            self.click_reading(table, cursor, viewport);
            return Ok(());
        }
        if self.items.is_some() {
            self.click_items(table, cursor, viewport);
            return Ok(());
        }
        if self.game.finished() {
            // What is open can be put away, the minimap used, and nothing else done.
            if self.game.card.is_some() {
                self.click_card(table, cursor, viewport);
                return Ok(());
            }
            let minimap = self.minimap(viewport);
            if minimap.contains(cursor) {
                self.scrubbing = true;
                self.camera.center_on(minimap.world_at(cursor), viewport);
            }
            return Ok(());
        }
        if self.picking().is_none()
            && let Some(action) = self.action_at(cursor, viewport)
        {
            self.do_action(action);
            return Ok(());
        }
        if self.click_panel(cursor, viewport) {
            return Ok(());
        }
        let minimap = self.minimap(viewport);
        if minimap.contains(cursor) {
            self.scrubbing = true;
            self.camera.center_on(minimap.world_at(cursor), viewport);
            return Ok(());
        }
        let under = self.camera().screen_to_world(cursor, viewport);
        if self.picking().is_some() {
            self.pick_target(table, under);
            return Ok(());
        }
        if self.game.card.is_some() {
            self.click_card(table, cursor, viewport);
            return Ok(());
        }
        if self.game.asking().is_some() {
            self.pick_asked_room(under);
            return Ok(());
        }
        if self.game.everyone_dead() {
            return Ok(());
        }
        if self.game.reveal.is_some() {
            self.click_reveal(under);
            return Ok(());
        }
        if self.game.walk.is_some() {
            return Ok(());
        }
        if self.on_end_turn(cursor, viewport) {
            self.end_turn();
            return Ok(());
        }
        let at = cursor / ui_scale(viewport);
        let fixture = self.fixture_buttons(viewport).into_iter();
        let mut fixture = fixture.filter(|(_, _, rect)| ui::contains(*rect, at));
        if let Some((id, ..)) = fixture.next() {
            self.send(Command::UseFixture { id });
            return Ok(());
        }
        let layout = Layout::new(&self.game.house);
        let Some((area, pos)) = layout.pick(under) else {
            return Ok(());
        };
        if self
            .game
            .house
            .board(area)
            .is_some_and(|board| board.room(pos).is_some())
        {
            // With no walk to make there, a click reads the room.
            let here = self.game.room_of(self.game.active) == Some((area, pos));
            if here || self.game.move_cost(area, pos).is_none() {
                self.read_room(self.game.room_name(area, pos));
            } else {
                self.send(Command::MoveTo { area, pos });
            }
        } else if let Some(opening) = self.game.opening_at(area, pos) {
            self.send(Command::BeginReveal(opening));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx::test_bundle;
    use crate::items_view::ItemControl;
    use crate::layout::ROOM;
    use crate::room_card_view::NOTHING;
    use ::rules::game::{Opening, Reveal};
    use data::CardKind;
    use rooms::Side;

    /// How many rooms are in the house.
    fn rooms_in_play(map: &Map) -> usize {
        map.game
            .house
            .boards()
            .iter()
            .map(|board| board.rooms().count())
            .sum()
    }

    /// Cards that only these tests need: the real deck has nothing that does exactly this.
    const SYNTHETIC_CARDS: &str = r#"
[[cards]]
kind = "event"
id = "velvet_curtain"
name = "Velvet Curtain"
text = "The hem of a heavy curtain stirs where there is no window."
icon = "A heavy dark red velvet curtain pulled slightly aside, black behind."
prompt = "Pull it aside?"
check = ["sanity"]
outcomes = [
  { at_least = 4, effects = [{ do = "draw", card = "item" }] },
  { at_least = 2 },
  { at_least = 0, effects = [{ do = "damage", kind = "mental", amount = 2 }] },
]

[[cards]]
kind = "event"
id = "family_likeness"
name = "Family Likeness"
text = "Three generations of portraits share one chin."
icon = "A small gold framed portrait of a stern man with a large chin."
effects = [{ do = "gain", stat = "knowledge", amount = 1 }]

[[cards]]
kind = "event"
id = "candle_shrine"
name = "Candle Shrine"
text = "A ring of candles around a faded photograph."
icon = "Three lit white candles around a small framed photograph."
fixture = { trigger = "use", effects = [
  { do = "gain", stat = "sanity", amount = 1 },
  { do = "end_turn" },
] }
"#;

    /// The real data, and the synthetic cards besides.
    fn test_data() -> Result<GameData, data::ParseError> {
        format!("{}\n{SYNTHETIC_CARDS}", include_str!("../../../data.toml")).parse()
    }

    /// A map of `chosen`, with a server of its own that the test can arrange things on.
    fn new_map(
        data: &GameData,
        table: &mut SpriteTable,
        font: FontId,
        chosen: &[usize],
        rng: &mut fastrand::Rng,
    ) -> Result<Map, Box<dyn std::error::Error>> {
        let (server, seat) =
            server::Server::new(data, chosen, TODAY, fastrand::Rng::with_seed(rng.u64(..)))?;
        let host = server::LocalHost::new(server);
        let client = Client::new(Box::new(host.connect(seat)), data)?;
        let mut map = Map::new(data, table, font, chosen, client)?;
        map.host = Some(host);
        Ok(map)
    }

    impl Map {
        /// Changes the game data, on the server and in the copy.
        fn tamper_data(&mut self, change: impl Fn(&mut GameData)) {
            self.tamper(|game, _| change(std::sync::Arc::make_mut(&mut game.data)));
            change(self.game.data_mut());
        }

        /// Arranges the game as no player could, then lets the copy catch up. What the
        /// server said as a result is kept for the next `apply_events`.
        fn tamper<T>(
            &mut self,
            change: impl FnOnce(&mut ::rules::game::Game, &mut fastrand::Rng) -> T,
        ) -> Option<T> {
            let result = self.host.as_ref().map(|host| host.director(change));
            self.game.receive();
            result
        }
    }

    const VIEWPORT: Vec2 = vec2(1600.0, 900.0);
    /// The first of January.
    const TODAY: u32 = 1;

    #[test]
    fn clicking_the_minimap_moves_the_view_and_places_nothing()
    -> Result<(), Box<dyn std::error::Error>> {
        let data = test_data()?;
        let mut table = SpriteTable::default();
        table.install(&test_bundle(&["white", "missing"]));
        let font = table.resolve_font("gameboy");
        let mut rng = fastrand::Rng::with_seed(5);
        let mut map = new_map(&data, &mut table, font, &[0, 1, 2], &mut rng)?;
        map.update(0.0, VIEWPORT);
        map.wheel(10.0, VIEWPORT);

        let minimap = map.minimap(VIEWPORT);
        let before = map.camera().center;
        let corner = minimap.rect.min * 2.0 + Vec2::ONE;
        map.cursor_moved(Some(corner), VIEWPORT);
        map.click(&mut table, VIEWPORT)?;
        let after = map.camera().center;
        assert!(after.cmplt(before).all(), "{before} {after}");
        // Pulled in from the corner that was clicked.
        assert!(after.cmpgt(minimap.world_at(corner)).all(), "{after}");
        assert_eq!(rooms_in_play(&map), 5);
        Ok(())
    }

    #[test]
    fn holding_on_the_minimap_drags_the_view() -> Result<(), Box<dyn std::error::Error>> {
        let data = test_data()?;
        let mut table = SpriteTable::default();
        table.install(&test_bundle(&["white", "missing"]));
        let font = table.resolve_font("gameboy");
        let mut rng = fastrand::Rng::with_seed(5);
        let mut map = new_map(&data, &mut table, font, &[0, 1, 2], &mut rng)?;
        map.update(0.0, VIEWPORT);
        map.wheel(10.0, VIEWPORT);

        let rect = map.minimap(VIEWPORT).rect;
        let left = vec2(rect.min.x, rect.center().y) * 2.0 + Vec2::X;
        let right = vec2(rect.max.x, rect.center().y) * 2.0 - Vec2::X;
        map.cursor_moved(Some(left), VIEWPORT);
        map.click(&mut table, VIEWPORT)?;
        let start = map.camera().center;
        map.cursor_moved(Some(right), VIEWPORT);
        let dragged = map.camera().center;
        assert!(dragged.x > start.x, "{start} {dragged}");

        // Still dragging off the minimap, with nothing on the map hovered.
        map.cursor_moved(Some(VIEWPORT / 2.0), VIEWPORT);
        assert_ne!(map.camera().center, dragged);
        assert_eq!(map.pointer_on_map(VIEWPORT), None);

        map.release();
        let released = map.camera().center;
        map.cursor_moved(Some(left), VIEWPORT);
        assert_eq!(map.camera().center, released);
        Ok(())
    }

    #[test]
    fn clicking_a_portrait_looks_at_its_character() -> Result<(), Box<dyn std::error::Error>> {
        let data = test_data()?;
        let mut table = SpriteTable::default();
        table.install(&test_bundle(&["white", "missing"]));
        let font = table.resolve_font("gameboy");
        let mut rng = fastrand::Rng::with_seed(5);
        let mut map = new_map(&data, &mut table, font, &[0, 1, 2], &mut rng)?;
        map.update(0.0, VIEWPORT);

        let portraits = map.portraits(VIEWPORT);
        assert_eq!(portraits.len(), 3);
        for (index, min, size) in portraits {
            // Zoomed in, so the camera can get to anyone.
            map.camera.zoom_by(1000.0, VIEWPORT / 2.0, VIEWPORT);
            let on_screen = (min + Vec2::splat(size / 2.0)) * ui_scale(VIEWPORT);
            map.cursor_moved(Some(on_screen), VIEWPORT);
            assert_eq!(map.pointer_on_map(VIEWPORT), None);
            map.click(&mut table, VIEWPORT)?;

            let member = map.game.party.get(index).ok_or("no such member")?;
            let spot = Spot::of(&Layout::new(&map.game.house), &member.mob).ok_or("off the map")?;
            let center = map.camera().center;
            assert!(center.abs_diff_eq(spot.center(), 1.0), "{center}");
            assert_eq!(map.game.active, 0);
            assert_eq!(rooms_in_play(&map), 5);
        }
        Ok(())
    }

    /// The room a member is in, or on the way to.
    fn room_of(map: &Map, index: usize) -> Result<(Area, Pos), &'static str> {
        let to = map
            .game
            .party
            .get(index)
            .ok_or("no such member")?
            .mob
            .destination();
        Ok((to.area, to.pos))
    }

    /// Lets long enough pass for any walk to finish.
    fn settle(map: &mut Map, _rng: &mut fastrand::Rng) {
        for _ in 0..3000 {
            map.update(1.0 / 60.0, VIEWPORT);
        }
    }

    #[test]
    fn clicking_a_room_walks_the_active_character_there() -> Result<(), Box<dyn std::error::Error>>
    {
        let data = test_data()?;
        let mut table = SpriteTable::default();
        table.install(&test_bundle(&["white", "missing"]));
        let font = table.resolve_font("gameboy");
        let mut rng = fastrand::Rng::with_seed(5);
        let mut map = new_map(&data, &mut table, font, &[0, 1], &mut rng)?;
        map.update(0.0, VIEWPORT);

        for area in [Area::GroundFloor, Area::SecondFloor] {
            // Clicking one's own room, the first of these, reads it.
            map.reading = None;
            map.tamper(|game, _| {
                game.moves_left = 100;
            });
            let layout = Layout::new(&map.game.house);
            let column = layout.column(area).ok_or("no column")?;
            let middle = column.origin(Pos::ORIGIN) + Vec2::splat(ROOM / 2.0);
            map.camera.zoom_by(1000.0, VIEWPORT / 2.0, VIEWPORT);
            map.camera.center_on(middle, VIEWPORT);
            let on_screen = map.camera().world_to_screen(middle, VIEWPORT);
            map.cursor_moved(Some(on_screen), VIEWPORT);
            map.click(&mut table, VIEWPORT)?;
            settle(&mut map, &mut rng);
            assert_eq!(room_of(&map, 0)?, (area, Pos::ORIGIN));
            assert_eq!(
                map.game.active, 0,
                "moving with speed to spare keeps the turn"
            );
            assert_eq!(rooms_in_play(&map), 5, "nothing was placed");
        }
        Ok(())
    }

    /// A table with the font the tests' maps use, which pointing at the top bar needs.
    fn fonted() -> SpriteTable {
        let mut table = SpriteTable::default();
        table.install(&test_bundle(&["white", "missing"]));
        table.resolve_font("gameboy");
        table
    }

    fn three_players()
    -> Result<(GameData, SpriteTable, fastrand::Rng, Map), Box<dyn std::error::Error>> {
        let data = test_data()?;
        let mut table = SpriteTable::default();
        table.install(&test_bundle(&["white", "missing"]));
        let font = table.resolve_font("gameboy");
        let mut rng = fastrand::Rng::with_seed(5);
        let mut map = new_map(&data, &mut table, font, &[0, 1, 2], &mut rng)?;
        map.update(0.0, VIEWPORT);
        Ok((data, table, rng, map))
    }

    /// Makes every room draw an omen, which does nothing yet, and take away its printed
    /// rules, so that nothing moves anyone about or holds a turn up, and every new room
    /// ends the turn as one with a card does.
    fn omens_only(map: &mut Map) {
        map.tamper(|game, _| {
            for kind in game.room_cards.values_mut() {
                *kind = Some(CardKind::Omen);
            }
        });
        map.tamper_data(|data| {
            for room in &mut data.rooms {
                room.rules.clear();
            }
        });
        map.tamper(|game, _| {
            game.fixtures.clear();
        });
    }

    /// Puts the pointer on the middle of a position, with the view moved to show it.
    fn point_at(map: &mut Map, area: Area, pos: Pos) -> Result<(), &'static str> {
        let layout = Layout::new(&map.game.house);
        let column = layout.column(area).ok_or("no column")?;
        let middle = column.origin(pos) + Vec2::splat(ROOM / 2.0);
        map.camera.zoom_by(1000.0, VIEWPORT / 2.0, VIEWPORT);
        map.camera.center_on(middle, VIEWPORT);
        let on_screen = map.camera().world_to_screen(middle, VIEWPORT);
        map.cursor_moved(Some(on_screen), VIEWPORT);
        Ok(())
    }

    #[test]
    fn a_turn_starts_with_the_speed_of_whoever_has_it() -> Result<(), Box<dyn std::error::Error>> {
        let (_, _, _, mut map) = three_players()?;
        for _ in 0..4 {
            let speed = map.game.party[map.game.active].stats.speed.value();
            assert_eq!(Some(map.game.moves_left), speed);
            let mover = map.game.active;
            map.tamper(|game, _| {
                game.moves_left = 0;
            });
            map.key(Key::EndTurn, true, false, VIEWPORT);
            assert_eq!(map.game.active, (mover + 1) % 3);
            // Holding the key does not skip anyone else.
            map.key(Key::EndTurn, true, true, VIEWPORT);
            assert_eq!(map.game.active, (mover + 1) % 3);
        }
        Ok(())
    }

    #[test]
    fn the_spot_cannot_be_changed_once_a_room_is_drawn() -> TestResult {
        let mut game = three_players()?;
        omens_only(&mut game.3);
        let all = openings(&mut game);
        let first = all.first().copied().ok_or("nothing to discover")?;
        let other = all
            .iter()
            .copied()
            .find(|o| (o.area, o.pos) != (first.area, first.pos))
            .ok_or("only one spot")?;
        open_onto(&mut game, first)?;
        assert!(turning(&game.3));

        // Another spot, and a room that is placed: nothing changes.
        spot(&mut game, other.area, other.pos)?;
        spot(&mut game, first.area, first.from)?;
        assert!(turning(&game.3));
        let Some(Reveal::Turning(held, _)) = &game.3.game.reveal else {
            return Err("not turning".into());
        };
        assert_eq!((held.area, held.pos), (first.area, first.pos));
        assert_eq!(rooms_in_play(&game.3), 5);
        // Nor can the turn be ended with a room in hand.
        let (_, _, _, map) = &mut game;
        map.key(Key::EndTurn, true, false, VIEWPORT);
        assert!(turning(map));
        assert_eq!(map.game.active, 0);
        Ok(())
    }

    #[test]
    fn the_end_turn_button_ends_the_turn() -> Result<(), Box<dyn std::error::Error>> {
        let (_, mut table, _, mut map) = three_players()?;
        let button = map.end_turn_button(VIEWPORT);
        let middle = (button.min + button.max) / 2.0 * ui_scale(VIEWPORT);
        map.cursor_moved(Some(middle), VIEWPORT);
        assert_eq!(map.pointer_on_map(VIEWPORT), None);
        map.click(&mut table, VIEWPORT)?;
        assert_eq!((map.game.active, rooms_in_play(&map)), (1, 5));
        Ok(())
    }

    /// Puts the mystic elevator next to the hall, with whatever is rolled sending it to
    /// `areas`, and the first player in it with its card about to be used. Returns where
    /// it is.
    fn elevator_to(
        game: &mut Rig,
        areas: Vec<Area>,
    ) -> Result<(Area, Pos), Box<dyn std::error::Error>> {
        elevator_doing(game, data::Effect::MoveRoom { areas })
    }

    /// As [`elevator_to`], with whatever is rolled doing `effect` instead.
    fn elevator_doing(
        game: &mut Rig,
        effect: data::Effect,
    ) -> Result<(Area, Pos), Box<dyn std::error::Error>> {
        let (data, table, rng, map) = game;
        let elevator = house::Tile {
            room: "mystic_elevator".into(),
            name: "Mystic Elevator".into(),
            areas: vec![Area::GroundFloor, Area::SecondFloor, Area::Basement],
            doors: rooms::room_doors(data, "mystic_elevator")?,
            windows: Vec::new(),
            outside: false,
        };
        let hall = (Area::GroundFloor, Pos::ORIGIN);
        let (entry, pos) = (Side::West, Pos::ORIGIN.neighbor(Side::East));
        let turns = *map
            .game
            .house
            .turns_for(&elevator, hall.0, pos, entry)
            .first()
            .ok_or("does not fit")?;
        let placement = house::Placement {
            area: hall.0,
            pos,
            turns,
        };
        map.tamper(|game, rng| game.house.place(data, &elevator, placement, entry, rng))
            .ok_or("no server")??;
        map.add_views(table);
        map.tamper(|game, _| {
            game.add_rules(hall.0, pos);
        });
        let here = (hall.0, pos);
        assert_eq!(map.game.fixtures[&here].len(), 1);
        map.tamper(|game, _| {
            if let Some(fixtures) = game.fixtures.get_mut(&here) {
                fixtures[0].rule.outcomes = vec![data::Outcome {
                    at_least: 0,
                    effects: vec![effect],
                    text: None,
                }];
            }
        });
        let cell = map.game.cell_in(0, here.0, here.1, rng).ok_or("no cell")?;
        map.tamper(|game, _| {
            game.party[0].mob.teleport(cell);
        });
        let id = map.game.fixtures[&here][0].id;
        map.tamper(|game, rng| {
            game.use_fixture(id, rng);
        });
        assert!(map.game.card.is_some());
        Ok(here)
    }

    #[test]
    fn a_card_that_moves_a_room_is_read_before_the_place_is_picked() -> TestResult {
        let mut game = three_players()?;
        elevator_to(&mut game, vec![Area::SecondFloor])?;
        let (_, table, _, map) = &mut game;
        map.answer(Answer::Roll);
        assert!(matches!(map.game.targeting(), Some(cards::Target::Spot(_))));
        // The card is still on screen, with a button, and the map is not picking yet.
        let layout = map.card_layout(table, VIEWPORT).ok_or("card hidden")?;
        assert!(
            layout
                .buttons
                .iter()
                .any(|(_, control)| *control == Control::BeginPick)
        );
        assert_eq!(map.picking(), None);
        // Space does what the button does, once the dice have come to rest.
        map.update(1.0, VIEWPORT);
        map.key(Key::EndTurn, true, false, VIEWPORT);
        assert!(matches!(map.picking(), Some(cards::Target::Spot(_))));
        assert!(map.card_layout(table, VIEWPORT).is_none());
        Ok(())
    }

    #[test]
    fn a_rolled_elevator_cannot_be_cancelled_and_shows_its_roll_meanwhile() -> TestResult {
        let mut game = three_players()?;
        elevator_to(&mut game, vec![Area::SecondFloor])?;
        let (_, _, _, map) = &mut game;
        map.answer(Answer::Roll);
        map.key(Key::Cancel, true, false, VIEWPORT);
        assert!(matches!(map.game.targeting(), Some(cards::Target::Spot(_))));
        // The dice are kept to show beside the pick, with what they came to.
        assert!(map.dice.is_some());
        let resolution = &map.game.card.as_ref().ok_or("no card")?.resolution;
        let said = crate::card_view::target_context(resolution, Some("Pat"));
        assert!(said.is_some_and(|said| said.starts_with("Pat rolled ")));
        Ok(())
    }

    #[test]
    fn the_view_glides_to_whoever_a_card_moved_once_it_is_put_away() -> TestResult {
        let mut game = three_players()?;
        let (_, _, _, map) = &mut game;
        map.update(0.0, VIEWPORT);
        map.camera.zoom_by(4.0, VIEWPORT / 2.0, VIEWPORT);
        fall_into_basement(&mut game)?;
        let (_, _, _, map) = &mut game;
        let layout = Layout::new(&map.game.house);
        let goal = Spot::of(&layout, &map.game.party[0].mob)
            .ok_or("not on the board")?
            .center();
        let mut far = map.camera().center.distance(goal);
        assert!(far > 100.0, "{far}");
        // Not at once, but steadily.
        map.update(0.1, VIEWPORT);
        let step = map.camera().center.distance(goal);
        assert!(step < far && step > 0.0, "{step} {far}");
        for _ in 0..600 {
            map.update(0.1, VIEWPORT);
            let now = map.camera().center.distance(goal);
            assert!(now <= far + 1e-3, "{now} {far}");
            far = now;
        }
        assert!(far < 1.0, "{far}");
        Ok(())
    }

    #[test]
    fn a_hero_who_got_out_is_told_apart_from_the_dead() -> TestResult {
        let mut game = three_players()?;
        let (_, _, _, map) = &mut game;
        map.tamper(|game, rng| {
            game.begin_haunt(43, 0, "bite", "entrance_hall", rng);
            game.escape(1);
        });
        map.apply_events();
        assert!(map.game.party[1].dead);
        assert!(map.game.has_escaped(1));
        assert!(!map.game.has_escaped(0));
        assert_eq!(map.game.escaped(), vec![1]);
        Ok(())
    }

    #[test]
    fn a_death_is_announced_on_the_status_line_for_a_while() -> TestResult {
        let mut game = three_players()?;
        let (_, _, _, map) = &mut game;
        map.tamper(|game, _| {
            game.party[1].stats.might.adjust(-100);
        });
        let name = map.game.party[1].name.clone();
        map.tamper(|game, _| {
            game.bury();
        });
        map.apply_events();
        assert!(map.game.party[1].dead);
        let said = map.notice().ok_or("no notice")?;
        assert!(said.starts_with(&format!("{name} has died: ")), "{said}");
        // It goes some time after.
        map.update(100.0, VIEWPORT);
        assert_eq!(map.notice(), None);
        Ok(())
    }

    /// The first player falls from the elevator's room into a new one that they put in
    /// the first place that is lit. Returns where it went, with the card put away.
    fn fall_into_basement(game: &mut Rig) -> Result<(Area, Pos), Box<dyn std::error::Error>> {
        elevator_doing(
            game,
            data::Effect::Fall {
                area: Area::Basement,
            },
        )?;
        let (_, _, _, map) = game;
        map.answer(Answer::Roll);
        assert_eq!(
            map.game.targeting(),
            Some(cards::Target::NewRoom(Area::Basement))
        );
        let tile = map.game.falling.clone().ok_or("nothing drawn")?.tile;
        let spots = map.game.house.spots_in(&tile, Area::Basement);
        let &(spot, _) = spots.first().ok_or("nowhere to put it")?;
        press(game, Control::BeginPick)?;
        let (_, table, _, map) = game;
        point_at(map, Area::Basement, spot)?;
        map.click(table, VIEWPORT)?;
        let card = map.game.card.as_ref().ok_or("no card")?;
        assert!(card.resolution.is_done());
        // The new room may have a card of its own and rules for when the turn ends, which
        // are not what is looked at here.
        map.tamper(|game, _| {
            game.queue.clear();
        });
        map.tamper(|game, _| {
            game.lingering = false;
        });
        map.tamper(|game, _| {
            game.moves_left = 3;
        });
        for _ in 0..100 {
            map.update(0.1, VIEWPORT);
        }
        map.dismiss();
        assert!(map.game.card.is_none());
        Ok((Area::Basement, spot))
    }

    #[test]
    fn a_room_a_haunt_has_put_down_is_turned_with_q_and_e_and_clicked_in() -> TestResult {
        let mut game = three_players()?;
        let chooser = game.3.game.active;
        game.3.tamper(|game, rng| {
            let places = game.places_for_room("kitchen", rng);
            game.ask_room(chooser, "place_tile:kitchen", "Where?", places, Vec::new());
            game.ask_builds("kitchen");
            game.step(rng);
        });
        game.3.apply_events();
        let ask = game.3.game.asking().cloned().ok_or("nothing is asked")?;
        let placing = ask.placing.clone().ok_or("the room is not held")?;
        assert!(ask.options.is_empty(), "no buttons for the way round");
        let place = placing
            .ways
            .iter()
            .position(|ways| ways.len() > 1)
            .ok_or("no place it fits two ways")?;
        let (area, pos) = ask.rooms[place];
        point_at(&mut game.3, area, pos)?;
        let before = ask.turns_at((area, pos)).ok_or("fits nowhere")?;
        game.3.key(Key::TurnRight, true, false, VIEWPORT);
        let after = game
            .3
            .game
            .asking()
            .and_then(|ask| ask.turns_at((area, pos)))
            .ok_or("fits nowhere")?;
        assert_ne!(before, after, "Q/E turns it to another way that fits");
        let (_, table, _, map) = &mut game;
        map.click(table, VIEWPORT)?;
        assert!(map.game.asking().is_none());
        let doors = map
            .game
            .house
            .board(area)
            .and_then(|board| board.room(pos))
            .map(|room| room.tile.doors.clone());
        assert_eq!(doors, Some(placing.tile.turned(after).doors));
        Ok(())
    }

    #[test]
    fn a_fall_cannot_be_cancelled_and_only_lit_places_take_the_room() -> TestResult {
        let mut game = three_players()?;
        elevator_doing(
            &mut game,
            data::Effect::Fall {
                area: Area::Basement,
            },
        )?;
        let (_, table, _, map) = &mut game;
        map.answer(Answer::Roll);
        map.key(Key::Cancel, true, false, VIEWPORT);
        assert_eq!(
            map.game.targeting(),
            Some(cards::Target::NewRoom(Area::Basement))
        );
        // Esc opened the menu; put it away again.
        map.key(Key::Cancel, true, false, VIEWPORT);
        // The card is read first: the map takes no pick until its button is pressed.
        assert!(map.card_layout(table, VIEWPORT).is_some());
        assert_eq!(map.picking(), None);
        press(&mut game, Control::BeginPick)?;
        let (_, table, _, map) = &mut game;
        assert!(map.picking().is_some());
        assert!(map.card_layout(table, VIEWPORT).is_none());
        // Not a place it fits: nothing happens.
        let rooms = map
            .game
            .house
            .board(Area::Basement)
            .map_or(0, |b| b.rooms().count());
        point_at(map, Area::Basement, Pos::ORIGIN)?;
        map.click(table, VIEWPORT)?;
        assert!(map.game.falling.is_some());
        let now = map
            .game
            .house
            .board(Area::Basement)
            .map_or(0, |b| b.rooms().count());
        assert_eq!(now, rooms);
        // The room can be turned only to ways that fit.
        map.key(Key::TurnRight, true, false, VIEWPORT);
        let fitting = {
            let tile = &map.game.falling.as_ref().ok_or("gone")?.tile;
            map.game
                .house
                .board(Area::Basement)
                .map(|board| board.openings())
                .unwrap_or_default()
                .into_iter()
                .flat_map(|pos| map.game.house.fitting_turns(tile, Area::Basement, pos))
                .collect::<Vec<u8>>()
        };
        let after = map.game.falling.as_ref().map(|falling| falling.turns);
        assert!(after.is_some_and(|turns| fitting.contains(&turns)));
        Ok(())
    }

    #[test]
    fn with_no_room_left_to_draw_a_room_in_play_is_picked_to_fall_to() -> TestResult {
        let mut game = three_players()?;
        // Use up every room that could be drawn for the basement.
        while game
            .3
            .tamper(|game, rng| game.house.draw_anywhere(Area::Basement, rng).is_some())
            == Some(true)
        {}
        elevator_doing(
            &mut game,
            data::Effect::Fall {
                area: Area::Basement,
            },
        )?;
        let (_, _, _, map) = &mut game;
        map.answer(Answer::Roll);
        let basement = cards::Target::Room {
            area: Some(Area::Basement),
            optional: false,
        };
        assert_eq!(map.game.targeting(), Some(basement));
        // Esc cannot call the fall off: it opens the menu, which Esc puts away again.
        map.key(Key::Cancel, true, false, VIEWPORT);
        assert!(map.game.targeting().is_some());
        assert!(map.options.is_some());
        map.key(Key::Cancel, true, false, VIEWPORT);
        assert!(map.options.is_none());
        assert!(map.game.targeting().is_some());
        press(&mut game, Control::BeginPick)?;
        let (_, table, _, map) = &mut game;
        let landing = (Area::Basement, Pos::ORIGIN);
        point_at(map, landing.0, landing.1)?;
        map.click(table, VIEWPORT)?;
        assert_eq!(map.game.room_of(0), Some(landing));
        Ok(())
    }

    #[test]
    fn hovering_any_portrait_shows_stats_on_screen() -> Result<(), Box<dyn std::error::Error>> {
        let data = test_data()?;
        let mut table = SpriteTable::default();
        table.install(&test_bundle(&["white", "missing"]));
        let font = table.resolve_font("gameboy");
        let mut rng = fastrand::Rng::with_seed(5);
        let everyone: Vec<usize> = (0..data.characters.len()).collect();
        let mut map = new_map(&data, &mut table, font, &everyone, &mut rng)?;
        map.update(0.0, VIEWPORT);
        assert_eq!(map.hovered_portrait(VIEWPORT), None);

        let window = VIEWPORT / ui_scale(VIEWPORT);
        for (index, min, size) in map.portraits(VIEWPORT) {
            let middle = (min + Vec2::splat(size / 2.0)) * ui_scale(VIEWPORT);
            map.cursor_moved(Some(middle), VIEWPORT);
            assert_eq!(map.hovered_portrait(VIEWPORT), Some(index));
            let panel = map.stat_panel(index, VIEWPORT).ok_or("no panel")?;
            let panel = panel.rect;
            assert!(panel.min.cmpge(Vec2::ZERO).all(), "{panel:?}");
            assert!(panel.max.cmple(window).all(), "{panel:?}");
            // Under the portrait, so as not to hide whose it is.
            assert!(panel.min.y >= min.y + size, "{panel:?}");
        }
        Ok(())
    }

    type Rig = (GameData, SpriteTable, fastrand::Rng, Map);
    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn click_at(game: &mut Rig, at: Vec2) -> Result<(), HouseError> {
        let (_, table, _, map) = game;
        map.cursor_moved(Some(at * ui_scale(VIEWPORT)), VIEWPORT);
        map.click(table, VIEWPORT)
    }

    fn click_middle(game: &mut Rig, rect: Rect) -> Result<(), HouseError> {
        click_at(game, (rect.min + rect.max) / 2.0)
    }

    fn escape(game: &mut Rig) {
        let (_, _, _, map) = game;
        map.key(Key::Cancel, true, false, VIEWPORT);
    }

    /// Lets the dice come to rest.
    fn wait(game: &mut Rig) {
        let (_, _, _, map) = game;
        map.update(1.0, VIEWPORT);
    }

    /// Clicks the card's button for `control`.
    fn press(game: &mut Rig, control: Control) -> Result<(), Box<dyn std::error::Error>> {
        wait(game);
        let layout = game.3.card_layout(&game.1, VIEWPORT).ok_or("no card")?;
        let button = layout.buttons.iter().find(|(_, c)| *c == control);
        let rect = button.ok_or("no such button")?.0.rect;
        click_middle(game, rect)?;
        Ok(())
    }

    /// Runs the game for `count` frames, as it is every frame.
    fn frames(game: &mut Rig, count: usize) {
        let (_, table, _, map) = game;
        for _ in 0..count {
            map.update(1.0 / 60.0, VIEWPORT);
            map.show_new_rooms(table);
        }
    }

    /// Runs frames until `done`, which has to happen within a minute.
    fn until(game: &mut Rig, done: impl Fn(&Map) -> bool) -> TestResult {
        for _ in 0..3600 {
            if done(&game.3) {
                return Ok(());
            }
            frames(game, 1);
        }
        Err("it never happened".into())
    }

    fn turning(map: &Map) -> bool {
        matches!(map.game.reveal, Some(Reveal::Turning(..)))
    }

    /// Where the active character could discover a room, with plenty of speed, in a
    /// fixed order.
    fn openings(game: &mut Rig) -> Vec<Opening> {
        let map = &mut game.3;
        map.tamper(|game, _| {
            game.moves_left = 100;
        });
        map.tamper(|game, _| {
            game.refresh_reach();
        });
        let mut openings = map.game.openings();
        openings.sort_by_key(|o| (o.area as u8, o.pos, o.cost));
        openings
    }

    /// Clicks the position.
    fn spot(game: &mut Rig, area: Area, pos: Pos) -> TestResult {
        let (_, table, _, map) = game;
        point_at(map, area, pos)?;
        map.click(table, VIEWPORT)?;
        Ok(())
    }

    /// Clicks the opening, and goes on until a room has been drawn for it and is being
    /// turned, or the position has been boarded up.
    fn open_onto(game: &mut Rig, opening: Opening) -> TestResult {
        spot(game, opening.area, opening.pos)?;
        until(game, |map| turning(map) || map.game.reveal.is_none())
    }

    /// Discovers a room somewhere, so that the active character draws `card` for it.
    fn reveal(game: &mut Rig, card: &str) -> TestResult {
        let kind = match game.0.card(card).ok_or("no such card")? {
            data::Card::Event { .. } => CardKind::Event,
            data::Card::Item { .. } => CardKind::Item,
            data::Card::Omen { .. } => CardKind::Omen,
        };
        game.3.tamper(|game, _| {
            for deck in game.room_cards.values_mut() {
                *deck = Some(kind);
            }
            assert!(game.decks.stack(card));
        });
        // Somewhere there is a room that fits.
        let all = openings(game);
        let opening = all.first().copied().ok_or("nothing to reveal")?;
        open_onto(game, opening)?;
        assert!(turning(&game.3));
        spot(game, opening.area, opening.pos)?;
        until(game, |map| map.game.card.is_some())
    }

    /// Gives the member an item, as if they had found it.
    fn give(game: &mut Rig, member: usize, card: &str) -> Result<u32, &'static str> {
        let (data, _, _, map) = game;
        let item = data.card(card).and_then(cards::Item::from_card);
        let item = item.ok_or("not an item")?;
        map.tamper(|game, _| {
            let member = game.party.get_mut(member).ok_or("no such member")?;
            member.inventory.add(item, &mut member.stats);
            let held = member.inventory.items().last();
            held.map(cards::Item::serial).ok_or("nothing held")
        })
        .ok_or("no server")?
    }

    fn pin(game: &mut Rig, index: usize) -> TestResult {
        let portraits = game.3.portraits(VIEWPORT);
        let (_, min, size) = portraits
            .into_iter()
            .find(|&(at, ..)| at == index)
            .ok_or("no portrait")?;
        click_at(game, min + Vec2::splat(size / 2.0))?;
        assert_eq!(game.3.pinned, Some(index));
        Ok(())
    }

    #[test]
    fn a_new_rooms_card_holds_the_turn_until_it_is_put_away() -> TestResult {
        let mut game = three_players()?;
        reveal(&mut game, "something_slimy")?;
        assert_eq!(rooms_in_play(&game.3), 6);
        assert!(game.3.game.card.is_some());
        assert_eq!(game.3.game.active, 0);

        // Nothing gets past it before it is rolled.
        escape(&mut game);
        click_at(&mut game, vec2(5.0, 440.0))?;
        let (_, _, _, map) = &mut game;
        map.key(Key::EndTurn, true, false, VIEWPORT);
        assert!(map.game.card.is_some());
        assert_eq!(map.game.active, 0);

        press(&mut game, Control::Answer(Answer::Roll))?;
        assert!(game.3.dice.is_some(), "the dice show");
        let card = game.3.game.card.as_ref().ok_or("no card")?;
        assert!(card.resolution.rolled().is_some());
        if matches!(card.resolution.step(), cards::Step::Split { amount: 2, .. }) {
            press(&mut game, Control::Share(1))?;
            press(&mut game, Control::Answer(Answer::Split(1)))?;
        }
        wait(&mut game);
        escape(&mut game);
        assert!(game.3.game.card.is_none());
        assert_eq!(game.3.game.active, 1);
        Ok(())
    }

    #[test]
    fn clicking_off_a_resolved_card_puts_it_away() -> TestResult {
        let mut game = three_players()?;
        let knowledge = game.3.game.party[0].stats.knowledge.level();
        reveal(&mut game, "family_likeness")?;
        assert_eq!(game.3.game.party[0].stats.knowledge.level(), knowledge + 1);
        assert_eq!(game.3.game.active, 0);
        click_at(&mut game, vec2(5.0, 440.0))?;
        assert!(game.3.game.card.is_none());
        assert_eq!(game.3.game.active, 1);
        Ok(())
    }

    #[test]
    fn a_clicked_portrait_holds_its_stats_open() -> TestResult {
        let mut game = three_players()?;
        pin(&mut game, 1)?;
        // Away from it, the panel stays.
        game.3.cursor_moved(Some(VIEWPORT / 2.0), VIEWPORT);
        assert_eq!(game.3.shown_panel(), Some(1));
        escape(&mut game);
        assert_eq!(game.3.shown_panel(), None);

        pin(&mut game, 2)?;
        let rooms = rooms_in_play(&game.3);
        click_at(&mut game, vec2(5.0, 440.0))?;
        assert_eq!(game.3.shown_panel(), None);
        assert_eq!((rooms_in_play(&game.3), game.3.game.active), (rooms, 0));
        Ok(())
    }

    #[test]
    fn a_hovered_panel_can_be_reached_and_held() -> TestResult {
        let mut game = three_players()?;
        let (_, min, size) = game.3.portraits(VIEWPORT)[0];
        let scale = ui_scale(VIEWPORT);
        let portrait = (min + Vec2::splat(size / 2.0)) * scale;
        game.3.cursor_moved(Some(portrait), VIEWPORT);
        let panel = game.3.stat_panel(0, VIEWPORT).ok_or("no panel")?.rect;
        // Across the gap and onto it.
        let gap = vec2(panel.min.x + 4.0, panel.min.y - 3.0);
        game.3.cursor_moved(Some(gap * scale), VIEWPORT);
        assert_eq!(game.3.shown_panel(), Some(0));
        click_middle(&mut game, panel)?;
        assert_eq!(game.3.pinned, Some(0));
        Ok(())
    }

    #[test]
    fn the_stats_of_the_dead_can_still_be_looked_at() -> TestResult {
        let mut game = three_players()?;
        give(&mut game, 1, "holy_symbol")?;
        game.3.tamper(|game, _| {
            game.party[1].stats.sanity.adjust(-100);
        });
        game.3.tamper(|game, _| {
            game.bury();
        });
        game.3.apply_events();
        assert!(game.3.game.party[1].dead);
        pin(&mut game, 1)?;
        Ok(())
    }

    #[test]
    fn a_held_item_is_used_from_the_item_dialog() -> TestResult {
        let mut game = three_players()?;
        let salve = give(&mut game, 0, "healing_salve")?;
        let healthy = game.3.game.party[0].stats.might.level();
        game.3.tamper(|game, _| {
            game.party[0].stats.might.adjust(-2);
        });
        click_action(&mut game, actions::Action::Items)?;
        click_item(&mut game, ItemControl::Use(salve))?;
        assert!(game.3.items.is_none(), "the dialog is put away");
        // The others are in the room, so it asks whom to help: the one who holds it.
        assert!(matches!(
            game.3.game.card.as_ref().map(|card| card.resolution.step()),
            Some(cards::Step::Choose { .. })
        ));
        press(&mut game, Control::Answer(Answer::Option(0)))?;
        assert_eq!(game.3.game.party[0].stats.might.level(), healthy);
        assert!(game.3.game.party[0].inventory.items().is_empty());
        assert!(game.3.game.card.is_some(), "what it did is shown");
        escape(&mut game);
        assert_eq!((game.3.game.card.is_none(), game.3.game.active), (true, 0));
        Ok(())
    }

    #[test]
    fn an_item_is_read_by_hovering_over_its_row_without_using_it() -> TestResult {
        let mut game = three_players()?;
        let mask = give(&mut game, 0, "mask")?;
        click_action(&mut game, actions::Action::Items)?;
        let layout = game.3.items_layout(&game.1, VIEWPORT).ok_or("no dialog")?;
        let button = layout
            .button_rect(ItemControl::Use(mask))
            .ok_or("no use button")?;
        let row = vec2(button.min.x - 20.0, button.min.y);
        let scale = ui_scale(VIEWPORT);
        for at in [(button.min + button.max) / 2.0, row] {
            game.3.cursor_moved(Some(at * scale), VIEWPORT);
            let (text, _) = game.3.items_tip(&game.1, VIEWPORT).ok_or("nothing said")?;
            let text = text.join("\n");
            assert!(text.contains("Mask"), "{text}");
            assert!(text.contains("Make a haunt roll now."), "{text}");
        }
        assert!(game.3.game.card.is_none(), "nothing was used");
        assert!(game.3.items.is_some(), "the dialog stays open");
        Ok(())
    }

    #[test]
    fn a_held_item_can_be_dropped_from_the_item_dialog() -> TestResult {
        let mut game = three_players()?;
        let symbol = give(&mut game, 0, "holy_symbol")?;
        let dog = give(&mut game, 0, "dog")?;
        click_action(&mut game, actions::Action::Items)?;
        let layout = game.3.items_layout(&game.1, VIEWPORT).ok_or("no dialog")?;
        let buttons = layout.row_buttons();
        assert!(buttons.contains(&ItemControl::Drop(symbol)));
        assert!(
            !buttons.contains(&ItemControl::Drop(dog)),
            "it cannot be dropped"
        );
        click_item(&mut game, ItemControl::Drop(symbol))?;
        let items = game.3.game.party[0].inventory.items();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "dog");
        // The dialog stays for what is left, and goes with the last of it.
        assert!(game.3.items.is_some());
        Ok(())
    }

    #[test]
    fn the_items_button_is_only_there_for_someone_holding_something() -> TestResult {
        let mut game = three_players()?;
        assert!(action_rect(&game, actions::Action::Items).is_err());
        give(&mut game, 0, "holy_symbol")?;
        click_action(&mut game, actions::Action::Items)?;
        assert!(game.3.items.is_some());
        // Space and Esc put it away without ending the turn.
        game.3.key(Key::EndTurn, true, false, VIEWPORT);
        assert!(game.3.items.is_none());
        assert_eq!(game.3.game.active, 0);
        click_action(&mut game, actions::Action::Items)?;
        escape(&mut game);
        assert!(game.3.items.is_none());
        assert_eq!(game.3.game.active, 0);
        Ok(())
    }

    #[test]
    fn the_log_opens_with_l_or_its_button_and_says_what_happened() -> TestResult {
        let mut game = three_players()?;
        give(&mut game, 0, "holy_symbol")?;
        escape(&mut game);
        click_option(&mut game, crate::options_view::OptionsControl::Log)?;
        assert!(game.3.options.is_none());
        assert!(game.3.log_dialog.is_some());
        let layout = game.3.log_layout(&game.1, VIEWPORT).ok_or("no log")?;
        let text = layout.shown_text().join("\n");
        assert!(text.contains("Turn 1:"), "{text}");
        assert!(text.contains("gained 2 sanity (4 -> 6)"), "{text}");
        assert!(text.contains("gained the omen Holy Symbol"), "{text}");
        // Esc puts it away without ending the turn, and the menu is not behind it.
        escape(&mut game);
        assert!(game.3.log_dialog.is_none());
        assert!(game.3.options.is_none());
        assert_eq!(game.3.game.active, 0);
        Ok(())
    }

    #[test]
    fn the_log_can_be_narrowed_to_one_explorer() -> TestResult {
        let mut game = three_players()?;
        give(&mut game, 0, "holy_symbol")?;
        give(&mut game, 1, "axe")?;
        game.3.open_log();
        let lines = game.3.log_lines(Some(1));
        let text: Vec<&str> = lines.iter().map(|line| line.text.as_str()).collect();
        assert!(text.iter().any(|line| line.contains("Axe")), "{text:?}");
        assert!(
            !text.iter().any(|line| line.contains("Holy Symbol")),
            "{text:?}"
        );
        Ok(())
    }

    #[test]
    fn clicking_an_item_in_the_panel_opens_the_item_dialog() -> TestResult {
        let mut game = three_players()?;
        let axe = give(&mut game, 0, "axe")?;
        give(&mut game, 1, "holy_symbol")?;
        pin(&mut game, 1)?;
        let panel = game.3.stat_panel(1, VIEWPORT).ok_or("no panel")?;
        click_middle(&mut game, panel.slots[0].rect)?;
        assert!(game.3.items.is_none(), "it is not their turn");
        pin(&mut game, 0)?;
        let panel = game.3.stat_panel(0, VIEWPORT).ok_or("no panel")?;
        click_middle(&mut game, panel.slots[0].rect)?;
        let dialog = game.3.items.as_ref().ok_or("no dialog")?;
        assert_eq!((dialog.member, dialog.focus), (0, Some(axe)));
        Ok(())
    }

    /// The button with this action, if there is one.
    /// Starts a haunt and puts away what it gives to be read.
    fn haunt_begins(game: &mut Rig, revealer: usize) {
        game.3.tamper(|game, _| {
            game.force_haunt(revealer);
        });
        // Where the books leave something to a player the haunt asks them, which these
        // tests answer with the first choice.
        for _ in 0..20 {
            game.3.tamper(|game, rng| {
                game.step(rng);
            });
            let Some(ask) = game.3.game.asking().cloned() else {
                break;
            };
            game.3.tamper(|game, rng| match ask.rooms.first() {
                Some(&(area, pos)) => game.pick_haunt_room(area, pos, rng),
                None => game.attack_choose(0, rng),
            });
        }
        game.3.apply_events();
        game.3.sheets.clear();
    }

    fn action_rect(game: &Rig, action: actions::Action) -> Result<Rect, &'static str> {
        let buttons = game.3.action_buttons(VIEWPORT);
        let found = buttons.iter().find(|(each, ..)| *each == action);
        found.map(|(_, _, rect)| *rect).ok_or("no such button")
    }

    /// Clicks a button of the item dialog.
    fn click_item(game: &mut Rig, control: ItemControl) -> TestResult {
        let layout = game.3.items_layout(&game.1, VIEWPORT).ok_or("no dialog")?;
        let rect = layout.button_rect(control).ok_or("no such button")?;
        click_middle(game, rect)?;
        Ok(())
    }

    fn click_action(game: &mut Rig, action: actions::Action) -> TestResult {
        let rect = action_rect(game, action)?;
        click_middle(game, rect)?;
        Ok(())
    }

    /// Clicks a button of the options menu.
    fn click_option(game: &mut Rig, control: crate::options_view::OptionsControl) -> TestResult {
        let layout = game
            .3
            .options_layout(&game.1, VIEWPORT)
            .ok_or("the menu is not open")?;
        let (button, _) = layout
            .buttons
            .iter()
            .find(|(_, each)| *each == control)
            .ok_or("no such button")?;
        click_middle(game, button.rect)?;
        Ok(())
    }

    #[test]
    fn an_item_is_given_from_the_item_dialog_by_picking_whom() -> TestResult {
        let mut game = three_players()?;
        let axe = give(&mut game, 0, "axe")?;
        click_action(&mut game, actions::Action::Items)?;
        click_item(&mut game, ItemControl::Give(axe))?;
        assert!(game.3.question().is_some_and(|ask| ask.contains("whom")));
        // Esc backs out; clicking the button gives it.
        escape(&mut game);
        assert!(game.3.giving.is_none());
        click_action(&mut game, actions::Action::Items)?;
        click_item(&mut game, ItemControl::Give(axe))?;
        click_action(&mut game, actions::Action::GiveTo(1))?;
        assert!(game.3.game.party[1].inventory.holds("axe"));
        assert!(!game.3.game.party[0].inventory.holds("axe"));
        Ok(())
    }

    #[test]
    fn a_dropped_item_is_picked_up_with_a_button_and_the_pile_is_marked() -> TestResult {
        let mut game = three_players()?;
        let candle = give(&mut game, 0, "candle")?;
        game.3
            .tamper(|game, _| game.drop_item(candle))
            .ok_or("no server")??;
        assert_eq!(game.3.game.pile_here().len(), 1);
        // Once a turn is spent dropping, picking up is a different allowance.
        click_action(&mut game, actions::Action::Take(0))?;
        assert!(game.3.game.party[0].inventory.holds("candle"));
        assert!(game.3.game.pile_here().is_empty());
        Ok(())
    }

    #[test]
    fn the_attack_button_asks_whom_and_esc_gives_up() -> TestResult {
        let mut game = three_players()?;
        assert!(
            action_rect(&game, actions::Action::Attack).is_err(),
            "not before the haunt"
        );
        haunt_begins(&mut game, 1);
        click_action(&mut game, actions::Action::Attack)?;
        assert!(
            game.3
                .question()
                .is_some_and(|ask| ask.starts_with("Attack whom"))
        );
        escape(&mut game);
        assert!(game.3.game.attacking.is_none());
        click_action(&mut game, actions::Action::Attack)?;
        // The last answer is always a way out; the first is someone to attack.
        click_action(&mut game, actions::Action::Choose(0))?;
        let stat_or_done = game.3.game.attacking.is_some() || game.3.game.attacked;
        assert!(stat_or_done);
        Ok(())
    }

    #[test]
    fn each_side_reads_its_page_before_play_goes_on() -> TestResult {
        use crate::sheet_view::{Sheet, SheetControl};
        let mut game = three_players()?;
        game.3.tamper(|game, _| {
            game.force_haunt(0);
        });
        game.3.apply_events();
        let mut covers = 0;
        let mut read = 0;
        let mut named: Vec<(String, Vec<String>)> = Vec::new();
        for _ in 0..100 {
            let Some(sheet) = game.3.sheet() else {
                break;
            };
            match sheet {
                Sheet::Cover { to, names } => {
                    covers += 1;
                    named.push((to, names));
                }
                Sheet::Page { .. } => read += 1,
            }
            // Nothing under a sheet can be pointed at.
            game.3.cursor_moved(Some(VIEWPORT / 2.0), VIEWPORT);
            assert_eq!(game.3.pointer_on_map(VIEWPORT), None);
            let layout = game.3.sheet_layout(&game.1, VIEWPORT).ok_or("no layout")?;
            let done = layout
                .buttons
                .iter()
                .find(|(_, control)| *control == SheetControl::Done)
                .ok_or("no way on")?;
            click_middle(&mut game, done.0.rect)?;
        }
        assert!(game.3.sheet().is_none());
        assert!(read >= 1, "{covers} covers and {read} pages");
        // The covers say who is who.
        if let Some(traitor) = game.3.known_traitor() {
            let name = |member: usize| game.3.game.party[member].name.clone();
            let heroes: Vec<String> = game.3.game.heroes().into_iter().map(name).collect();
            assert!(
                named.contains(&("the heroes".to_owned(), heroes)),
                "{named:?}"
            );
            let traitor = vec![game.3.game.party[traitor].name.clone()];
            assert!(
                named.contains(&("the traitor".to_owned(), traitor)),
                "{named:?}"
            );
        }
        // The options menu brings the page back.
        escape(&mut game);
        click_option(&mut game, crate::options_view::OptionsControl::Haunt)?;
        assert!(game.3.sheet().is_some());
        Ok(())
    }

    #[test]
    fn portraits_say_which_side_each_character_is_on_once_the_haunt_is_known() -> TestResult {
        let mut game = three_players()?;
        assert_eq!(game.3.side_label(0), None);
        game.3.tamper(|game, _| {
            game.force_haunt(0);
        });
        game.3.apply_events();
        match game.3.known_traitor() {
            Some(traitor) => {
                assert_eq!(game.3.side_label(traitor), Some("Traitor"));
                let hero = (0..3).find(|&m| m != traitor).ok_or("no hero")?;
                assert_eq!(game.3.side_label(hero), Some("Hero"));
            }
            None => assert_eq!(game.3.side_label(0), None),
        }
        Ok(())
    }

    #[test]
    fn each_player_is_shown_their_own_secret_tokens_behind_a_cover() -> TestResult {
        use crate::sheet_view::Sheet;
        let mut game = three_players()?;
        // Haunt 43 deals two tokens to everyone.
        game.3.tamper(|game, rng| {
            game.begin_haunt(43, 0, "bite", "entrance_hall", rng);
        });
        game.3.apply_events();
        let sheets: Vec<&Sheet> = game.3.sheets.iter().collect();
        let private: Vec<&[&Sheet]> = sheets
            .windows(2)
            .filter(|pair| {
                matches!(pair, [Sheet::Cover { .. }, Sheet::Page { title, .. }]
                    if title.ends_with("only"))
            })
            .collect();
        assert_eq!(private.len(), 3, "{sheets:?}");
        game.3.sheets.clear();
        click_action(&mut game, actions::Action::Tokens)?;
        assert!(matches!(game.3.sheet(), Some(Sheet::Cover { .. })));
        Ok(())
    }

    #[test]
    fn esc_opens_the_options_menu_only_when_nothing_else_wants_it() -> TestResult {
        use crate::options_view::OptionsControl;
        let mut game = three_players()?;
        // A held panel and the item dialog take Esc first.
        game.3.pinned = Some(1);
        escape(&mut game);
        assert!(game.3.pinned.is_none() && game.3.options.is_none());
        game.3.open_items(None);
        escape(&mut game);
        assert!(game.3.items.is_none() && game.3.options.is_none());
        // Then there is nothing, so the menu opens, without Haunt before the haunt.
        escape(&mut game);
        let layout = game.3.options_layout(&game.1, VIEWPORT).ok_or("no menu")?;
        assert_eq!(
            layout.labels(),
            ["Info", "Event log", "[ ] Cheats", "New game", "Close"]
        );
        // Space does not end the turn under it, and Esc puts it away.
        game.3.key(Key::EndTurn, true, false, VIEWPORT);
        assert!(game.3.options.is_some());
        assert_eq!(game.3.game.active, 0);
        escape(&mut game);
        assert!(game.3.options.is_none());
        // Clicking off the menu puts it away too.
        escape(&mut game);
        click_at(&mut game, vec2(1.0, 1.0))?;
        assert!(game.3.options.is_none());
        // The haunt has its own button once it is under way.
        game.3.tamper(|game, _| {
            game.force_haunt(0);
        });
        game.3.apply_events();
        game.3.sheets.clear();
        escape(&mut game);
        let layout = game.3.options_layout(&game.1, VIEWPORT).ok_or("no menu")?;
        assert!(layout.labels().contains(&"Haunt"));
        click_option(&mut game, OptionsControl::Close)?;
        assert!(game.3.options.is_none());
        Ok(())
    }

    #[test]
    fn cheats_ask_first_then_a_roll_can_be_forced_and_play_taken_back() -> TestResult {
        use crate::options_view::OptionsControl;
        let mut game = three_players()?;
        reveal(&mut game, "something_slimy")?;
        // Nothing is offered while the cheats are off.
        let layout = game.3.card_layout(&game.1, VIEWPORT).ok_or("no card")?;
        assert!(
            !layout
                .buttons
                .iter()
                .any(|(_, c)| matches!(c, Control::Force(_)))
        );
        // The box asks before it turns them on, and Esc goes back without.
        game.3.open_options();
        click_option(&mut game, OptionsControl::Cheats)?;
        assert!(
            game.3
                .options
                .as_ref()
                .is_some_and(|menu| menu.enabling_cheats)
        );
        assert!(!game.3.game.cheats().enabled);
        game.3.options_key(true);
        assert!(
            game.3
                .options
                .as_ref()
                .is_some_and(|menu| !menu.enabling_cheats)
        );
        click_option(&mut game, OptionsControl::Cheats)?;
        click_option(&mut game, OptionsControl::ConfirmCheats)?;
        game.3.apply_events();
        frames(&mut game, 2);
        assert!(game.3.game.cheats().enabled);
        game.3.options = None;

        // The roll can be forced to a total, and what the chart makes of it shows.
        let layout = game.3.card_layout(&game.1, VIEWPORT).ok_or("no card")?;
        assert!(
            layout
                .buttons
                .iter()
                .any(|(_, c)| matches!(c, Control::Force(_)))
        );
        press(&mut game, Control::Force(0))?;
        let rolled = game
            .3
            .game
            .card
            .as_ref()
            .and_then(|card| card.resolution.rolled());
        assert_eq!(
            rolled.map(|rolled| cards::dice::total(&rolled.faces)),
            Some(0)
        );
        assert!(
            game.3
                .game
                .log()
                .iter()
                .any(|entry| entry.text().contains("forced to 0"))
        );
        Ok(())
    }

    #[test]
    fn the_info_and_end_screens_remember_that_cheats_were_on() -> TestResult {
        use crate::options_view::OptionsControl;
        let mut game = three_players()?;
        let lines = |game: &(GameData, SpriteTable, fastrand::Rng, Map)| -> Vec<String> {
            game.3.info_lines().into_iter().map(|l| l.text).collect()
        };
        assert!(lines(&game).contains(&"Ever turned on in this game: no".to_owned()));
        game.3.open_options();
        click_option(&mut game, OptionsControl::Cheats)?;
        click_option(&mut game, OptionsControl::ConfirmCheats)?;
        game.3.apply_events();
        frames(&mut game, 2);
        click_option(&mut game, OptionsControl::Cheats)?;
        game.3.apply_events();
        frames(&mut game, 2);
        assert!(!game.3.game.cheats().enabled);
        let lines = lines(&game);
        assert!(lines.contains(&"On now: no".to_owned()));
        assert!(lines.contains(&"Ever turned on in this game: yes".to_owned()));
        let summary = game.3.end_summary();
        assert!(summary.cheats_ever && !summary.cheats_on);
        Ok(())
    }

    #[test]
    fn new_game_asks_before_it_leaves() -> TestResult {
        use crate::options_view::OptionsControl;
        let mut game = three_players()?;
        escape(&mut game);
        click_option(&mut game, OptionsControl::NewGame)?;
        assert!(!game.3.take_leave());
        // Esc goes back to the menu, and the question can be asked again.
        escape(&mut game);
        assert!(game.3.options.as_ref().is_some_and(|menu| !menu.confirming));
        click_option(&mut game, OptionsControl::NewGame)?;
        click_option(&mut game, OptionsControl::Back)?;
        assert!(game.3.options.as_ref().is_some_and(|menu| !menu.confirming));
        click_option(&mut game, OptionsControl::NewGame)?;
        click_option(&mut game, OptionsControl::ConfirmNewGame)?;
        assert!(game.3.options.is_none());
        assert!(game.3.take_leave());
        assert!(!game.3.take_leave());
        Ok(())
    }

    #[test]
    fn the_info_dialog_counts_the_house_and_keeps_a_hidden_traitor_hidden() -> TestResult {
        use crate::options_view::OptionsControl;
        let mut game = three_players()?;
        escape(&mut game);
        click_option(&mut game, OptionsControl::Info)?;
        assert!(game.3.info.is_some() && game.3.options.is_none());
        let text: Vec<String> = game
            .3
            .info_lines()
            .into_iter()
            .map(|line| line.text)
            .collect();
        let text = text.join("\n");
        assert!(text.contains("Room tiles left to discover"), "{text}");
        assert!(text.contains("It has not begun."), "{text}");
        assert!(text.contains("3 of 3 in the house"), "{text}");
        // Esc puts it away, and does not open the menu behind it.
        escape(&mut game);
        assert!(game.3.info.is_none() && game.3.options.is_none());
        game.3.tamper(|game, _| {
            game.force_haunt(0);
        });
        game.3.apply_events();
        let text: Vec<String> = game
            .3
            .info_lines()
            .into_iter()
            .map(|line| line.text)
            .collect();
        let text = text.join("\n");
        assert!(text.contains("Haunt "), "{text}");
        if game.3.game.haunt.as_ref().is_some_and(|haunt| haunt.hidden) {
            assert!(text.contains("The traitor is hidden."), "{text}");
        }
        Ok(())
    }

    #[test]
    fn the_haunt_shows_its_banner_on_the_status_line() -> TestResult {
        let mut game = three_players()?;
        game.3.tamper(|game, _| {
            game.force_haunt(0);
        });
        game.3.apply_events();
        let banner = game.3.game.haunt_banner().ok_or("no banner")?;
        assert!(banner.starts_with("Haunt "));
        assert!(banner.contains("Haunt "));
        assert!(
            game.3
                .notice()
                .is_some_and(|text| text.starts_with("Haunt "))
        );
        Ok(())
    }

    #[test]
    fn a_written_haunts_end_is_on_the_status_line_and_stops_the_play() -> TestResult {
        let mut game = three_players()?;
        let def: data::HauntDef = toml::from_str(
            r#"
number = 1
name = "Quick"
setup = [{ do = "end_haunt", winner = "heroes", reason = "the counter was reached" }]
counters = [{ id = "task", name = "Task" }]
"#,
        )?;
        // In place of the haunt of that number in the data.
        game.3.tamper_data(|data| {
            data.haunt_defs.retain(|each| each.number != 1);
            data.haunt_defs.push(def.clone());
        });
        game.3.tamper(|game, rng| {
            game.begin_haunt(1, 0, "bite", "entrance_hall", rng);
        });
        game.3.apply_events();
        assert_eq!(
            game.3.status_text(),
            "The counter was reached: the heroes win."
        );
        // The counters are on the status area too.
        assert_eq!(game.3.game.haunt_hud().as_deref(), Some("Task 0"));
        // The end screen is due once what was queued is read and a moment has passed, and
        // has what the book says to the winners.
        game.3.sheets.clear();
        assert!(!game.3.end_due(END_WAIT / 2.0));
        assert!(game.3.end_due(END_WAIT));
        let summary = game.3.end_summary();
        assert_eq!(summary.headline, "the heroes win");
        assert_eq!(summary.reason.as_deref(), Some("The counter was reached"));
        assert!(!summary.words.is_empty(), "no words for the winners");
        assert_eq!(summary.party.len(), 3);
        // It is put up once.
        assert!(!game.3.end_due(END_WAIT));
        // Nothing but the view moves once it is over.
        game.3.key(Key::EndTurn, true, false, VIEWPORT);
        // A click on the End turn button does nothing now: the play is over.
        let active = game.3.game.active;
        let button = game.3.end_turn_button(VIEWPORT);
        click_middle(&mut game, button)?;
        assert_eq!(game.3.game.active, active);
        assert_eq!(
            game.3.status_text(),
            "The counter was reached: the heroes win."
        );
        Ok(())
    }

    #[test]
    fn the_traitor_has_a_button_to_ignore_a_card_before_rolling() -> TestResult {
        let mut game = three_players()?;
        haunt_begins(&mut game, 0);
        reveal(&mut game, "something_slimy")?;
        click_action(&mut game, actions::Action::Decline)?;
        assert!(game.3.game.card.is_none());
        Ok(())
    }

    #[test]
    fn a_card_that_is_another_seats_shows_no_buttons_and_cannot_be_acted_on() -> TestResult {
        let mut game = three_players()?;
        let owner = (game.3.game.active + 1) % 3;
        game.3.tamper(|game, rng| {
            game.roll_card(::rules::game::RollCard::new(
                "test",
                owner,
                "Their roll",
                ::rules::game::RollDice::Fixed(3),
            ));
            game.advance(rng);
        });
        wait(&mut game);
        // This seat plays everyone: the card has its button.
        let layout = game.3.card_layout(&game.1, VIEWPORT).ok_or("no card")?;
        assert!(!layout.buttons.is_empty());
        // Another seat plays the owner.
        let mine: Vec<usize> = (0..3).filter(|&each| each != owner).collect();
        game.3.game.play_only(mine);
        let layout = game.3.card_layout(&game.1, VIEWPORT).ok_or("no card")?;
        assert!(layout.buttons.is_empty(), "no buttons on another's card");
        game.3.key(Key::EndTurn, true, false, VIEWPORT);
        game.3.key(Key::Cancel, true, false, VIEWPORT);
        wait(&mut game);
        let card = game.3.game.card.as_ref().ok_or("the card went")?;
        assert!(matches!(card.resolution.step(), ::cards::Step::Roll { .. }));
        assert!(game.3.status_text().is_empty() || !game.3.status_text().contains("rolled"));
        Ok(())
    }

    #[test]
    fn the_dice_of_a_fight_show_with_who_rolled_and_go_after_a_while() -> TestResult {
        let mut game = three_players()?;
        haunt_begins(&mut game, 1);
        let here = game.3.game.room_of(0).ok_or("nowhere")?;
        let kind = ::rules::monsters::Kind::new("Ghoul", vec![(data::Stat::Might, 0)]);
        game.3.tamper(|game, _| {
            game.spawn_monster(kind, here.0, here.1);
        });
        click_action(&mut game, actions::Action::Attack)?;
        let ghoul = game
            .3
            .game
            .attacking
            .as_ref()
            .and_then(|asking| {
                asking
                    .labels
                    .iter()
                    .position(|each| each.starts_with("Ghoul"))
            })
            .ok_or("no ghoul to attack")?;
        click_action(&mut game, actions::Action::Choose(ghoul))?;
        // The dice wait for the Roll button.
        let asking = game.3.game.attacking.as_ref().ok_or("no roll prompt")?;
        assert_eq!(asking.labels, ["Roll"]);
        assert!(game.3.fight.is_none());
        click_action(&mut game, actions::Action::Choose(0))?;
        wait(&mut game);
        let fight = game.3.fight.as_ref().ok_or("no dice shown")?;
        let height = fight.height();
        assert!(height > 0.0 && height < VIEWPORT.y / 2.0, "{height}");
        assert!(game.3.game.attacking.is_none() || game.3.fight.is_some());
        // Left alone, they go.
        for _ in 0..10 {
            wait(&mut game);
        }
        assert!(game.3.fight.is_none());
        Ok(())
    }

    #[test]
    fn the_dice_stay_until_the_card_is_put_away() -> TestResult {
        let mut game = three_players()?;
        reveal(&mut game, "something_slimy")?;
        press(&mut game, Control::Answer(Answer::Roll))?;
        for _ in 0..600 {
            wait(&mut game);
        }
        assert!(game.3.dice.is_some());
        escape(&mut game);
        assert!(game.3.game.card.is_none());
        assert!(game.3.dice.is_none());
        Ok(())
    }

    #[test]
    fn the_haunt_roll_is_made_with_a_button_and_waits_for_its_dice() -> TestResult {
        let mut game = three_players()?;
        reveal(&mut game, "holy_symbol")?;
        press(&mut game, Control::Continue)?;
        let card = game.3.game.card.as_ref().ok_or("no haunt roll")?;
        assert_eq!(card.resolution.face().name, "Haunt Roll");
        assert!(
            game.3.dice.is_none(),
            "nothing is thrown before it is asked for"
        );

        press(&mut game, Control::Answer(Answer::Roll))?;
        assert!(game.3.dice.is_some(), "the dice show");
        assert!(!game.3.settled());
        // Clicking off the card does not put it away while they tumble.
        click_at(&mut game, vec2(5.0, 440.0))?;
        assert!(game.3.game.card.is_some());

        wait(&mut game);
        assert!(game.3.settled());
        press(&mut game, Control::Continue)?;
        assert!(game.3.game.card.is_none());
        assert!(game.3.dice.is_none());
        Ok(())
    }

    #[test]
    fn the_dice_go_under_the_buttons_and_stay_on_screen() -> TestResult {
        for viewport in [VIEWPORT, vec2(1280.0, 720.0)] {
            let mut game = three_players()?;
            reveal(&mut game, "something_slimy")?;
            let layout = game.3.card_layout(&game.1, viewport).ok_or("no card")?;
            for (button, _) in &layout.buttons {
                assert!(layout.dice_top >= button.rect.max.y);
            }
            let window = viewport / ui_scale(viewport);
            assert!(layout.dice_top + crate::ui::dice::ROW_HEIGHT <= window.y);
        }
        Ok(())
    }

    /// Puts the pointer on a point of the map, in the middle of the screen, and returns
    /// what is said there.
    fn hover_at(map: &mut Map, world: Vec2) -> Vec<String> {
        map.camera.center_on(world, VIEWPORT);
        let on_screen = map.camera().world_to_screen(world, VIEWPORT);
        map.cursor_moved(Some(on_screen), VIEWPORT);
        map.tip_at(&fonted(), VIEWPORT)
            .map_or_else(Vec::new, |(text, _)| text)
    }

    /// The same, for a point of the screen in UI units.
    fn hover_ui(map: &mut Map, at: Vec2) -> Vec<String> {
        map.cursor_moved(Some(at * ui_scale(VIEWPORT)), VIEWPORT);
        map.tip_at(&fonted(), VIEWPORT)
            .map_or_else(Vec::new, |(text, _)| text)
    }

    /// Zooms right in on the room everyone starts in, so that what is in it is apart.
    fn look_into_the_hall(map: &mut Map) -> Result<(Area, Pos), &'static str> {
        let at = map.game.room_of(0).ok_or("nowhere")?;
        let origin = Layout::new(&map.game.house)
            .column(at.0)
            .ok_or("no column")?
            .origin(at.1);
        map.camera.zoom_by(1000.0, VIEWPORT / 2.0, VIEWPORT);
        map.camera
            .center_on(origin + Vec2::splat(ROOM / 2.0), VIEWPORT);
        Ok(at)
    }

    #[test]
    fn a_long_label_gets_a_wider_button() -> TestResult {
        let mut game = three_players()?;
        let map = &mut game.3;
        let at = map.game.room_of(0).ok_or("nowhere")?;
        map.tamper(|game, _| {
            game.place_token(at, "skeletons_token");
        });

        let buttons = map.fixture_buttons(VIEWPORT);
        let (_, label, rect) = buttons.first().ok_or("no button")?;
        assert_eq!(label, "Search the Skeletons");
        assert!(rect.max.x - rect.min.x >= 8.0 * label.len() as f32);
        assert_eq!(rect.max.x, map.end_turn_button(VIEWPORT).max.x);
        Ok(())
    }

    #[test]
    fn each_token_is_shown_once_and_says_what_it_is() -> TestResult {
        let mut game = three_players()?;
        let map = &mut game.3;
        let at = look_into_the_hall(map)?;
        // One with nothing to do, one with a use, and one that stands on the floor.
        map.tamper(|game, _| {
            game.place_token(at, "blessing_token");
        });
        map.tamper(|game, _| {
            game.place_token(at, "blessing_token");
        });
        map.tamper(|game, _| {
            game.place_token(at, "closet_token");
        });
        map.tamper(|game, _| {
            game.place_token(at, "safe_token");
        });

        let tokens: Vec<_> = map
            .wall_markers(VIEWPORT)
            .iter()
            .map(|marker| (marker.token.map(str::to_owned), marker.count))
            .collect();
        assert_eq!(
            tokens,
            [
                (Some("blessing_token".to_owned()), 2),
                (Some("closet_token".to_owned()), 1)
            ]
        );
        let stood = map.stood(VIEWPORT);
        let [safe] = &stood[..] else {
            return Err("one thing on the floor".into());
        };
        let safe = (safe.rect.min + safe.rect.max) / 2.0;

        let blessing = map.wall_markers(VIEWPORT)[0].rect;
        let text = hover_ui(map, (blessing.min + blessing.max) / 2.0);
        assert_eq!(text[0], "Blessing (x2)");
        assert!(text[1].contains("1 additional die"), "{text:?}");
        let text = hover_ui(map, safe);
        assert_eq!(text[0], "Safe");
        assert!(text.len() > 2, "no rules of its use in {text:?}");
        Ok(())
    }

    #[test]
    fn explorers_piles_and_figures_say_who_they_are() -> TestResult {
        let mut game = three_players()?;
        let (_, _, _, map) = &mut game;
        let at = look_into_the_hall(map)?;
        let layout = Layout::new(&map.game.house);
        let spot_of = |mob: &Mob| Spot::of(&layout, mob).ok_or("off the map");

        let explorer = map.game.party.first().ok_or("nobody")?;
        let (name, world) = (explorer.name.clone(), spot_of(&explorer.mob)?.center());
        let text = hover_at(map, world);
        assert_eq!(text.first(), Some(&name), "{text:?}");
        assert!(text.iter().any(|line| line.contains("Might")), "{text:?}");

        map.tamper(|game, _| {
            game.drop_at(at, "girl");
        });
        let pile = map.stood(VIEWPORT).first().ok_or("no pile")?.rect;
        let text = hover_ui(map, (pile.min + pile.max) / 2.0);
        assert_eq!(text, ["Items on the floor", "Girl"]);

        map.tamper_data(|data| data.tokens = data.every_token().cloned().collect());
        let foyer = map.game.house.find("foyer").ok_or("no foyer")?;
        map.tamper(|game, _| {
            game.place_token(foyer, "victim_token");
        });
        map.update(0.0, VIEWPORT);
        let figure = map.game.figures.first().ok_or("no figure")?;
        let world = spot_of(&figure.mob)?.center();
        assert!(map.monster_looks.contains_key("monster_victim"));
        let text = hover_at(map, world);
        assert_eq!(text.first().map(String::as_str), Some("Victim"), "{text:?}");
        Ok(())
    }

    #[test]
    fn monsters_say_what_they_are_and_a_hidden_traitor_is_not_given_away() -> TestResult {
        let mut game = three_players()?;
        let (_, _, _, map) = &mut game;
        // Haunt 43 has a hidden traitor.
        map.tamper(|game, rng| {
            game.begin_haunt(43, 0, "bite", "entrance_hall", rng);
        });
        map.apply_events();
        map.sheets.clear();
        let at = look_into_the_hall(map)?;
        map.tamper(|game, _| {
            game.spawn_haunt_monster("star_alien", at.0, at.1, 1);
        });
        map.update(0.0, VIEWPORT);

        let token = map.game.monsters.first().ok_or("no monster")?;
        let number = token.monster.token;
        let mob = token.mob.as_ref().ok_or("no figure")?;
        let layout = Layout::new(&map.game.house);
        let world = Spot::of(&layout, mob).ok_or("off the map")?.center();
        let text = hover_at(map, world);
        assert_eq!(
            text.first(),
            Some(&format!("Alien (#{number})")),
            "{text:?}"
        );
        assert!(
            !text.iter().any(|line| line.contains("Music Box")),
            "{text:?}"
        );
        map.tamper(|game, _| {
            game.grant(0, "music_box_card");
        });
        let serial = map
            .tamper(|game, _| {
                let inventory = &mut game.party[0].inventory;
                let serial = inventory
                    .items()
                    .iter()
                    .find(|item| item.id == "music_box_card")
                    .map(cards::Item::serial)?;
                inventory.toggle(serial);
                Some(serial)
            })
            .flatten()
            .ok_or("no Music Box")?;
        let _ = serial;
        let text = hover_at(map, world);
        assert!(
            text.iter().any(|line| line.contains("Music Box")),
            "{text:?}"
        );

        for index in 0..map.game.party.len() {
            let member = &map.game.party[index];
            let layout = Layout::new(&map.game.house);
            let world = Spot::of(&layout, &member.mob).ok_or("off")?.center();
            let text = hover_at(map, world);
            assert!(!text.is_empty());
            assert!(
                !text.iter().any(|line| line.contains("traitor")),
                "{text:?}"
            );
        }
        Ok(())
    }

    #[test]
    fn the_spirit_board_shows_the_next_room_beside_its_card() -> TestResult {
        let mut game = three_players()?;
        game.3.tamper(|game, _| {
            game.grant(0, "spirit_board_card");
        });
        let serial = game
            .3
            .tamper(|game, _| {
                let item = game.party[0]
                    .inventory
                    .items()
                    .iter()
                    .find(|item| item.id == "spirit_board_card")?;
                Some(item.serial())
            })
            .flatten()
            .ok_or("no Spirit Board")?;
        game.3.use_item(serial);
        wait(&mut game);

        let window = VIEWPORT / ui_scale(VIEWPORT);
        let layout = game.3.card_layout(&game.1, VIEWPORT).ok_or("no card")?;
        let room = layout.room_beside().ok_or("no room beside the card")?;
        assert!(layout.panel.max.x <= room.panel.min.x, "side by side");
        assert_eq!(layout.panel.min.y, room.panel.min.y, "level");
        let (left, right) = (layout.panel.min.x, room.panel.max.x);
        assert!((left + right - window.x).abs() <= 1.0, "{left} {right}");
        assert!(right <= window.x && left >= 0.0);
        let [(button, control)] = &layout.buttons[..] else {
            return Err(format!("one button wanted: {:?}", layout.buttons.len()).into());
        };
        assert_eq!(*control, Control::Continue);
        let middle = (button.rect.min.x + button.rect.max.x) / 2.0;
        assert!((middle - window.x / 2.0).abs() <= 1.0);
        assert!(button.rect.min.y >= layout.panel.max.y.max(room.panel.max.y));

        // The room is part of the card: clicking it does not put the card away.
        let panel = room.panel;
        click_middle(&mut game, panel)?;
        assert!(game.3.game.card.is_some());
        press(&mut game, Control::Continue)?;
        assert!(game.3.game.card.is_none());
        Ok(())
    }

    /// Ends turns until it is the member's, putting away whatever covers come up.
    fn turn_of(map: &mut Map, member: usize, _rng: &mut fastrand::Rng) -> Result<(), &'static str> {
        for _ in 0..map.game.party.len() {
            if map.game.active == member {
                return Ok(());
            }
            map.sheets.clear();
            map.tamper(|game, rng| {
                game.end_turn(rng);
            });
            map.apply_events();
        }
        (map.game.active == member)
            .then_some(())
            .ok_or("the turn never came")
    }

    #[test]
    fn an_unseen_turn_shows_nothing_until_peeked_and_leaves_no_view_behind() -> TestResult {
        let mut game = three_players()?;
        let (_, _, rng, map) = &mut game;
        // Haunt 41 makes its revealer invisible.
        map.tamper(|game, rng| {
            game.begin_haunt(41, 0, "bite", "entrance_hall", rng);
        });
        map.apply_events();
        let traitor = map.game.traitor().ok_or("no traitor")?;
        assert!(map.unseen(traitor));
        let before = (traitor + map.game.party.len() - 1) % map.game.party.len();
        turn_of(map, before, rng)?;
        map.sheets.clear();
        // Long enough for the view to finish gliding to them.
        map.update(10.0, VIEWPORT);
        assert!(map.hidden_now(traitor));
        let view = map.camera().center;

        turn_of(map, traitor, rng)?;
        map.sheets.clear();
        map.update(1.0, VIEWPORT);
        assert!(map.veiled() && map.hidden_now(traitor));
        assert_eq!(map.camera().center, view, "the view did not go to them");
        assert!(map.action_buttons(VIEWPORT).is_empty());
        assert!(
            map.status_text().contains("hold P"),
            "{}",
            map.status_text()
        );

        map.key(Key::Peek, true, false, VIEWPORT);
        assert!(!map.veiled() && !map.hidden_now(traitor));
        map.key(Key::Peek, false, false, VIEWPORT);
        assert!(map.veiled());

        // Wherever they leave the view, it goes back, behind a cover.
        map.camera.zoom_by(1000.0, VIEWPORT / 2.0, VIEWPORT);
        map.camera.center_on(view + Vec2::splat(ROOM), VIEWPORT);
        map.tamper(|game, rng| {
            game.end_turn(rng);
        });
        map.apply_events();
        assert_eq!(map.camera().center, view);
        assert!(matches!(
            map.sheets.front(),
            Some(crate::sheet_view::Sheet::Cover { .. })
        ));
        Ok(())
    }

    /// Gets the roll card of a haunt up on screen: the haunt begins, and turns go by,
    /// anything else that comes up being answered, until a card that waits for the
    /// Roll button is open. Gives its owner.
    fn until_a_roll_card(game: &mut Rig, haunt: u32) -> Result<usize, Box<dyn std::error::Error>> {
        let (_, _, _, map) = game;
        map.tamper(|game, rng| {
            game.begin_haunt(haunt, 0, "bite", "entrance_hall", rng);
        });
        map.apply_events();
        for _ in 0..60 {
            map.sheets.clear();
            map.update(0.0, VIEWPORT);
            let step = map
                .game
                .card
                .as_ref()
                .map(|card| (card.resolution.step().clone(), card.resolution.member()));
            match step {
                Some((cards::Step::Roll { .. }, Some(owner)))
                    if map
                        .game
                        .card
                        .as_ref()
                        .is_some_and(|card| card.resolution.face().name != "Haunt Roll") =>
                {
                    return Ok(owner);
                }
                Some((cards::Step::Roll { .. }, _)) => {
                    map.tamper(|game, rng| game.answer(Answer::Roll, rng));
                }
                Some((cards::Step::Done, _)) => {
                    map.tamper(|game, rng| game.dismiss(rng));
                }
                Some(_) => {
                    map.tamper(|game, rng| game.answer(Answer::Nowhere, rng));
                }
                None if map.game.asking().is_some() => {
                    let room = map.game.asking().and_then(|ask| ask.rooms.first().copied());
                    map.tamper(|game, rng| match room {
                        Some((area, pos)) => game.pick_haunt_room(area, pos, rng),
                        None => game.attack_choose(0, rng),
                    });
                }
                None => {
                    map.tamper(|game, rng| game.end_turn(rng));
                }
            }
            map.apply_events();
        }
        let state = (
            map.game.active,
            map.game
                .card
                .as_ref()
                .map(|card| card.resolution.face().name.clone()),
            (map.game.asking().is_some(), map.game.attacking.is_some()),
            map.game.haunt_started(),
        );
        Err(format!("haunt {haunt} never put up a roll card: {state:?}").into())
    }

    /// The card is whole on screen, its Roll button can be pressed, and the turn does not
    /// go on without it.
    fn assert_roll_card_usable(game: &mut Rig, viewport: Vec2) -> TestResult {
        let window = viewport / ui_scale(viewport);
        let layout = game.3.card_layout(&game.1, viewport).ok_or("no card")?;
        assert!(
            layout.panel.min.cmpge(Vec2::ZERO).all(),
            "{:?}",
            layout.panel
        );
        assert!(layout.panel.max.cmple(window).all(), "{:?}", layout.panel);
        let roll = layout
            .buttons
            .iter()
            .find(|(_, control)| matches!(control, Control::Answer(Answer::Roll)))
            .ok_or("no Roll button")?;
        assert!(roll.0.rect.min.cmpge(Vec2::ZERO).all());
        assert!(roll.0.rect.max.cmple(window).all());
        assert!(layout.dice_top + crate::ui::dice::ROW_HEIGHT <= window.y);
        let active = game.3.game.active;
        game.3.key(Key::EndTurn, true, false, viewport);
        assert_eq!(game.3.game.active, active, "the turn waits for the roll");
        assert!(game.3.game.card.is_some());
        Ok(())
    }

    #[test]
    fn roll_cards_queued_at_turn_boundaries_are_whole_and_hold_the_turn() -> TestResult {
        // Haunt 3 from its monster turn, 9 and 48 from a turn's start, 45 from a turn's end.
        for haunt in [3, 9, 45, 48] {
            for viewport in [VIEWPORT, vec2(1280.0, 720.0)] {
                let mut game = three_players()?;
                until_a_roll_card(&mut game, haunt)?;
                assert_roll_card_usable(&mut game, viewport)?;
            }
        }
        Ok(())
    }

    #[test]
    fn a_roll_card_for_a_hero_on_the_traitors_turn_goes_to_the_hero() -> TestResult {
        let mut game = three_players()?;
        let (_, table, rng, map) = &mut game;
        map.tamper(|game, rng| {
            game.begin_haunt(41, 0, "bite", "entrance_hall", rng);
        });
        map.apply_events();
        map.sheets.clear();
        let traitor = map.game.traitor().ok_or("no traitor")?;
        let hero = (0..map.game.party.len())
            .find(|&member| member != traitor)
            .ok_or("no hero")?;
        turn_of(map, traitor, rng)?;
        map.tamper(|game, _| {
            game.roll_card(
                ::rules::game::RollCard::new(
                    "test",
                    hero,
                    "Where did that come from?",
                    ::rules::game::RollDice::Trait(data::Stat::Knowledge, 0),
                )
                .text("You were struck in the Kitchen.")
                .row(5, "You know where the traitor is")
                .row(3, "You know which way the traitor went")
                .row(0, "You can tell nothing"),
            );
            game.advance(rng);
        });
        map.apply_events();
        let owner = map
            .game
            .card
            .as_ref()
            .and_then(|card| card.resolution.member());
        assert_eq!(owner, Some(hero));
        assert_ne!(map.game.active, hero, "it is not their turn");
        let layout = map.card_layout(table, VIEWPORT).ok_or("no card")?;
        assert!(
            layout
                .buttons
                .iter()
                .any(|(_, control)| matches!(control, Control::Answer(Answer::Roll)))
        );
        Ok(())
    }

    #[test]
    fn a_second_roll_card_opens_when_the_first_is_put_away() -> TestResult {
        let mut game = three_players()?;
        game.3.tamper(|game, rng| {
            for title in ["First roll", "Second roll"] {
                game.roll_card(::rules::game::RollCard::new(
                    "test",
                    0,
                    title,
                    ::rules::game::RollDice::Fixed(2),
                ));
            }
            game.advance(rng);
        });
        game.3.apply_events();
        assert_eq!(
            game.3
                .game
                .card
                .as_ref()
                .map(|c| c.resolution.face().name.clone()),
            Some("First roll".to_owned())
        );
        press(&mut game, Control::Answer(Answer::Roll))?;
        wait(&mut game);
        press(&mut game, Control::Continue)?;
        assert_eq!(
            game.3
                .game
                .card
                .as_ref()
                .map(|c| c.resolution.face().name.clone()),
            Some("Second roll".to_owned())
        );
        assert!(game.3.dice.is_none(), "the first roll's dice are gone");
        assert_roll_card_usable(&mut game, VIEWPORT)?;
        Ok(())
    }

    #[test]
    fn a_hero_rolling_on_an_unseen_turn_does_not_show_the_traitor() -> TestResult {
        let mut game = three_players()?;
        let (_, table, rng, map) = &mut game;
        map.tamper(|game, rng| {
            game.begin_haunt(41, 0, "bite", "entrance_hall", rng);
        });
        map.apply_events();
        let traitor = map.game.traitor().ok_or("no traitor")?;
        turn_of(map, traitor, rng)?;
        map.sheets.clear();
        let hero = (0..map.game.party.len())
            .find(|&member| member != traitor)
            .ok_or("no hero")?;
        map.tamper(|game, rng| {
            game.roll_card(
                ::rules::game::RollCard::new(
                    "test",
                    hero,
                    "Where did that come from?",
                    ::rules::game::RollDice::Trait(data::Stat::Knowledge, 0),
                )
                .row(0, "You can tell nothing"),
            );
            game.advance(rng);
        });
        map.apply_events();
        map.update(1.0, VIEWPORT);
        assert!(map.game.card.is_some());
        assert!(
            map.hidden_now(traitor),
            "the unseen stay unseen behind the card"
        );
        assert!(map.card_layout(table, VIEWPORT).is_some());
        Ok(())
    }

    #[test]
    fn twelve_dice_make_two_rows_that_stay_on_screen() -> TestResult {
        for viewport in [VIEWPORT, vec2(1280.0, 720.0)] {
            let mut game = three_players()?;
            game.3.tamper(|game, rng| {
                game.roll_card(::rules::game::RollCard::new(
                    "test",
                    0,
                    "Many dice",
                    ::rules::game::RollDice::Fixed(12),
                ));
                game.advance(rng);
            });
            game.3.apply_events();
            let window = viewport / ui_scale(viewport);
            press(&mut game, Control::Answer(Answer::Roll))?;
            let dice = game.3.dice.as_ref().ok_or("no dice")?;
            assert!(dice.height() > crate::ui::dice::ROW_HEIGHT, "two rows");
            let layout = game.3.card_layout(&game.1, viewport).ok_or("no card")?;
            assert!(layout.dice_top + dice.height() <= window.y);
        }
        Ok(())
    }

    #[test]
    fn a_monster_with_a_borrowed_look_is_tagged_as_a_figure() -> TestResult {
        let mut game = three_players()?;
        let (_, _, _, map) = &mut game;
        // Haunt 10's zombies are drawn as haunt 21's, which have the same id.
        map.tamper(|game, rng| {
            game.begin_haunt(10, 0, "bite", "entrance_hall", rng);
        });
        map.apply_events();
        map.sheets.clear();
        let at = look_into_the_hall(map)?;
        map.tamper(|game, _| {
            game.spawn_haunt_monster("zombie", at.0, at.1, 1);
        });
        map.update(0.0, VIEWPORT);

        let tags = map.monster_tags(VIEWPORT);
        assert!(!tags.is_empty());
        assert!(tags.iter().all(|tag| tag.spot.is_some()));
        Ok(())
    }

    #[test]
    fn what_a_room_holds_is_pictured_there_and_explained() -> TestResult {
        let mut game = three_players()?;
        assert!(game.3.wall_markers(VIEWPORT).is_empty());
        reveal(&mut game, "candle_shrine")?;
        escape(&mut game);
        let at = game.3.game.room_of(0).ok_or("nowhere")?;
        game.3.fitted = false;
        let (_, _, _, map) = &mut game;
        map.update(0.0, VIEWPORT);

        let markers = map.wall_markers(VIEWPORT);
        let [marker] = &markers[..] else {
            return Err("one marker".into());
        };
        assert_eq!(marker.at, at);
        assert_eq!(marker.picture, Some("candle_shrine"));

        // On the room's top left corner cell, not mid-room. Zoomed out, a marker is kept
        // large enough to see, and grows into the room.
        let cell_of = |map: &Map, rect: camera::Rect| -> Result<_, &'static str> {
            let origin = Layout::new(&map.game.house)
                .column(at.0)
                .ok_or("no column")?
                .origin(at.1);
            let min = map.world_to_ui(origin, VIEWPORT);
            let max = map.world_to_ui(origin + Vec2::splat(TILE), VIEWPORT);
            assert!(rect.min.cmpge(min).all());
            Ok((min, max))
        };
        let (min, max) = cell_of(map, marker.rect)?;
        assert!(
            marker
                .rect
                .max
                .cmple(min + (max - min).max(Vec2::splat(12.0)))
                .all()
        );

        // Zoomed in, it is a little smaller than its cell.
        let zoomed = map.camera;
        map.camera.zoom_by(1000.0, VIEWPORT / 2.0, VIEWPORT);
        let large = map.wall_markers(VIEWPORT)[0].rect;
        let (min, max) = cell_of(map, large)?;
        assert!(large.max.cmple(max).all());
        assert!((large.max - large.min).x < (max - min).x);
        map.camera = zoomed;

        let markers = map.wall_markers(VIEWPORT);
        let [marker] = &markers[..] else {
            return Err("one marker".into());
        };
        let middle = (marker.rect.min + marker.rect.max) / 2.0;
        map.cursor_moved(Some(middle * ui_scale(VIEWPORT)), VIEWPORT);
        let (text, _) = map.tip_at(&fonted(), VIEWPORT).ok_or("nothing said")?;
        assert_eq!(text, ["Candle Shrine", "+1 Sanity, your turn ends"]);

        map.tamper(|game, _| {
            game.fixtures.clear();
        });
        assert!(map.wall_markers(VIEWPORT).is_empty());
        assert!(map.tip_at(&fonted(), VIEWPORT).is_none());
        Ok(())
    }

    #[test]
    fn the_omen_tracker_is_in_the_status_bar_and_explains_itself_when_pointed_at() -> TestResult {
        let mut game = three_players()?;
        let (_, table, _, map) = &mut game;
        let table = &*table;
        assert!(
            map.omen_line().starts_with("Omens: 0 ("),
            "{}",
            map.omen_line()
        );
        assert!(
            map.omen_line()
                .ends_with("Next roll: 1+ holds off the haunt")
        );

        map.tamper(|game, _| game.omens_drawn = 2);
        assert!(
            map.omen_line()
                .ends_with("Next roll: 3+ holds off the haunt")
        );

        let line = map.status_layout(table, VIEWPORT).omen_rect;
        let middle = (line.min + line.max) / 2.0;
        map.cursor_moved(Some(middle * ui_scale(VIEWPORT)), VIEWPORT);
        let (text, _) = map.tip_at(table, VIEWPORT).ok_or("nothing said")?;
        assert!(text[0].starts_with("Omens drawn: 2 of "), "{text:?}");
        let last = text.last().ok_or("empty")?;
        assert_eq!(last, "The next omen's roll: 3+ holds off the haunt.");

        // Away from the line, it says nothing.
        map.cursor_moved(Some(vec2(1.0, line.max.y + 200.0)), VIEWPORT);
        let said = map.tip_at(table, VIEWPORT);
        assert!(said.is_none_or(|(text, _)| !text[0].starts_with("Omens")));
        Ok(())
    }

    #[test]
    fn nothing_behind_a_dialog_is_said_or_lit_when_pointed_at() -> TestResult {
        let mut game = three_players()?;
        let (_, table, _, map) = &mut game;
        let table = &*table;
        let line = map.status_layout(table, VIEWPORT).omen_rect;
        let middle = (line.min + line.max) / 2.0;
        map.cursor_moved(Some(middle * ui_scale(VIEWPORT)), VIEWPORT);
        assert!(map.tip_at(table, VIEWPORT).is_some());

        map.open_info();
        assert!(map.dialog_open());
        assert!(map.tip_at(table, VIEWPORT).is_none());

        let (_, min, size) = *map.portraits(VIEWPORT).first().ok_or("no portrait")?;
        let on = (min + Vec2::splat(size / 2.0)) * ui_scale(VIEWPORT);
        map.cursor_moved(Some(on), VIEWPORT);
        assert_eq!(map.hovered_portrait(VIEWPORT), None);
        Ok(())
    }

    #[test]
    fn an_offered_check_says_how_many_dice_before_it_is_accepted() -> TestResult {
        let mut game = three_players()?;
        reveal(&mut game, "velvet_curtain")?;
        let layout = game.3.card_layout(&game.1, VIEWPORT).ok_or("no card")?;
        let said = layout.status.0.join("\n");
        assert!(said.contains("Sanity check, "), "{said}");
        assert!(said.contains(" dice"), "{said}");
        Ok(())
    }

    /// Presses and releases the right button where the pointer is.
    fn right_click(map: &mut Map) {
        map.set_dragging(true, VIEWPORT);
        map.set_dragging(false, VIEWPORT);
    }

    fn reading(map: &Map) -> Option<(&str, Option<usize>)> {
        let reading = map.reading.as_ref()?;
        Some((reading.room.as_str(), reading.card))
    }

    /// Clicks the middle of a rectangle in UI units.
    fn click_ui(game: &mut Rig, rect: camera::Rect) -> TestResult {
        let (_, table, _, map) = game;
        let middle = (rect.min + rect.max) / 2.0 * ui_scale(VIEWPORT);
        map.cursor_moved(Some(middle), VIEWPORT);
        map.click(table, VIEWPORT)?;
        Ok(())
    }

    #[test]
    fn a_right_click_reads_a_room_and_a_right_drag_does_not() -> TestResult {
        let mut game = three_players()?;
        let map = &mut game.3;
        point_at(map, Area::SecondFloor, Pos::ORIGIN)?;
        let at = map.cursor.ok_or("no pointer")?;
        map.set_dragging(true, VIEWPORT);
        map.cursor_moved(Some(at + vec2(40.0, 0.0)), VIEWPORT);
        map.cursor_moved(Some(at), VIEWPORT);
        map.set_dragging(false, VIEWPORT);
        assert_eq!(reading(map), None);

        point_at(map, Area::SecondFloor, Pos::ORIGIN)?;
        right_click(map);
        assert_eq!(reading(map), Some(("upper_landing", None)));
        assert_eq!(map.pointer_on_map(VIEWPORT), None);
        Ok(())
    }

    #[test]
    fn a_click_reads_a_room_there_is_no_walking_to() -> TestResult {
        let mut game = three_players()?;
        let (_, table, _, map) = &mut game;
        // Their own room.
        point_at(map, Area::GroundFloor, Pos::ORIGIN)?;
        map.click(table, VIEWPORT)?;
        assert_eq!(reading(map), Some(("entrance_hall", None)));
        map.reading = None;
        // One that is cut off.
        point_at(map, Area::Basement, Pos::ORIGIN)?;
        map.click(table, VIEWPORT)?;
        assert_eq!(reading(map), Some(("basement_landing", None)));
        map.reading = None;
        // One in reach is walked to.
        map.tamper(|game, _| {
            game.moves_left = 100;
        });
        point_at(map, Area::SecondFloor, Pos::ORIGIN)?;
        map.click(table, VIEWPORT)?;
        assert_eq!(reading(map), None);
        assert_eq!(room_of(map, 0)?, (Area::SecondFloor, Pos::ORIGIN));
        Ok(())
    }

    #[test]
    fn a_click_off_what_is_read_closes_it_and_space_does_not_end_the_turn() -> TestResult {
        let mut game = three_players()?;
        game.3.read_room("foyer".to_owned());
        let (_, table, _, map) = &mut game;
        map.cursor_moved(Some(vec2(5.0, VIEWPORT.y / 2.0)), VIEWPORT);
        map.click(table, VIEWPORT)?;
        assert_eq!(reading(map), None);

        map.read_room("foyer".to_owned());
        map.key(Key::EndTurn, true, false, VIEWPORT);
        assert_eq!(reading(map), None);
        assert_eq!(map.game.active, 0);
        Ok(())
    }

    #[test]
    fn a_card_from_a_room_can_be_opened_and_backed_out_of() -> TestResult {
        let mut game = three_players()?;
        omens_only(&mut game.3);
        let first = openings(&mut game).first().copied().ok_or("nothing")?;
        open_onto(&mut game, first)?;
        spot(&mut game, first.area, first.pos)?;
        for _ in 0..3600 {
            if game.3.game.card.is_some() {
                break;
            }
            let (_, table, _, map) = &mut game;
            map.update(1.0 / 60.0, VIEWPORT);
            map.show_new_rooms(table);
        }
        let room = game
            .3
            .game
            .history
            .last()
            .ok_or("nothing drawn")?
            .room
            .clone();
        game.3.tamper(|game, _| {
            game.card = None;
        });
        game.3.read_room(room.clone());

        let (_, table, ..) = &game;
        let layout = game.3.room_layout(table, VIEWPORT).ok_or("no layout")?;
        let row = layout.row_rects().first().copied().ok_or("no card")?;
        click_ui(&mut game, row)?;
        assert_eq!(reading(&game.3), Some((room.as_str(), Some(0))));

        let (review, _) = game.3.review_layout(&game.1, VIEWPORT).ok_or("no review")?;
        let buttons: Vec<Control> = review.buttons.iter().map(|&(_, c)| c).collect();
        assert_eq!(buttons, [Control::Back]);
        let back = review.buttons.first().ok_or("no button")?.0.rect;
        click_ui(&mut game, back)?;
        assert_eq!(reading(&game.3), Some((room.as_str(), None)));

        // Esc goes the same way, one step at a time.
        if let Some(reading) = &mut game.3.reading {
            reading.card = Some(0);
        }
        let (_, _, _, map) = &mut game;
        map.key(Key::Cancel, true, false, VIEWPORT);
        assert_eq!(reading(map), Some((room.as_str(), None)));
        map.key(Key::Cancel, true, false, VIEWPORT);
        assert_eq!(reading(map), None);
        Ok(())
    }

    #[test]
    fn a_long_list_of_cards_scrolls_within_the_screen() -> TestResult {
        let mut game = three_players()?;
        let cards: Vec<String> = game
            .3
            .game
            .data
            .cards
            .iter()
            .take(30)
            .map(|card| card.id().to_owned())
            .collect();
        game.3.tamper(|game, _| {
            for card in &cards {
                game.history.push(::rules::game::CardRecord {
                    card: card.clone(),
                    kind: CardKind::Item,
                    room: "foyer".to_owned(),
                    drawer: 0,
                    resolution: None,
                });
            }
        });
        game.3.read_room("foyer".to_owned());
        let window = VIEWPORT / ui_scale(VIEWPORT);
        let layout = game.3.room_layout(&game.1, VIEWPORT).ok_or("no layout")?;
        let bar = layout.scroll.as_ref().ok_or("no scrollbar")?;
        let last = layout.buttons.last().ok_or("no buttons")?.0.rect;
        assert!(layout.panel.min.y >= 0.0 && last.max.y <= window.y);
        // Only Close is left, and the cards shown are the first few.
        assert_eq!(layout.buttons.len(), 1);
        assert_eq!(bar.shown().start, 0);
        assert!(layout.row_rects().len() < cards.len());

        // Scrolling to the end shows the last card, and the panel does not move.
        let panel = layout.panel;
        let last_first = bar.max_first();
        let mut seen = 0;
        if let Some(reading) = &mut game.3.reading {
            reading.scroll = usize::MAX;
        }
        game.3.clamp_scrolls(&game.1, VIEWPORT);
        let layout = game.3.room_layout(&game.1, VIEWPORT).ok_or("no layout")?;
        let bar = layout.scroll.as_ref().ok_or("no scrollbar")?;
        assert_eq!(bar.first(), last_first);
        assert_eq!(bar.shown().end, cards.len());
        assert_eq!(layout.panel, panel);
        seen += layout.row_rects().len();
        assert!(seen > 0);

        // The wheel scrolls it back up, and does not zoom the map.
        let zoom = game.3.camera().zoom;
        game.3.wheel(1.0, VIEWPORT);
        assert_eq!(game.3.camera().zoom, zoom);
        game.3.clamp_scrolls(&game.1, VIEWPORT);
        let first = game.3.reading.as_ref().map(|reading| reading.scroll);
        assert_eq!(first, Some(last_first - 1));
        Ok(())
    }

    #[test]
    fn a_long_sheet_scrolls_by_wheel_track_and_thumb() -> TestResult {
        use crate::sheet_view::Sheet;
        let mut game = three_players()?;
        game.3.sheets.clear();
        let body: String = (0..200).map(|n| format!("Line {n}.\n\n")).collect();
        game.3.sheets.push_back(Sheet::Page {
            title: "Long".to_owned(),
            body,
            scroll: 0,
        });
        let scroll = |game: &Rig| match game.3.sheets.front() {
            Some(Sheet::Page { scroll, .. }) => *scroll,
            _ => usize::MAX,
        };
        let layout = game.3.sheet_layout(&game.1, VIEWPORT).ok_or("no layout")?;
        let bar = layout.scroll.clone().ok_or("no scrollbar")?;
        // Only Done is left to press.
        assert_eq!(layout.buttons.len(), 1);

        game.3.wheel(-1.0, VIEWPORT);
        assert_eq!(scroll(&game), 3);
        game.3.wheel(1.0, VIEWPORT);
        assert_eq!(scroll(&game), 0);

        // A click low on the track jumps well down.
        let scale = ui_scale(VIEWPORT);
        let low = vec2(bar.track.min.x + 1.0, bar.track.max.y - 2.0) * scale;
        game.3.cursor_moved(Some(low), VIEWPORT);
        game.3.click(&mut game.1, VIEWPORT)?;
        assert_eq!(scroll(&game), bar.max_first());
        assert!(!game.3.sheets.is_empty());

        // Dragging the thumb back up to the top, then letting go.
        let thumb = game.3.sheet_layout(&game.1, VIEWPORT).ok_or("no layout")?;
        let thumb = thumb.scroll.ok_or("no scrollbar")?.thumb();
        let on = vec2(thumb.min.x + 1.0, thumb.min.y + 1.0) * scale;
        game.3.cursor_moved(Some(on), VIEWPORT);
        game.3.click(&mut game.1, VIEWPORT)?;
        game.3.cursor_moved(Some(vec2(on.x, 0.0)), VIEWPORT);
        assert_eq!(scroll(&game), 0);
        game.3.release();
        game.3.cursor_moved(Some(low), VIEWPORT);
        assert_eq!(scroll(&game), 0);
        Ok(())
    }

    #[test]
    fn a_room_with_nothing_to_draw_says_so() -> TestResult {
        let mut game = three_players()?;
        game.3.tamper(|game, _| {
            for kind in game.room_cards.values_mut() {
                *kind = None;
            }
        });
        game.3.tamper_data(|data| {
            for room in &mut data.rooms {
                room.rules.clear();
                room.barrier = None;
                room.text = None;
            }
        });
        game.3.tamper(|game, _| {
            game.fixtures.clear();
        });
        let first = openings(&mut game).first().copied().ok_or("nothing")?;
        open_onto(&mut game, first)?;
        spot(&mut game, first.area, first.pos)?;
        for _ in 0..3600 {
            if game.3.reading.is_some() {
                break;
            }
            let (_, table, _, map) = &mut game;
            map.update(1.0 / 60.0, VIEWPORT);
            map.show_new_rooms(table);
        }
        let map = &game.3;
        assert!(map.reading.is_some());
        let layout = map.room_layout(&game.1, VIEWPORT).ok_or("no layout")?;
        assert_eq!(layout.text.0.join(" "), NOTHING);
        Ok(())
    }
}
