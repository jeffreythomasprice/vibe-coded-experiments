//! The map screen's state and how input changes it. Drawing is in `map_view`.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use camera::{Camera, CameraController, Rect};
use cards::{Answer, Decks, Inventory, Target};
use data::{Area, CardKind, Condition, Facing, Fixture, GameData, Pose};
use glam::{Vec2, vec2};
use house::{House, HouseError, Location, Pos};
use mobs::{Mob, MobError, MobKind, Motion};
use rooms::Side;
use stats::Stats;

use crate::card_view::{CardContext, CardLayout, Control};
use crate::colors;
use crate::gfx::{Color, FontId, SpriteId, SpriteTable, TILE};
use crate::layout::Layout;
use crate::minimap::{MINIMAP_PAD, Minimap};
use crate::panel_view::PANEL_GAP;
use crate::room_view::RoomView;
use crate::ui::dice::DiceRoll;
use crate::ui::{self, ui_scale};

mod flow;
mod reveal;
mod rules;
mod walk;
use flow::Source;
pub(crate) use flow::{Falling, Lasting, OpenCard};
pub(crate) use reveal::{Opening, Reveal};
use walk::Walk;

/// How much one press of a zoom key, or one notch of the wheel, zooms.
/// How fast the view glides to someone, in world pixels a second: a little faster than
/// anyone walks.
const GLIDE_SPEED: f32 = 1.5 * mobs::SPEED * TILE;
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
    /// Closes whatever is on top.
    Cancel,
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
    House(#[from] HouseError),
    #[error("cannot place a player: {0}")]
    Player(#[from] MobError),
    #[error("there is nobody to play: no characters were chosen")]
    NoCharacters,
}

/// The character being played.
pub(crate) struct PlayerCharacter {
    pub(crate) name: String,
    pub(crate) portrait: SpriteId,
    frames: Vec<(Pose, SpriteId)>,
}

impl PlayerCharacter {
    fn new(character: &data::Character, table: &mut SpriteTable) -> Self {
        let id = &character.id;
        let frames = Facing::ALL
            .into_iter()
            .flat_map(Pose::facing)
            .map(|pose| {
                let name = format!("mobs/{}", pose.sprite_name(id));
                (pose, table.resolve(&name))
            })
            .collect();
        Self {
            name: character.name.clone(),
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

/// One of those playing: who they are and where they are.
pub(crate) struct Member {
    pub(crate) character: PlayerCharacter,
    pub(crate) mob: Mob,
    pub(crate) stats: Stats,
    /// Their outline, their mark on the minimap and the edge of their portrait.
    pub(crate) color: Color,
    pub(crate) inventory: Inventory,
    pub(crate) conditions: Vec<Lasting<Condition>>,
    pub(crate) dead: bool,
    /// The side of the room they are in that they came in by, if they walked in.
    pub(crate) entered_by: Option<Side>,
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
    /// What the rooms and their printed rules are.
    pub(crate) data: GameData,
    pub(crate) font: FontId,
    /// The boards over a blocked door.
    pub(crate) boards: SpriteId,
    /// The death end of a stat track.
    pub(crate) skull: SpriteId,
    /// Points at the present value on a stat track.
    pub(crate) arrow: SpriteId,
    /// The picture of each item card, by its id.
    pub(crate) item_pictures: HashMap<String, SpriteId>,
    pub(crate) house: House,
    pub(crate) views: BTreeMap<(Area, Pos), RoomView>,
    /// In turn order.
    pub(crate) party: Vec<Member>,
    /// Whose turn it is, in `party`.
    pub(crate) active: usize,
    /// How many more rooms the active character may enter this turn.
    pub(crate) moves_left: u32,
    /// The rooms that have to be entered to get the active character to each room.
    reach: HashMap<(Area, Pos), u32>,
    /// In device pixels, when the pointer is over the page.
    pub(crate) cursor: Option<Vec2>,
    /// How far the room just drawn is turned, in clockwise quarter turns.
    pub(crate) turns: u8,
    /// A room being discovered by the active character, if one is.
    pub(crate) reveal: Option<Reveal>,
    /// A room that was drawn for someone to fall into, and has not been put down yet.
    pub(crate) falling: Option<Falling>,
    /// Something to tell the player for a while, and the seconds it has left.
    notice: Option<(String, f32)>,
    camera: CameraController,
    fitted: bool,
    held: HashSet<Key>,
    /// Where the pointer was last, while dragging the map.
    drag: Option<Vec2>,
    /// The left button went down on the minimap and is still held.
    scrubbing: bool,
    pub(crate) decks: Decks,
    /// The deck each room draws from, by its id; none if it has no symbol.
    room_cards: HashMap<String, Option<CardKind>>,
    pub(crate) card: Option<OpenCard>,
    /// Cards still to be shown after the open one.
    queue: VecDeque<Source>,
    pub(crate) dice: Option<DiceRoll>,
    pub(crate) fixtures: HashMap<(Area, Pos), Vec<Lasting<Fixture>>>,
    /// The fixtures already used this turn.
    used_fixtures: HashSet<u32>,
    /// The fixtures that a character has used up their one go at, by id and member.
    spent: HashSet<(u32, usize)>,
    /// A walk that stops at rooms with rules to check, if one is under way.
    walk: Option<Walk>,
    /// What happens at the end of this turn has been dealt with.
    end_rules_done: bool,
    next_id: u32,
    /// The turn ends once nothing is left to deal with.
    turn_over: bool,
    /// The view should move to the active character, who just became so.
    pan_to_active: bool,
    /// Whether the active character has nothing left to move with. The turn then ends
    /// unless there is something in their room only they may use first.
    lingering: bool,
    /// The active character's speed is still to be given.
    grant_due: bool,
    /// Whose stats are held open by a click, as a place in `party`.
    pub(crate) pinned: Option<usize>,
    /// Whose stats show because the pointer is on their portrait or panel.
    peek: Option<usize>,
    /// Someone who was moved, whom the view should glide to once no card is open.
    look: Option<usize>,
}

impl Map {
    /// `chosen` are those playing, as places in `data.characters`; their turns come in a
    /// random order.
    pub fn new(
        data: &GameData,
        table: &mut SpriteTable,
        font: FontId,
        chosen: &[usize],
        rng: &mut fastrand::Rng,
    ) -> Result<Self, MapError> {
        let house = House::new(data, rng)?;
        let shades = colors::party_colors(data, chosen);
        let mut order: Vec<(&data::Character, Color)> = chosen
            .iter()
            .zip(shades)
            .filter_map(|(&index, color)| Some((data.characters.get(index)?, color)))
            .collect();
        if order.is_empty() {
            return Err(MapError::NoCharacters);
        }
        rng.shuffle(&mut order);

        // Everyone starts in the entrance hall.
        let (start_area, start_pos) = house
            .find("entrance_hall")
            .unwrap_or((Area::GroundFloor, Pos::ORIGIN));
        let mut free: Vec<Location> = house.standable_cells(start_area, start_pos).collect();
        rng.shuffle(&mut free);
        let party = order
            .into_iter()
            .map(|(character, color)| {
                let at = free.pop().ok_or(MobError::NowhereToStand)?;
                Ok(Member {
                    character: PlayerCharacter::new(character, table),
                    mob: Mob::new(MobKind::Player, at),
                    stats: Stats::new(&character.stats, &data.stats, rng),
                    color,
                    inventory: Inventory::default(),
                    conditions: Vec::new(),
                    dead: false,
                    entered_by: None,
                })
            })
            .collect::<Result<Vec<_>, MobError>>()?;

        let camera = CameraController::new(Layout::new(&house).content());
        let mut map = Self {
            data: data.clone(),
            font,
            boards: table.resolve("things/blocked_door"),
            skull: table.resolve("icons/skull"),
            arrow: table.resolve("icons/arrow"),
            item_pictures: data
                .all_icons()
                .into_iter()
                .map(|icon| {
                    let sprite = table.resolve(&format!("icons/{}", icon.id));
                    (icon.id, sprite)
                })
                .collect(),
            house,
            views: BTreeMap::new(),
            party,
            active: 0,
            moves_left: 0,
            reach: HashMap::new(),
            cursor: None,
            turns: 0,
            reveal: None,
            falling: None,
            notice: None,
            camera,
            fitted: false,
            held: HashSet::new(),
            drag: None,
            scrubbing: false,
            decks: Decks::new(data, rng),
            room_cards: data
                .rooms
                .iter()
                .map(|room| (room.id.clone(), room.card))
                .collect(),
            card: None,
            queue: VecDeque::new(),
            dice: None,
            fixtures: HashMap::new(),
            used_fixtures: HashSet::new(),
            spent: HashSet::new(),
            walk: None,
            end_rules_done: false,
            next_id: 0,
            turn_over: false,
            pan_to_active: false,
            lingering: false,
            grant_due: false,
            pinned: None,
            peek: None,
            look: None,
        };
        map.add_views(table);
        map.add_all_rules();
        map.begin_turn();
        map.advance(rng);
        Ok(map)
    }

    /// Works out again how far off the rooms are, after the active character or the
    /// house has changed.
    fn refresh_reach(&mut self) {
        let member = self.party.get(self.active);
        self.reach = member.map_or_else(HashMap::new, |member| {
            let extra = |area, pos| self.extra_cost(area, pos);
            self.house.room_costs(member.mob.destination(), extra)
        });
    }

    /// What moving the active character into a placed room would cost, if they have
    /// the speed for it.
    pub(crate) fn move_cost(&self, area: Area, pos: Pos) -> Option<u32> {
        let cost = *self.reach.get(&(area, pos))?;
        (cost <= self.moves_left).then_some(cost)
    }

    /// Looks up the sprites of any room placed since the last call.
    fn add_views(&mut self, table: &mut SpriteTable) {
        for board in self.house.boards() {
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
    pub fn update(&mut self, dt: f32, viewport: Vec2, rng: &mut fastrand::Rng) {
        self.follow(&Layout::new(&self.house));
        if !self.fitted {
            self.camera.fit(viewport);
            self.fitted = true;
        }
        if std::mem::take(&mut self.pan_to_active) {
            // The new turn's view wins over wherever someone was moved to.
            self.look = None;
            self.glide_to_member(self.active);
        }
        let direction: Vec2 = self.held.iter().map(|key| key.direction()).sum();
        self.camera.pan(direction, dt, viewport);
        for member in &mut self.party {
            member.mob.update(&self.house, dt);
        }
        self.wander(dt, rng);
        self.age_notice(dt);
        if let Some(dice) = &mut self.dice {
            dice.update(dt);
        }
        // Once the cards are put away, the view goes to whoever they moved.
        if self.card.is_none()
            && let Some(index) = self.look.take()
        {
            self.glide_to_member(index);
        }
        self.camera.update(dt, viewport);
    }

    /// Lets those left standing drift about their rooms, keeping to cells of their own.
    fn wander(&mut self, dt: f32, rng: &mut fastrand::Rng) {
        for index in 0..self.party.len() {
            // Whoever is discovering a room stays where they are put.
            if self.reveal.is_some() && index == self.active {
                continue;
            }
            let taken = self.taken(index);
            if let Some(member) = self.party.get_mut(index).filter(|member| !member.dead) {
                member.mob.wander(&self.house, dt, &taken, rng);
            }
        }
    }

    /// The cells that those other than the member at `index` are on or heading for.
    fn taken(&self, index: usize) -> HashSet<Location> {
        self.party
            .iter()
            .enumerate()
            .filter(|&(other, member)| other != index && !member.dead)
            .map(|(_, member)| member.mob.destination())
            .collect()
    }

    /// Tells the camera where things are now.
    fn follow(&mut self, layout: &Layout) {
        self.camera.set_content(layout.content());
    }

    pub(crate) fn minimap(&self, viewport: Vec2) -> Minimap {
        Minimap::new(Layout::new(&self.house).content(), viewport)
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
        let carded = self.card.is_some() && self.targeting().is_none();
        self.cursor.filter(|&cursor| {
            !self.scrubbing
                && !carded
                && !minimap.contains(cursor)
                && !self.on_end_turn(cursor, viewport)
                && !self.on_panel(cursor, viewport)
                && self.portrait_at(cursor, viewport).is_none()
        })
    }

    /// Whose stat panel is showing, as a place in `party`.
    pub(crate) fn shown_panel(&self) -> Option<usize> {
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

    /// Centers the view on the member at `index` in `party`.
    /// Sets the view gliding to the member at `index`, if it has anywhere to be seen.
    fn glide_to_member(&mut self, index: usize) {
        let layout = Layout::new(&self.house);
        let member = self.party.get(index);
        if let Some(spot) = member.and_then(|member| Spot::of(&layout, &member.mob)) {
            self.camera.glide_to(spot.center(), GLIDE_SPEED);
        }
    }

    fn look_at(&mut self, index: usize, viewport: Vec2) {
        let layout = Layout::new(&self.house);
        let member = self.party.get(index);
        if let Some(spot) = member.and_then(|member| Spot::of(&layout, &member.mob)) {
            self.camera.center_on(spot.center(), viewport);
        }
    }

    pub fn cursor_moved(&mut self, to: Option<Vec2>, viewport: Vec2) {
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
    }

    pub fn set_dragging(&mut self, dragging: bool) {
        self.drag = self.cursor.filter(|_| dragging);
    }

    /// Zooms about the pointer by `notches` of the wheel; positive is closer.
    pub fn wheel(&mut self, notches: f32, viewport: Vec2) {
        let anchor = self.pointer_on_map(viewport).unwrap_or(viewport / 2.0);
        self.camera
            .zoom_by(WHEEL_ZOOM.powf(notches), anchor, viewport);
    }

    /// `repeat` is set for the presses the system makes while a key is held.
    pub fn key(
        &mut self,
        key: Key,
        pressed: bool,
        repeat: bool,
        viewport: Vec2,
        rng: &mut fastrand::Rng,
    ) {
        if !pressed {
            self.held.remove(&key);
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
            Key::EndTurn if !repeat => self.end_turn(rng),
            Key::EndTurn => {}
            Key::Cancel if !repeat => self.cancel(rng),
            Key::Cancel => {}
            Key::Left | Key::Right | Key::Up | Key::Down => {
                self.held.insert(key);
            }
        }
    }

    /// Closes what is on top: a pick being asked for, then a held panel, then a card
    /// that has been resolved.
    fn cancel(&mut self, rng: &mut fastrand::Rng) {
        match self.targeting() {
            // A room that has been rolled to move has to move, and a fall has to land.
            Some(
                Target::Spot(_)
                | Target::NewRoom(_)
                | Target::Room {
                    optional: false, ..
                },
            ) => {
                return;
            }
            Some(_) => return self.answer(Answer::Cancel, rng),
            None => {}
        }
        if self.pinned.is_some() {
            self.pinned = None;
            self.peek = None;
        } else {
            self.dismiss(rng);
        }
    }

    /// Forgets held keys and buttons, whose release may never arrive.
    pub fn release_all(&mut self) {
        self.held.clear();
        self.drag = None;
        self.scrubbing = false;
    }

    /// Walks the member to `target`, or puts them there if there is no way.
    fn send(&mut self, index: usize, target: Location) {
        let Some(member) = self.party.get_mut(index) else {
            return;
        };
        if !member.mob.go(&self.house, target) {
            tracing::warn!(?target, "no way there");
            member.mob.teleport(target);
        }
    }

    /// Sends whoever's turn it is to a random cell of a placed room.
    fn send_active(&mut self, area: Area, pos: Pos, rng: &mut fastrand::Rng) {
        match self.cell_in(self.active, area, pos, rng) {
            Some(target) => self.send(self.active, target),
            None => tracing::warn!(?area, ?pos, "nowhere to stand in the room"),
        }
    }

    /// The layout of the open card, if it is one that shows.
    pub(crate) fn card_layout(&self, table: &SpriteTable, viewport: Vec2) -> Option<CardLayout> {
        let card = self.card.as_ref()?;
        if self.targeting().is_some() {
            return None;
        }
        let resolution = &card.resolution;
        let member = resolution.member().and_then(|index| self.party.get(index));
        let roller = resolution
            .rolled()
            .and_then(|rolled| self.party.get(rolled.member));
        let picture = resolution.face().icon.as_ref();
        let context = CardContext {
            font: self.font,
            member: member.map(|member| (member.character.name.as_str(), member.color)),
            roller: roller.map(|member| member.character.name.as_str()),
            names: self
                .party
                .iter()
                .map(|member| member.character.name.as_str())
                .collect(),
            picture: picture.and_then(|id| self.item_pictures.get(id).copied()),
            split: card.split,
            settled: self.settled(),
            dice: member
                .map(|member| {
                    resolution
                        .face()
                        .check
                        .iter()
                        .map(|&stat| {
                            let value = member.stats.get(stat).value().unwrap_or(0);
                            (stat, value + member.inventory.extra_dice(stat))
                        })
                        .collect()
                })
                .unwrap_or_default(),
        };
        Some(CardLayout::new(resolution, &context, table, viewport))
    }

    /// A click while a panel shows: on it, on a portrait, or elsewhere while it is held.
    /// Returns whether that was all the click was.
    fn click_panel(&mut self, cursor: Vec2, viewport: Vec2, rng: &mut fastrand::Rng) -> bool {
        if self.on_panel(cursor, viewport)
            && let Some(index) = self.shown_panel()
        {
            if self.pinned != Some(index) {
                self.pinned = Some(index);
                return true;
            }
            let at = cursor / ui_scale(viewport);
            let slots = self.stat_panel(index, viewport);
            let slots = slots.map(|panel| panel.slots).unwrap_or_default();
            let dropped = slots
                .iter()
                .find(|slot| slot.drop.is_some_and(|drop| ui::contains(drop, at)));
            if let Some(slot) = dropped {
                self.drop_item(slot.serial);
            } else if index == self.active
                && let Some(slot) = slots.iter().find(|slot| ui::contains(slot.rect, at))
            {
                self.use_item(slot.serial, rng);
            }
            return true;
        }
        if let Some(index) = self.portrait_at(cursor, viewport) {
            self.pinned = Some(index);
            self.look_at(index, viewport);
            return true;
        }
        let held = self.pinned.take().is_some();
        if held {
            self.peek = None;
        }
        held
    }

    /// A click while a card is open: one of its buttons, or off it to put it away.
    fn click_card(
        &mut self,
        table: &SpriteTable,
        cursor: Vec2,
        viewport: Vec2,
        rng: &mut fastrand::Rng,
    ) {
        let Some(layout) = self.card_layout(table, viewport) else {
            return;
        };
        let at = cursor / ui_scale(viewport);
        // Nothing is pressed by accident while the dice are still going.
        if !self.settled() {
            return;
        }
        match layout.control_at(at) {
            Some(Control::Answer(answer)) => self.answer(answer, rng),
            Some(Control::Share(share)) => {
                if let Some(card) = &mut self.card {
                    card.split = share;
                }
            }
            Some(Control::Continue) => self.dismiss(rng),
            None if !layout.covers(at) => self.dismiss(rng),
            None => {}
        }
    }

    /// Passes a click to whatever is on top under the pointer: a panel, a card, a button,
    /// the minimap or the map. There, it sends whoever's turn it is to the room clicked,
    /// or else starts discovering a room at the empty position clicked (see `reveal`),
    /// which ends their turn. Moving costs speed, and running out of it ends the turn too.
    pub fn click(
        &mut self,
        data: &GameData,
        table: &mut SpriteTable,
        rng: &mut fastrand::Rng,
        viewport: Vec2,
    ) -> Result<(), HouseError> {
        let Some(cursor) = self.cursor else {
            return Ok(());
        };
        if self.click_panel(cursor, viewport, rng) {
            return Ok(());
        }
        let minimap = self.minimap(viewport);
        if minimap.contains(cursor) {
            self.scrubbing = true;
            self.camera.center_on(minimap.world_at(cursor), viewport);
            return Ok(());
        }
        let under = self.camera().screen_to_world(cursor, viewport);
        if self.targeting().is_some() {
            self.pick_target(data, table, under, rng);
            return Ok(());
        }
        if self.card.is_some() {
            self.click_card(table, cursor, viewport, rng);
            return Ok(());
        }
        if self.everyone_dead() {
            return Ok(());
        }
        if self.reveal.is_some() {
            self.click_reveal(under);
            return Ok(());
        }
        if self.walk.is_some() {
            return Ok(());
        }
        if self.on_end_turn(cursor, viewport) {
            self.end_turn(rng);
            return Ok(());
        }
        let at = cursor / ui_scale(viewport);
        let fixture = self.fixture_buttons(viewport).into_iter();
        let mut fixture = fixture.filter(|(_, _, rect)| ui::contains(*rect, at));
        if let Some((id, ..)) = fixture.next() {
            self.use_fixture(id, rng);
            return Ok(());
        }
        let layout = Layout::new(&self.house);
        let Some((area, pos)) = layout.pick(under) else {
            return Ok(());
        };
        if self
            .house
            .board(area)
            .is_some_and(|board| board.room(pos).is_some())
        {
            let Some(cost) = self.move_cost(area, pos) else {
                return Ok(());
            };
            let same = self.room_of(self.active) == Some((area, pos));
            self.moves_left -= cost;
            self.lingering |= self.moves_left == 0;
            self.go_active(area, pos, (!same).then_some((area, pos)), rng);
            if same {
                self.refresh_reach();
            }
            self.advance(rng);
        } else if let Some(opening) = self.opening_at(area, pos) {
            self.begin_reveal(opening, rng);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx::test_bundle;
    use crate::layout::ROOM;
    use house::Link;

    const VIEWPORT: Vec2 = vec2(1600.0, 900.0);

    #[test]
    fn clicking_the_minimap_moves_the_view_and_places_nothing()
    -> Result<(), Box<dyn std::error::Error>> {
        let data: GameData = include_str!("../../../data.toml").parse()?;
        let mut table = SpriteTable::default();
        table.install(&test_bundle(&["white", "missing"]));
        let font = table.resolve_font("gameboy");
        let mut rng = fastrand::Rng::with_seed(5);
        let mut map = Map::new(&data, &mut table, font, &[0, 1, 2], &mut rng)?;
        map.update(0.0, VIEWPORT, &mut rng);
        map.wheel(10.0, VIEWPORT);

        let minimap = map.minimap(VIEWPORT);
        let before = map.camera().center;
        let corner = minimap.rect.min * 2.0 + Vec2::ONE;
        map.cursor_moved(Some(corner), VIEWPORT);
        map.click(&data, &mut table, &mut rng, VIEWPORT)?;
        let after = map.camera().center;
        assert!(after.cmplt(before).all(), "{before} {after}");
        // Pulled in from the corner that was clicked.
        assert!(after.cmpgt(minimap.world_at(corner)).all(), "{after}");
        assert_eq!(map.views.len(), 5);
        Ok(())
    }

    #[test]
    fn holding_on_the_minimap_drags_the_view() -> Result<(), Box<dyn std::error::Error>> {
        let data: GameData = include_str!("../../../data.toml").parse()?;
        let mut table = SpriteTable::default();
        table.install(&test_bundle(&["white", "missing"]));
        let font = table.resolve_font("gameboy");
        let mut rng = fastrand::Rng::with_seed(5);
        let mut map = Map::new(&data, &mut table, font, &[0, 1, 2], &mut rng)?;
        map.update(0.0, VIEWPORT, &mut rng);
        map.wheel(10.0, VIEWPORT);

        let rect = map.minimap(VIEWPORT).rect;
        let left = vec2(rect.min.x, rect.center().y) * 2.0 + Vec2::X;
        let right = vec2(rect.max.x, rect.center().y) * 2.0 - Vec2::X;
        map.cursor_moved(Some(left), VIEWPORT);
        map.click(&data, &mut table, &mut rng, VIEWPORT)?;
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
        let data: GameData = include_str!("../../../data.toml").parse()?;
        let mut table = SpriteTable::default();
        table.install(&test_bundle(&["white", "missing"]));
        let font = table.resolve_font("gameboy");
        let mut rng = fastrand::Rng::with_seed(5);
        let mut map = Map::new(&data, &mut table, font, &[0, 1, 2], &mut rng)?;
        map.update(0.0, VIEWPORT, &mut rng);

        let portraits = map.portraits(VIEWPORT);
        assert_eq!(portraits.len(), 3);
        for (index, min, size) in portraits {
            // Zoomed in, so the camera can get to anyone.
            map.camera.zoom_by(1000.0, VIEWPORT / 2.0, VIEWPORT);
            let on_screen = (min + Vec2::splat(size / 2.0)) * ui_scale(VIEWPORT);
            map.cursor_moved(Some(on_screen), VIEWPORT);
            assert_eq!(map.pointer_on_map(VIEWPORT), None);
            map.click(&data, &mut table, &mut rng, VIEWPORT)?;

            let member = map.party.get(index).ok_or("no such member")?;
            let spot = Spot::of(&Layout::new(&map.house), &member.mob).ok_or("off the map")?;
            let center = map.camera().center;
            assert!(center.abs_diff_eq(spot.center(), 1.0), "{center}");
            assert_eq!(map.active, 0);
            assert_eq!(map.views.len(), 5);
        }
        Ok(())
    }

    /// The room a member is in, or on the way to.
    fn room_of(map: &Map, index: usize) -> Result<(Area, Pos), &'static str> {
        let to = map
            .party
            .get(index)
            .ok_or("no such member")?
            .mob
            .destination();
        Ok((to.area, to.pos))
    }

    /// Lets long enough pass for any walk to finish.
    fn settle(map: &mut Map, rng: &mut fastrand::Rng) {
        for _ in 0..3000 {
            map.update(1.0 / 60.0, VIEWPORT, rng);
        }
    }

    #[test]
    fn everyone_starts_on_a_cell_of_their_own() -> Result<(), Box<dyn std::error::Error>> {
        let data: GameData = include_str!("../../../data.toml").parse()?;
        let mut table = SpriteTable::default();
        table.install(&test_bundle(&["white", "missing"]));
        let font = table.resolve_font("gameboy");
        let mut rng = fastrand::Rng::with_seed(5);
        let everyone: Vec<usize> = (0..data.characters.len()).collect();
        let map = Map::new(&data, &mut table, font, &everyone, &mut rng)?;

        let names: HashSet<&str> = map
            .party
            .iter()
            .map(|m| m.character.name.as_str())
            .collect();
        assert_eq!(names.len(), data.characters.len());
        let cells: HashSet<Location> = map.party.iter().map(|m| m.mob.destination()).collect();
        assert_eq!(cells.len(), data.characters.len());

        let none = Map::new(&data, &mut table, font, &[], &mut rng);
        assert!(matches!(none, Err(MapError::NoCharacters)));
        Ok(())
    }

    #[test]
    fn the_party_wanders_its_rooms_on_cells_of_their_own() -> Result<(), Box<dyn std::error::Error>>
    {
        let data: GameData = include_str!("../../../data.toml").parse()?;
        let mut table = SpriteTable::default();
        table.install(&test_bundle(&["white", "missing"]));
        let font = table.resolve_font("gameboy");
        let mut rng = fastrand::Rng::with_seed(5);
        let everyone: Vec<usize> = (0..data.characters.len()).collect();
        let mut map = Map::new(&data, &mut table, font, &everyone, &mut rng)?;
        let start: Vec<Location> = map.party.iter().map(|m| m.mob.destination()).collect();

        let mut moved = vec![false; start.len()];
        for _ in 0..3600 {
            map.update(1.0 / 60.0, VIEWPORT, &mut rng);
            let now: Vec<Location> = map.party.iter().map(|m| m.mob.destination()).collect();
            assert_eq!(now.iter().collect::<HashSet<_>>().len(), now.len());
            for ((was, is), moved) in start.iter().zip(&now).zip(&mut moved) {
                assert_eq!((is.area, is.pos), (was.area, was.pos));
                *moved |= is != was;
            }
        }
        assert!(moved.iter().all(|&moved| moved), "{moved:?}");
        Ok(())
    }

    #[test]
    fn clicking_a_room_walks_the_active_character_there() -> Result<(), Box<dyn std::error::Error>>
    {
        let data: GameData = include_str!("../../../data.toml").parse()?;
        let mut table = SpriteTable::default();
        table.install(&test_bundle(&["white", "missing"]));
        let font = table.resolve_font("gameboy");
        let mut rng = fastrand::Rng::with_seed(5);
        let mut map = Map::new(&data, &mut table, font, &[0, 1], &mut rng)?;
        map.update(0.0, VIEWPORT, &mut rng);

        for area in [Area::GroundFloor, Area::SecondFloor] {
            map.moves_left = 100;
            let layout = Layout::new(&map.house);
            let column = layout.column(area).ok_or("no column")?;
            let middle = column.origin(Pos::ORIGIN) + Vec2::splat(ROOM / 2.0);
            map.camera.zoom_by(1000.0, VIEWPORT / 2.0, VIEWPORT);
            map.camera.center_on(middle, VIEWPORT);
            let on_screen = map.camera().world_to_screen(middle, VIEWPORT);
            map.cursor_moved(Some(on_screen), VIEWPORT);
            map.click(&data, &mut table, &mut rng, VIEWPORT)?;
            settle(&mut map, &mut rng);
            assert_eq!(room_of(&map, 0)?, (area, Pos::ORIGIN));
            assert_eq!(map.active, 0, "moving with speed to spare keeps the turn");
            assert_eq!(map.views.len(), 5, "nothing was placed");
        }
        Ok(())
    }

    #[test]
    fn placing_rooms_takes_turns_until_the_end() -> Result<(), Box<dyn std::error::Error>> {
        let data: GameData = include_str!("../../../data.toml").parse()?;
        let mut table = SpriteTable::default();
        table.install(&test_bundle(&["white", "missing"]));
        let font = table.resolve_font("gameboy");
        let mut rng = fastrand::Rng::with_seed(5);
        let mut map = Map::new(&data, &mut table, font, &[0, 1, 2], &mut rng)?;
        map.update(0.0, VIEWPORT, &mut rng);
        // Cards move people about, which is not what this is about.
        omens_only(&mut map);
        let mut game: Game = (data, table, rng, map);

        let (mut placed, mut boarded) = (0, 0);
        for _ in 0..500 {
            let Some(opening) = openings(&mut game).into_iter().next() else {
                break;
            };
            let before = game.3.views.len();
            let mover = game.3.active;
            discover(&mut game, opening)?;
            // Whether the room went down or the spot was boarded up, the turn is over.
            assert_eq!(game.3.active, (mover + 1) % 3);
            let board = game.3.house.board(opening.area).ok_or("no board")?;
            if board.is_dead(opening.pos) {
                boarded += 1;
                assert_eq!(game.3.views.len(), before);
            } else {
                placed += 1;
                assert_eq!(game.3.views.len(), before + 1);
                let to = game.3.party[mover].mob.destination();
                assert_eq!((to.area, to.pos), (opening.area, opening.pos));
            }
            // Look at everything again, so the next position is on screen.
            game.3.fitted = false;
            let (_, _, rng, map) = &mut game;
            map.update(0.0, VIEWPORT, rng);
        }
        assert!(placed > 5, "{placed} placed, {boarded} boarded up");
        assert!(openings(&mut game).is_empty());
        let (_, _, rng, map) = &mut game;
        let rooms = (0..3)
            .map(|index| room_of(map, index))
            .collect::<Result<Vec<_>, _>>()?;
        settle(map, rng);
        for (index, room) in rooms.into_iter().enumerate() {
            assert_eq!(room_of(map, index)?, room);
        }
        Ok(())
    }

    fn three_players()
    -> Result<(GameData, SpriteTable, fastrand::Rng, Map), Box<dyn std::error::Error>> {
        let data: GameData = include_str!("../../../data.toml").parse()?;
        let mut table = SpriteTable::default();
        table.install(&test_bundle(&["white", "missing"]));
        let font = table.resolve_font("gameboy");
        let mut rng = fastrand::Rng::with_seed(5);
        let mut map = Map::new(&data, &mut table, font, &[0, 1, 2], &mut rng)?;
        map.update(0.0, VIEWPORT, &mut rng);
        Ok((data, table, rng, map))
    }

    /// Makes every room draw an omen, which does nothing yet, and take away its printed
    /// rules, so that nothing moves anyone about or holds a turn up, and every new room
    /// ends the turn as one with a card does.
    fn omens_only(map: &mut Map) {
        for kind in map.room_cards.values_mut() {
            *kind = Some(CardKind::Omen);
        }
        for room in &mut map.data.rooms {
            room.rules.clear();
        }
        map.fixtures.clear();
    }

    /// Puts the pointer on the middle of a position, with the view moved to show it.
    fn point_at(map: &mut Map, area: Area, pos: Pos) -> Result<(), &'static str> {
        let layout = Layout::new(&map.house);
        let column = layout.column(area).ok_or("no column")?;
        let middle = column.origin(pos) + Vec2::splat(ROOM / 2.0);
        map.camera.zoom_by(1000.0, VIEWPORT / 2.0, VIEWPORT);
        map.camera.center_on(middle, VIEWPORT);
        let on_screen = map.camera().world_to_screen(middle, VIEWPORT);
        map.cursor_moved(Some(on_screen), VIEWPORT);
        Ok(())
    }

    /// A starting room that the active character is not in but can reach.
    fn another_room(map: &Map) -> Result<(Area, u32), &'static str> {
        let (here, _) = room_of(map, map.active)?;
        map.reach
            .iter()
            .filter(|&(&(area, pos), _)| area != here && pos == Pos::ORIGIN)
            .map(|(&(area, _), &cost)| (area, cost))
            .min_by_key(|&(area, cost)| (cost, area as u8))
            .ok_or("nowhere else")
    }

    #[test]
    fn a_turn_starts_with_the_speed_of_whoever_has_it() -> Result<(), Box<dyn std::error::Error>> {
        let (_, _, mut rng, mut map) = three_players()?;
        for _ in 0..4 {
            let speed = map.party[map.active].stats.speed.value();
            assert_eq!(Some(map.moves_left), speed);
            let mover = map.active;
            map.moves_left = 0;
            map.key(Key::EndTurn, true, false, VIEWPORT, &mut rng);
            assert_eq!(map.active, (mover + 1) % 3);
            // Holding the key does not skip anyone else.
            map.key(Key::EndTurn, true, true, VIEWPORT, &mut rng);
            assert_eq!(map.active, (mover + 1) % 3);
        }
        Ok(())
    }

    #[test]
    fn moving_spends_speed_until_the_turn_ends() -> Result<(), Box<dyn std::error::Error>> {
        let (data, mut table, mut rng, mut map) = three_players()?;
        omens_only(&mut map);
        let (area, cost) = another_room(&map)?;
        assert!(cost > 0);
        let start = room_of(&map, 0)?;

        // Too far: nothing happens.
        map.moves_left = cost - 1;
        assert_eq!(map.move_cost(area, Pos::ORIGIN), None);
        point_at(&mut map, area, Pos::ORIGIN)?;
        map.click(&data, &mut table, &mut rng, VIEWPORT)?;
        assert_eq!(room_of(&map, 0)?, start);
        assert_eq!((map.active, map.moves_left), (0, cost - 1));

        // With one to spare, the turn goes on.
        map.moves_left = cost + 1;
        map.click(&data, &mut table, &mut rng, VIEWPORT)?;
        assert_eq!(room_of(&map, 0)?, (area, Pos::ORIGIN));
        assert_eq!((map.active, map.moves_left), (0, 1));
        assert_eq!(map.move_cost(area, Pos::ORIGIN), Some(0));

        // Spending the last of it passes the turn.
        let way_back = *map.reach.get(&start).ok_or("no way back")?;
        map.moves_left = way_back;
        let (back, cost) = (start.0, map.move_cost(start.0, start.1));
        assert_eq!(cost, Some(way_back));
        point_at(&mut map, back, start.1)?;
        map.click(&data, &mut table, &mut rng, VIEWPORT)?;
        assert_eq!(room_of(&map, 0)?, start);
        assert_eq!(map.active, 1);
        assert_eq!(Some(map.moves_left), map.party[1].stats.speed.value());
        Ok(())
    }

    #[test]
    fn a_room_out_of_reach_is_not_revealed() -> Result<(), Box<dyn std::error::Error>> {
        let (data, table, rng, mut map) = three_players()?;
        omens_only(&mut map);
        let mut game: Game = (data, table, rng, map);
        // The nearest is the cheapest, and costs the most the character has to give.
        let all = openings(&mut game);
        let opening = all.first().copied().ok_or("nothing to discover")?;

        game.3.moves_left = opening.cost - 1;
        assert_eq!(game.3.opening_at(opening.area, opening.pos), None);
        spot(&mut game, opening.area, opening.pos)?;
        assert!(game.3.reveal.is_none());
        assert_eq!((game.3.views.len(), game.3.active), (5, 0));

        game.3.moves_left = opening.cost;
        assert!(game.3.opening_at(opening.area, opening.pos).is_some());
        spot(&mut game, opening.area, opening.pos)?;
        assert!(game.3.reveal.is_some());
        Ok(())
    }

    #[test]
    fn nothing_is_drawn_until_the_character_is_beside_the_spot() -> TestResult {
        let mut game = three_players()?;
        omens_only(&mut game.3);
        let all = openings(&mut game);
        // One that takes a walk to a room other than the one they are in.
        let here = game.3.room_of(game.3.active);
        let far = all
            .iter()
            .copied()
            .find(|o| here != Some((o.area, o.from)))
            .ok_or("everything is next door")?;
        let (deck, discard) = (game.3.house.deck_len(), game.3.house.discard_len());
        let speed = game.3.moves_left;
        spot(&mut game, far.area, far.pos)?;

        // Under way: the speed for the walk is spent, the room is not drawn or shown.
        assert!(matches!(game.3.reveal, Some(Reveal::Approach(_))));
        assert_eq!(game.3.moves_left, speed - (far.cost - 1));
        assert_eq!(game.3.room_of(game.3.active), Some((far.area, far.from)));
        assert_eq!(
            game.3.house.deck_len() + game.3.house.discard_len(),
            deck + discard
        );
        frames(&mut game, 1);
        assert!(matches!(game.3.reveal, Some(Reveal::Approach(_))));
        assert_eq!(
            game.3.house.deck_len() + game.3.house.discard_len(),
            deck + discard
        );

        // Once there, one is drawn, but the spot is still empty.
        until(&mut game, turning)?;
        let mob = &game.3.party[game.3.active].mob;
        assert!(mob.is_idle());
        assert_eq!(game.3.room_of(game.3.active), Some((far.area, far.from)));
        let board = game.3.house.board(far.area).ok_or("no board")?;
        assert!(board.is_empty_at(far.pos));
        assert_eq!(game.3.views.len(), 5);
        assert!(game.3.card.is_none());
        assert_eq!(
            game.3.house.deck_len() + game.3.house.discard_len(),
            deck + discard - 1
        );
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
        let Some(Reveal::Turning(held, _)) = &game.3.reveal else {
            return Err("not turning".into());
        };
        assert_eq!((held.area, held.pos), (first.area, first.pos));
        assert_eq!(game.3.views.len(), 5);
        // Nor can the turn be ended with a room in hand.
        let (_, _, rng, map) = &mut game;
        map.key(Key::EndTurn, true, false, VIEWPORT, rng);
        assert!(turning(map));
        assert_eq!(map.active, 0);
        Ok(())
    }

    #[test]
    fn a_drawn_room_only_turns_the_ways_it_fits() -> TestResult {
        let mut game = three_players()?;
        omens_only(&mut game.3);
        let all = openings(&mut game);
        let opening = all.first().copied().ok_or("nothing to discover")?;
        open_onto(&mut game, opening)?;
        let Some(Reveal::Turning(held, tile)) = game.3.reveal.clone() else {
            return Err("not turning".into());
        };
        let fitting = game
            .3
            .house
            .turns_for(&tile, held.area, held.pos, held.entry());
        assert!(fitting.contains(&game.3.turns));
        let (_, _, rng, map) = &mut game;
        for key in [Key::TurnRight, Key::TurnRight, Key::TurnLeft, Key::TurnLeft] {
            map.key(key, true, false, VIEWPORT, rng);
            assert!(fitting.contains(&map.turns), "{} of {fitting:?}", map.turns);
        }
        Ok(())
    }

    #[test]
    fn they_walk_to_a_door_of_the_border_before_a_room_is_drawn() -> TestResult {
        let mut game = three_players()?;
        let all = openings(&mut game);
        let opening = all.first().copied().ok_or("nothing to discover")?;
        open_onto(&mut game, opening)?;
        let at = game.3.party[game.3.active].mob.destination();
        assert_eq!((at.area, at.pos), (opening.area, opening.from));
        assert!(opening.side.door_cells().contains(&(at.col, at.row)));
        Ok(())
    }

    #[test]
    fn the_room_goes_down_at_the_doorway_and_its_card_waits_until_they_are_in() -> TestResult {
        let mut game = three_players()?;
        let all = openings(&mut game);
        let opening = all.first().copied().ok_or("nothing to discover")?;
        let kind = CardKind::Event;
        for deck in game.3.room_cards.values_mut() {
            *deck = Some(kind);
        }
        open_onto(&mut game, opening)?;
        spot(&mut game, opening.area, opening.pos)?;
        assert!(matches!(game.3.reveal, Some(Reveal::Entering { .. })));
        assert_eq!(game.3.views.len(), 5);

        // The room appears when they get to the doorway, and they are not yet in it.
        until(&mut game, |map| map.views.len() == 6)?;
        assert!(game.3.card.is_none());
        let doorway = game
            .3
            .house
            .doorway(opening.area, opening.from, opening.side);
        let mob = &game.3.party[game.3.active].mob;
        assert!(!mob.is_idle() || Some(mob.destination()) != doorway);
        assert_eq!(game.3.moves_left, 0);
        let placed = game
            .3
            .house
            .board(opening.area)
            .and_then(|b| b.room(opening.pos));
        assert!(placed.is_some());

        // Only once they have stepped in is its card shown.
        until(&mut game, |map| map.card.is_some())?;
        let mob = &game.3.party[game.3.active].mob;
        assert!(mob.is_idle());
        let at = mob.destination();
        assert_eq!((at.area, at.pos), (opening.area, opening.pos));
        Ok(())
    }

    #[test]
    fn a_spot_no_room_will_fit_is_boarded_up_and_the_turn_ends() -> TestResult {
        let mut game = three_players()?;
        omens_only(&mut game.3);
        // Use up every room that can go on the ground floor, leaving those that cannot.
        let area = Area::GroundFloor;
        let board = game.3.house.board(area).ok_or("no board")?;
        let pos = *board.openings().first().ok_or("no spot")?;
        let (_, side) = *board.entrances(pos).first().ok_or("no door")?;
        while game
            .3
            .house
            .draw_for(area, pos, side.opposite(), &mut game.2)
            .is_ok()
        {}
        assert!(!game.3.house.ended(), "every room fits the ground floor");

        let all = openings(&mut game);
        let opening = all
            .into_iter()
            .find(|o| o.area == area)
            .ok_or("no spot on the ground floor")?;
        let mover = game.3.active;
        open_onto(&mut game, opening)?;
        // Nothing to turn: the spot is boarded up, and they are told.
        assert!(game.3.reveal.is_none());
        assert!(game.3.notice().is_some());
        assert_eq!(game.3.active, (mover + 1) % 3);
        let board = game.3.house.board(area).ok_or("no board")?;
        assert!(board.is_dead(opening.pos));
        assert_eq!(board.link(opening.from, opening.side), Link::Blocked);
        assert!(board.blocked_doors(opening.from).contains(&opening.side));
        let still = openings(&mut game);
        assert!(!still.iter().any(|o| (o.area, o.pos) == (area, opening.pos)));
        for member in &game.3.party {
            assert!(game.3.house.is_standable(member.mob.destination()));
        }
        Ok(())
    }

    #[test]
    fn the_end_turn_button_ends_the_turn() -> Result<(), Box<dyn std::error::Error>> {
        let (data, mut table, mut rng, mut map) = three_players()?;
        let button = map.end_turn_button(VIEWPORT);
        let middle = (button.min + button.max) / 2.0 * ui_scale(VIEWPORT);
        map.cursor_moved(Some(middle), VIEWPORT);
        assert_eq!(map.pointer_on_map(VIEWPORT), None);
        map.click(&data, &mut table, &mut rng, VIEWPORT)?;
        assert_eq!((map.active, map.views.len()), (1, 5));
        Ok(())
    }

    /// A printed rule of a room, as a fixture that can be put in any room.
    fn rule_of(data: &GameData, room: &str) -> Result<Fixture, &'static str> {
        let room = data
            .rooms
            .iter()
            .find(|r| r.id == room)
            .ok_or("no such room")?;
        room.rules.first().cloned().ok_or("no rule")
    }

    fn put_rule(map: &mut Map, at: (Area, Pos), rule: Fixture) {
        map.next_id += 1;
        let lasting = Lasting {
            id: map.next_id,
            name: "Rule".to_owned(),
            text: String::new(),
            icon: None,
            printed: true,
            rule,
        };
        map.fixtures.entry(at).or_default().push(lasting);
    }

    /// Answers the open card until it is done and put away.
    fn resolve(game: &mut Game) -> TestResult {
        for _ in 0..20 {
            let (_, _, rng, map) = &mut *game;
            let Some(card) = &map.card else {
                return Ok(());
            };
            match card.resolution.step().clone() {
                cards::Step::Roll { .. } => map.answer(Answer::Roll, rng),
                cards::Step::Offer => map.answer(Answer::Accept, rng),
                cards::Step::Done => {
                    wait(game);
                    let (_, _, rng, map) = &mut *game;
                    map.dismiss(rng);
                }
                other => return Err(format!("cannot answer {other:?}").into()),
            }
        }
        Err("the card never went away".into())
    }

    #[test]
    fn everyone_starts_in_the_entrance_hall() -> TestResult {
        let game = three_players()?;
        let hall = game
            .3
            .house
            .find("entrance_hall")
            .ok_or("no entrance hall")?;
        for index in 0..3 {
            assert_eq!(game.3.room_of(index), Some(hall));
        }
        Ok(())
    }

    #[test]
    fn the_start_rooms_come_with_their_printed_rules() -> TestResult {
        let mut game = three_players()?;
        // The entrance has none, but a room that has some gets them as it goes down.
        assert!(game.3.fixtures.is_empty());
        let larder = rule_of(&game.0, "larder")?;
        assert_eq!(larder.trigger, Some(data::Trigger::EndTurn));
        assert_eq!(larder.limit, Some(data::Limit::OncePerCharacter));
        let at = (Area::GroundFloor, Pos::ORIGIN);
        put_rule(&mut game.3, at, larder);
        let fixture = &game.3.fixtures[&at][0];
        assert!(game.3.in_force(fixture, 0));
        Ok(())
    }

    #[test]
    fn a_rule_for_the_end_of_a_turn_gives_each_character_one_go() -> TestResult {
        let mut game = three_players()?;
        let rule = rule_of(&game.0, "larder")?;
        let hall = game.3.room_of(0).ok_or("nowhere")?;
        put_rule(&mut game.3, hall, rule);
        for round in 0..2 {
            for who in 0..3 {
                assert_eq!(game.3.active, who);
                let before = game.3.party[who].stats.might.level();
                let (_, _, rng, map) = &mut game;
                map.key(Key::EndTurn, true, false, VIEWPORT, rng);
                if round == 0 {
                    assert!(game.3.card.is_some(), "round {round} member {who}");
                    assert_eq!(game.3.active, who, "the turn waits for the rule");
                    resolve(&mut game)?;
                    let after = game.3.party[who].stats.might.level();
                    assert!(after > before, "{before:?} -> {after:?}");
                } else {
                    assert!(game.3.card.is_none(), "round {round} member {who}");
                    assert_eq!(game.3.party[who].stats.might.level(), before);
                }
                assert_eq!(game.3.active, (who + 1) % 3);
            }
        }
        Ok(())
    }

    /// Everyone is in the entrance hall; the upper landing is the other way.
    fn walk_to_the_landing(game: &mut Game) -> TestResult {
        game.3.moves_left = 100;
        game.3.refresh_reach();
        point_at(&mut game.3, Area::SecondFloor, Pos::ORIGIN)?;
        let (data, table, rng, map) = game;
        map.click(data, table, rng, VIEWPORT)?;
        Ok(())
    }

    #[test]
    fn a_rule_for_leaving_a_room_stops_the_walk_until_it_is_dealt_with() -> TestResult {
        let mut game = three_players()?;
        let rule = rule_of(&game.0, "junk_room")?;
        assert_eq!(rule.trigger, Some(data::Trigger::Exit));
        let foyer = (Area::GroundFloor, Pos { x: 0, y: -1 });
        put_rule(&mut game.3, foyer, rule);
        walk_to_the_landing(&mut game)?;
        assert!(game.3.walk.is_some());

        // They get as far as the foyer, and wait there for the check.
        until(&mut game, |map| map.card.is_some())?;
        assert_eq!(game.3.room_of(0), Some(foyer));
        assert!(game.3.party[0].mob.is_idle());
        resolve(&mut game)?;

        // And then go on.
        until(&mut game, |map| {
            map.walk.is_none() && map.party[0].mob.is_idle()
        })?;
        assert_eq!(game.3.room_of(0), Some((Area::SecondFloor, Pos::ORIGIN)));
        Ok(())
    }

    #[test]
    fn failing_to_cross_a_room_ends_the_walk_in_it() -> TestResult {
        let mut game = three_players()?;
        let mut rule = rule_of(&game.0, "chasm")?;
        assert_eq!(rule.trigger, Some(data::Trigger::Cross));
        // Nobody can make this.
        rule.outcomes[0].at_least = 99;
        let foyer = (Area::GroundFloor, Pos { x: 0, y: -1 });
        put_rule(&mut game.3, foyer, rule);
        walk_to_the_landing(&mut game)?;
        until(&mut game, |map| map.card.is_some())?;
        resolve(&mut game)?;
        until(&mut game, |map| map.walk.is_none())?;
        assert_eq!(game.3.room_of(0), Some(foyer));
        // The moving is over, so the turn passes, with them where they stopped.
        assert_eq!(game.3.active, 1);
        assert_eq!(game.3.room_of(0), Some(foyer));
        Ok(())
    }

    #[test]
    fn a_room_without_a_symbol_does_not_end_the_moving() -> TestResult {
        let mut game = three_players()?;
        omens_only(&mut game.3);
        game.3.room_cards.clear();
        let opening = openings(&mut game)
            .first()
            .copied()
            .ok_or("nothing to discover")?;
        let mover = game.3.active;
        discover(&mut game, opening)?;
        let placed = game
            .3
            .house
            .board(opening.area)
            .and_then(|b| b.room(opening.pos));
        assert!(placed.is_some());
        assert_eq!(game.3.active, mover);
        assert!(game.3.moves_left > 0, "{} left", game.3.moves_left);
        assert!(game.3.card.is_none());
        Ok(())
    }

    #[test]
    fn an_omen_room_draws_nothing_yet_and_ends_the_moving() -> TestResult {
        let mut game = three_players()?;
        omens_only(&mut game.3);
        let (events, items) = (
            game.3.decks.len(CardKind::Event),
            game.3.decks.len(CardKind::Item),
        );
        let opening = openings(&mut game)
            .first()
            .copied()
            .ok_or("nothing to discover")?;
        let mover = game.3.active;
        discover(&mut game, opening)?;
        assert!(
            game.3
                .house
                .board(opening.area)
                .and_then(|b| b.room(opening.pos))
                .is_some()
        );
        assert!(game.3.card.is_none());
        assert_eq!(game.3.active, (mover + 1) % 3);
        assert_eq!(game.3.decks.len(CardKind::Event), events);
        assert_eq!(game.3.decks.len(CardKind::Item), items);
        Ok(())
    }

    /// Puts the mystic elevator next to the hall, with whatever is rolled sending it to
    /// `areas`, and the first player in it with its card about to be used. Returns where
    /// it is.
    fn elevator_to(
        game: &mut Game,
        areas: Vec<Area>,
    ) -> Result<(Area, Pos), Box<dyn std::error::Error>> {
        elevator_doing(game, data::Effect::MoveRoom { areas })
    }

    /// As [`elevator_to`], with whatever is rolled doing `effect` instead.
    fn elevator_doing(
        game: &mut Game,
        effect: data::Effect,
    ) -> Result<(Area, Pos), Box<dyn std::error::Error>> {
        let (data, table, rng, map) = game;
        let elevator = house::Tile {
            room: "mystic_elevator".into(),
            name: "Mystic Elevator".into(),
            areas: vec![Area::GroundFloor, Area::SecondFloor, Area::Basement],
            doors: rooms::room_doors(data, "mystic_elevator")?,
        };
        let hall = (Area::GroundFloor, Pos::ORIGIN);
        let (entry, pos) = (Side::West, Pos::ORIGIN.neighbor(Side::East));
        let turns = *map
            .house
            .turns_for(&elevator, hall.0, pos, entry)
            .first()
            .ok_or("does not fit")?;
        let placement = house::Placement {
            area: hall.0,
            pos,
            turns,
        };
        map.house.place(data, &elevator, placement, entry, rng)?;
        map.add_views(table);
        map.add_rules(hall.0, pos);
        let here = (hall.0, pos);
        assert_eq!(map.fixtures[&here].len(), 1);
        if let Some(fixtures) = map.fixtures.get_mut(&here) {
            fixtures[0].rule.outcomes = vec![data::Outcome {
                at_least: 0,
                effects: vec![effect],
                text: None,
            }];
        }
        let cell = map.cell_in(0, here.0, here.1, rng).ok_or("no cell")?;
        map.party[0].mob.teleport(cell);
        let id = map.fixtures[&here][0].id;
        map.use_fixture(id, rng);
        assert!(map.card.is_some());
        Ok(here)
    }

    #[test]
    fn the_mystic_elevator_takes_whoever_is_in_it_to_a_place_that_is_picked() -> TestResult {
        let mut game = three_players()?;
        // Whatever is rolled, it goes to the upper floor.
        let here = elevator_to(&mut game, vec![Area::SecondFloor])?;
        let (data, table, rng, map) = &mut game;
        map.answer(Answer::Roll, rng);
        assert!(matches!(map.targeting(), Some(cards::Target::Spot(_))));
        let spots = map.house.spots_for(here, &[Area::SecondFloor]);
        let &(area, spot, _) = spots.first().ok_or("nowhere to go")?;
        point_at(map, area, spot)?;
        map.click(data, table, rng, VIEWPORT)?;
        assert_eq!(map.house.find("mystic_elevator"), Some((area, spot)));
        assert!(
            map.house
                .board(here.0)
                .and_then(|b| b.room(here.1))
                .is_none()
        );
        assert_eq!(map.room_of(0), Some((area, spot)));
        assert!(!map.fixtures.contains_key(&here));
        assert_eq!(map.fixtures[&(area, spot)].len(), 1);
        assert!(map.house.is_standable(map.party[0].mob.destination()));
        Ok(())
    }

    #[test]
    fn a_rolled_elevator_cannot_be_cancelled_and_shows_its_roll_meanwhile() -> TestResult {
        let mut game = three_players()?;
        elevator_to(&mut game, vec![Area::SecondFloor])?;
        let (_, _, rng, map) = &mut game;
        map.answer(Answer::Roll, rng);
        map.key(Key::Cancel, true, false, VIEWPORT, rng);
        assert!(matches!(map.targeting(), Some(cards::Target::Spot(_))));
        // The dice are kept to show beside the pick, with what they came to.
        assert!(map.dice.is_some());
        let resolution = &map.card.as_ref().ok_or("no card")?.resolution;
        let said = crate::card_view::target_context(resolution, Some("Pat"));
        assert!(said.is_some_and(|said| said.starts_with("Pat rolled ")));
        Ok(())
    }

    #[test]
    fn an_elevator_with_nowhere_to_go_stays_put_and_says_so() -> TestResult {
        let mut game = three_players()?;
        let here = elevator_to(&mut game, Vec::new())?;
        let (_, _, rng, map) = &mut game;
        map.answer(Answer::Roll, rng);
        assert_eq!(map.targeting(), None);
        let resolution = &map.card.as_ref().ok_or("card put away")?.resolution;
        assert!(resolution.is_done());
        assert!(!resolution.is_cancelled());
        assert_eq!(resolution.notes(), ["Nowhere for it to go"]);
        assert_eq!(map.house.find("mystic_elevator"), Some(here));
        Ok(())
    }

    #[test]
    fn the_view_glides_to_whoever_a_card_moved_once_it_is_put_away() -> TestResult {
        let mut game = three_players()?;
        let (_, _, rng, map) = &mut game;
        map.update(0.0, VIEWPORT, rng);
        map.camera.zoom_by(4.0, VIEWPORT / 2.0, VIEWPORT);
        fall_into_basement(&mut game)?;
        let (_, _, rng, map) = &mut game;
        let layout = Layout::new(&map.house);
        let goal = Spot::of(&layout, &map.party[0].mob)
            .ok_or("not on the board")?
            .center();
        let mut far = map.camera().center.distance(goal);
        assert!(far > 100.0, "{far}");
        // Not at once, but steadily.
        map.update(0.1, VIEWPORT, rng);
        let step = map.camera().center.distance(goal);
        assert!(step < far && step > 0.0, "{step} {far}");
        for _ in 0..600 {
            map.update(0.1, VIEWPORT, rng);
            let now = map.camera().center.distance(goal);
            assert!(now <= far + 1e-3, "{now} {far}");
            far = now;
        }
        assert!(far < 1.0, "{far}");
        Ok(())
    }

    #[test]
    fn a_death_is_announced_on_the_status_line_for_a_while() -> TestResult {
        let mut game = three_players()?;
        let (_, _, rng, map) = &mut game;
        map.party[1].stats.might.adjust(-100);
        let name = map.party[1].character.name.clone();
        map.bury();
        assert!(map.party[1].dead);
        let said = map.notice().ok_or("no notice")?;
        assert!(said.starts_with(&format!("{name} has died: ")), "{said}");
        // It goes some time after.
        map.update(100.0, VIEWPORT, rng);
        assert_eq!(map.notice(), None);
        Ok(())
    }

    /// The first player falls from the elevator's room into a new one that they put in
    /// the first place that is lit. Returns where it went, with the card put away.
    fn fall_into_basement(game: &mut Game) -> Result<(Area, Pos), Box<dyn std::error::Error>> {
        elevator_doing(
            game,
            data::Effect::Fall {
                area: Area::Basement,
            },
        )?;
        let (data, table, rng, map) = game;
        map.answer(Answer::Roll, rng);
        assert_eq!(
            map.targeting(),
            Some(cards::Target::NewRoom(Area::Basement))
        );
        let tile = map.falling.clone().ok_or("nothing drawn")?.tile;
        let spots = map.house.spots_in(&tile, Area::Basement);
        let &(spot, _) = spots.first().ok_or("nowhere to put it")?;
        point_at(map, Area::Basement, spot)?;
        map.click(data, table, rng, VIEWPORT)?;
        let card = map.card.as_ref().ok_or("no card")?;
        assert!(card.resolution.is_done());
        // The new room may have a card of its own and rules for when the turn ends, which
        // are not what is looked at here.
        map.queue.clear();
        map.lingering = false;
        map.moves_left = 3;
        for _ in 0..100 {
            map.update(0.1, VIEWPORT, rng);
        }
        map.dismiss(rng);
        assert!(map.card.is_none());
        Ok((Area::Basement, spot))
    }

    #[test]
    fn falling_puts_the_drawn_room_where_the_player_picks_and_the_faller_in_it() -> TestResult {
        let mut game = three_players()?;
        let before = game
            .3
            .house
            .board(Area::Basement)
            .map_or(0, |b| b.rooms().count());
        let (area, spot) = fall_into_basement(&mut game)?;
        let map = &game.3;
        let after = map
            .house
            .board(Area::Basement)
            .map_or(0, |b| b.rooms().count());
        assert_eq!(after, before + 1);
        assert_eq!(map.room_of(0), Some((area, spot)));
        assert!(map.falling.is_none());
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
        let (data, table, rng, map) = &mut game;
        map.answer(Answer::Roll, rng);
        map.key(Key::Cancel, true, false, VIEWPORT, rng);
        assert_eq!(
            map.targeting(),
            Some(cards::Target::NewRoom(Area::Basement))
        );
        // Not a place it fits: nothing happens.
        let rooms = map
            .house
            .board(Area::Basement)
            .map_or(0, |b| b.rooms().count());
        point_at(map, Area::Basement, Pos::ORIGIN)?;
        map.click(data, table, rng, VIEWPORT)?;
        assert!(map.falling.is_some());
        let now = map
            .house
            .board(Area::Basement)
            .map_or(0, |b| b.rooms().count());
        assert_eq!(now, rooms);
        // The room can be turned only to ways that fit.
        map.key(Key::TurnRight, true, false, VIEWPORT, rng);
        let fitting = {
            let tile = &map.falling.as_ref().ok_or("gone")?.tile;
            map.house
                .board(Area::Basement)
                .map(|board| board.openings())
                .unwrap_or_default()
                .into_iter()
                .flat_map(|pos| map.house.fitting_turns(tile, Area::Basement, pos))
                .collect::<Vec<u8>>()
        };
        let after = map.falling.as_ref().map(|falling| falling.turns);
        assert!(after.is_some_and(|turns| fitting.contains(&turns)));
        Ok(())
    }

    #[test]
    fn with_no_room_left_to_draw_a_room_in_play_is_picked_to_fall_to() -> TestResult {
        let mut game = three_players()?;
        // Use up every room that could be drawn for the basement.
        while game
            .3
            .house
            .draw_anywhere(Area::Basement, &mut game.2)
            .is_some()
        {}
        elevator_doing(
            &mut game,
            data::Effect::Fall {
                area: Area::Basement,
            },
        )?;
        let (data, table, rng, map) = &mut game;
        map.answer(Answer::Roll, rng);
        let basement = cards::Target::Room {
            area: Some(Area::Basement),
            optional: false,
        };
        assert_eq!(map.targeting(), Some(basement));
        map.key(Key::Cancel, true, false, VIEWPORT, rng);
        assert!(map.targeting().is_some());
        let landing = (Area::Basement, Pos::ORIGIN);
        point_at(map, landing.0, landing.1)?;
        map.click(data, table, rng, VIEWPORT)?;
        assert_eq!(map.room_of(0), Some(landing));
        Ok(())
    }

    #[test]
    fn hovering_any_portrait_shows_stats_on_screen() -> Result<(), Box<dyn std::error::Error>> {
        let data: GameData = include_str!("../../../data.toml").parse()?;
        let mut table = SpriteTable::default();
        table.install(&test_bundle(&["white", "missing"]));
        let font = table.resolve_font("gameboy");
        let mut rng = fastrand::Rng::with_seed(5);
        let everyone: Vec<usize> = (0..data.characters.len()).collect();
        let mut map = Map::new(&data, &mut table, font, &everyone, &mut rng)?;
        map.update(0.0, VIEWPORT, &mut rng);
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

    type Game = (GameData, SpriteTable, fastrand::Rng, Map);
    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn click_at(game: &mut Game, at: Vec2) -> Result<(), HouseError> {
        let (data, table, rng, map) = game;
        map.cursor_moved(Some(at * ui_scale(VIEWPORT)), VIEWPORT);
        map.click(data, table, rng, VIEWPORT)
    }

    fn click_middle(game: &mut Game, rect: Rect) -> Result<(), HouseError> {
        click_at(game, (rect.min + rect.max) / 2.0)
    }

    fn escape(game: &mut Game) {
        let (_, _, rng, map) = game;
        map.key(Key::Cancel, true, false, VIEWPORT, rng);
    }

    /// Lets the dice come to rest.
    fn wait(game: &mut Game) {
        let (_, _, rng, map) = game;
        map.update(1.0, VIEWPORT, rng);
    }

    /// Clicks the card's button for `control`.
    fn press(game: &mut Game, control: Control) -> Result<(), Box<dyn std::error::Error>> {
        wait(game);
        let layout = game.3.card_layout(&game.1, VIEWPORT).ok_or("no card")?;
        let button = layout.buttons.iter().find(|(_, c)| *c == control);
        let rect = button.ok_or("no such button")?.0.rect;
        click_middle(game, rect)?;
        Ok(())
    }

    /// Runs the game for `count` frames, as it is every frame.
    fn frames(game: &mut Game, count: usize) {
        let (data, table, rng, map) = game;
        for _ in 0..count {
            map.update(1.0 / 60.0, VIEWPORT, rng);
            map.step_reveal(data, table, VIEWPORT, rng);
        }
    }

    /// Runs frames until `done`, which has to happen within a minute.
    fn until(game: &mut Game, done: impl Fn(&Map) -> bool) -> TestResult {
        for _ in 0..3600 {
            if done(&game.3) {
                return Ok(());
            }
            frames(game, 1);
        }
        Err("it never happened".into())
    }

    fn turning(map: &Map) -> bool {
        matches!(map.reveal, Some(Reveal::Turning(..)))
    }

    /// Where the active character could discover a room, with plenty of speed, in a
    /// fixed order.
    fn openings(game: &mut Game) -> Vec<Opening> {
        let map = &mut game.3;
        map.moves_left = 100;
        map.refresh_reach();
        let mut openings = map.openings();
        openings.sort_by_key(|o| (o.area as u8, o.pos, o.cost));
        openings
    }

    /// Clicks the position.
    fn spot(game: &mut Game, area: Area, pos: Pos) -> TestResult {
        let (data, table, rng, map) = game;
        point_at(map, area, pos)?;
        map.click(data, table, rng, VIEWPORT)?;
        Ok(())
    }

    /// Clicks the opening, and goes on until a room has been drawn for it and is being
    /// turned, or the position has been boarded up.
    fn open_onto(game: &mut Game, opening: Opening) -> TestResult {
        spot(game, opening.area, opening.pos)?;
        until(game, |map| turning(map) || map.reveal.is_none())
    }

    /// Discovers a room at the opening: draws, turns it a little, puts it down and steps
    /// in, or boards the position up if nothing fits. Stops once the reveal is over.
    fn discover(game: &mut Game, opening: Opening) -> TestResult {
        open_onto(game, opening)?;
        if turning(&game.3) {
            let (_, _, rng, map) = &mut *game;
            for _ in 0..rng.u8(0..4) {
                map.key(Key::TurnRight, true, false, VIEWPORT, rng);
            }
            spot(game, opening.area, opening.pos)?;
        }
        until(game, |map| map.reveal.is_none())
    }

    /// Discovers a room somewhere, so that the active character draws `card` for it.
    fn reveal(game: &mut Game, card: &str) -> TestResult {
        let kind = match game.0.card(card).ok_or("no such card")? {
            data::Card::Event { .. } => CardKind::Event,
            data::Card::Item { .. } => CardKind::Item,
        };
        for deck in game.3.room_cards.values_mut() {
            *deck = Some(kind);
        }
        assert!(game.3.decks.stack(card));
        // Somewhere there is a room that fits.
        let all = openings(game);
        let opening = all.first().copied().ok_or("nothing to reveal")?;
        open_onto(game, opening)?;
        assert!(turning(&game.3));
        spot(game, opening.area, opening.pos)?;
        until(game, |map| map.card.is_some())
    }

    /// Gives the member an item, as if they had found it.
    fn give(game: &mut Game, member: usize, card: &str) -> Result<u32, &'static str> {
        let (data, _, _, map) = game;
        let item = data.card(card).and_then(cards::Item::from_card);
        let item = item.ok_or("not an item")?;
        let member = map.party.get_mut(member).ok_or("no such member")?;
        member.inventory.add(item, &mut member.stats);
        let held = member.inventory.items().last();
        held.map(cards::Item::serial).ok_or("nothing held")
    }

    fn pin(game: &mut Game, index: usize) -> TestResult {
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
        reveal(&mut game, "rats_in_the_walls")?;
        assert_eq!(game.3.views.len(), 6);
        assert!(game.3.card.is_some());
        assert_eq!(game.3.active, 0);

        // Nothing gets past it before it is rolled.
        escape(&mut game);
        click_at(&mut game, vec2(5.0, 440.0))?;
        let (_, _, rng, map) = &mut game;
        map.key(Key::EndTurn, true, false, VIEWPORT, rng);
        assert!(map.card.is_some());
        assert_eq!(map.active, 0);

        press(&mut game, Control::Answer(Answer::Roll))?;
        assert!(game.3.dice.is_some(), "the dice show");
        let card = game.3.card.as_ref().ok_or("no card")?;
        assert!(card.resolution.rolled().is_some());
        if matches!(card.resolution.step(), cards::Step::Split { amount: 2, .. }) {
            press(&mut game, Control::Share(1))?;
            press(&mut game, Control::Answer(Answer::Split(1)))?;
        }
        wait(&mut game);
        escape(&mut game);
        assert!(game.3.card.is_none());
        assert_eq!(game.3.active, 1);
        Ok(())
    }

    #[test]
    fn clicking_off_a_resolved_card_puts_it_away() -> TestResult {
        let mut game = three_players()?;
        let knowledge = game.3.party[0].stats.knowledge.level();
        reveal(&mut game, "family_likeness")?;
        assert_eq!(game.3.party[0].stats.knowledge.level(), knowledge + 1);
        assert_eq!(game.3.active, 0);
        click_at(&mut game, vec2(5.0, 440.0))?;
        assert!(game.3.card.is_none());
        assert_eq!(game.3.active, 1);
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
        let rooms = game.3.views.len();
        click_at(&mut game, vec2(5.0, 440.0))?;
        assert_eq!(game.3.shown_panel(), None);
        assert_eq!((game.3.views.len(), game.3.active), (rooms, 0));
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
    fn a_held_item_is_used_from_the_panel() -> TestResult {
        let mut game = three_players()?;
        give(&mut game, 0, "field_dressing")?;
        let healthy = game.3.party[0].stats.might.level();
        game.3.party[0].stats.might.adjust(-2);
        pin(&mut game, 0)?;
        let panel = game.3.stat_panel(0, VIEWPORT).ok_or("no panel")?;
        click_middle(&mut game, panel.slots[0].rect)?;
        assert_eq!(game.3.party[0].stats.might.level(), healthy);
        assert!(game.3.party[0].inventory.items().is_empty());
        assert!(game.3.card.is_some(), "what it did is shown");
        escape(&mut game);
        assert_eq!((game.3.card.is_none(), game.3.active), (true, 0));
        Ok(())
    }

    #[test]
    fn a_held_item_can_be_dropped_on_its_holders_turn() -> TestResult {
        let mut game = three_players()?;
        give(&mut game, 0, "iron_charm")?;
        give(&mut game, 0, "grinning_mask")?;
        pin(&mut game, 0)?;
        let panel = game.3.stat_panel(0, VIEWPORT).ok_or("no panel")?;
        assert!(panel.slots[1].drop.is_none(), "cursed");
        click_middle(&mut game, panel.slots[0].drop.ok_or("no way to drop")?)?;
        let items = game.3.party[0].inventory.items();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "grinning_mask");
        Ok(())
    }

    #[test]
    fn the_skeleton_key_opens_a_door_that_is_clicked() -> TestResult {
        let mut game = three_players()?;
        // Build until someone stands in a room with a door into a wall.
        omens_only(&mut game.3);
        let blocked = |map: &Map| {
            let room = map.room_of(map.active);
            room.is_some_and(|(area, pos)| !map.house.openable_doors(area, pos).is_empty())
        };
        for _ in 0..40 {
            if blocked(&game.3) {
                break;
            }
            let all = openings(&mut game);
            let (_, _, rng, map) = &mut game;
            let opening = rng.choice(all).ok_or("nothing to discover")?;
            map.fitted = false;
            map.update(0.0, VIEWPORT, rng);
            discover(&mut game, opening)?;
            // Everyone takes a turn in their new room before the next is built.
            for _ in 0..3 {
                if blocked(&game.3) {
                    break;
                }
                let (_, _, rng, map) = &mut game;
                map.key(Key::EndTurn, true, false, VIEWPORT, rng);
            }
        }
        assert!(blocked(&game.3), "no blocked door turned up");
        settle(&mut game.3, &mut fastrand::Rng::with_seed(1));

        let active = game.3.active;
        give(&mut game, active, "skeleton_key")?;
        let here = game.3.room_of(active).ok_or("nowhere")?;
        let before = game.3.house.openable_doors(here.0, here.1);
        pin(&mut game, active)?;
        let panel = game.3.stat_panel(active, VIEWPORT).ok_or("no panel")?;
        click_middle(&mut game, panel.slots[0].rect)?;
        assert_eq!(game.3.targeting(), Some(cards::Target::Doorway));

        // Backing out keeps the key.
        escape(&mut game);
        assert!(game.3.card.is_none());
        assert_eq!(game.3.party[active].inventory.items().len(), 1);

        pin(&mut game, active)?;
        click_middle(&mut game, panel.slots[0].rect)?;
        let (side, doorway) = *game.3.doorways(here).first().ok_or("no doorway")?;
        let middle = (doorway.min + doorway.max) / 2.0;
        game.3.camera.center_on(middle, VIEWPORT);
        let on_screen = game.3.camera().world_to_screen(middle, VIEWPORT);
        click_at(&mut game, on_screen / ui_scale(VIEWPORT))?;
        let after = game.3.house.openable_doors(here.0, here.1);
        assert_eq!(after.len(), before.len() - 1);
        assert!(!after.contains(&side));
        assert!(game.3.card.is_none());
        assert!(game.3.party[active].inventory.items().is_empty());
        for member in &game.3.party {
            assert!(game.3.house.is_standable(member.mob.destination()));
        }
        Ok(())
    }

    #[test]
    fn whoever_reveals_a_room_has_first_use_of_what_it_leaves() -> TestResult {
        let mut game = three_players()?;
        reveal(&mut game, "candle_shrine")?;
        escape(&mut game);
        // Their moving is over, but their turn is not.
        assert_eq!(game.3.active, 0);
        assert_eq!(game.3.moves_left, 0);
        let buttons = game.3.fixture_buttons(VIEWPORT);
        let [(_, _, rect)] = &buttons[..] else {
            return Err("one button".into());
        };
        let sanity = game.3.party[0].stats.sanity.level();
        click_middle(&mut game, *rect)?;
        assert_eq!(game.3.party[0].stats.sanity.level(), sanity + 1);
        assert!(game.3.fixture_buttons(VIEWPORT).is_empty());
        // Praying takes the rest of the turn.
        escape(&mut game);
        assert_eq!(game.3.active, 1);
        Ok(())
    }

    #[test]
    fn the_turn_can_be_ended_without_using_what_a_room_leaves() -> TestResult {
        let mut game = three_players()?;
        reveal(&mut game, "candle_shrine")?;
        escape(&mut game);
        assert_eq!(game.3.active, 0);
        {
            let (_, _, rng, map) = &mut game;
            map.key(Key::EndTurn, true, false, VIEWPORT, rng);
        }
        assert_eq!(game.3.active, 1);
        // It is still there for them when it comes round.
        for _ in 0..2 {
            let (_, _, rng, map) = &mut game;
            map.key(Key::EndTurn, true, false, VIEWPORT, rng);
        }
        assert_eq!(game.3.active, 0);
        assert_eq!(game.3.fixture_buttons(VIEWPORT).len(), 1);
        Ok(())
    }

    #[test]
    fn a_condition_is_checked_when_its_holders_turn_comes() -> TestResult {
        let mut game = three_players()?;
        reveal(&mut game, "clinging_silk")?;
        escape(&mut game);
        assert_eq!(game.3.party[0].conditions.len(), 1);
        for _ in 0..2 {
            let (_, _, rng, map) = &mut game;
            map.key(Key::EndTurn, true, false, VIEWPORT, rng);
        }
        assert_eq!(game.3.active, 0);
        assert!(game.3.card.is_some());
        assert_eq!(game.3.moves_left, 0, "not before the check");
        press(&mut game, Control::Answer(Answer::Roll))?;
        wait(&mut game);
        escape(&mut game);
        let member = &game.3.party[0];
        let speed = member.stats.speed.value().ok_or("dead")?;
        let expected = if member.conditions.is_empty() {
            speed
        } else {
            0
        };
        assert_eq!(game.3.moves_left, expected);
        Ok(())
    }

    #[test]
    fn the_dead_are_passed_over() -> TestResult {
        let mut game = three_players()?;
        give(&mut game, 1, "iron_charm")?;
        game.3.party[1].stats.sanity.adjust(-100);
        game.3.bury();
        assert!(game.3.party[1].dead);
        assert_eq!(game.3.party[1].inventory.items().len(), 1);
        for expected in [2, 0, 2] {
            let (_, _, rng, map) = &mut game;
            map.key(Key::EndTurn, true, false, VIEWPORT, rng);
            assert_eq!(map.active, expected);
        }
        // Their stats can still be looked at.
        pin(&mut game, 1)?;
        Ok(())
    }

    #[test]
    fn dying_on_your_own_turn_ends_it() -> TestResult {
        let mut game = three_players()?;
        game.3.party[0].stats.sanity.adjust(-100);
        game.3.party[0].stats.sanity.adjust(1);
        reveal(&mut game, "children_laughing")?;
        assert!(game.3.party[0].dead);
        escape(&mut game);
        assert_eq!(game.3.active, 1);
        Ok(())
    }

    #[test]
    fn the_dice_stay_until_the_card_is_put_away() -> TestResult {
        let mut game = three_players()?;
        reveal(&mut game, "slick_tiles")?;
        press(&mut game, Control::Answer(Answer::Roll))?;
        for _ in 0..600 {
            wait(&mut game);
        }
        assert!(game.3.dice.is_some());
        escape(&mut game);
        assert!(game.3.card.is_none());
        assert!(game.3.dice.is_none());
        Ok(())
    }

    #[test]
    fn the_dice_go_under_the_buttons_and_stay_on_screen() -> TestResult {
        for viewport in [VIEWPORT, vec2(1280.0, 720.0)] {
            let mut game = three_players()?;
            reveal(&mut game, "rats_in_the_walls")?;
            let layout = game.3.card_layout(&game.1, viewport).ok_or("no card")?;
            for (button, _) in &layout.buttons {
                assert!(layout.dice_top >= button.rect.max.y);
            }
            let window = viewport / ui_scale(viewport);
            assert!(layout.dice_top + crate::ui::dice::ROW_HEIGHT <= window.y);
        }
        Ok(())
    }

    #[test]
    fn what_a_room_holds_is_pictured_there_and_explained() -> TestResult {
        let mut game = three_players()?;
        assert!(game.3.room_markers(VIEWPORT).is_empty());
        reveal(&mut game, "candle_shrine")?;
        escape(&mut game);
        let at = game.3.room_of(0).ok_or("nowhere")?;
        game.3.fitted = false;
        let (_, _, rng, map) = &mut game;
        map.update(0.0, VIEWPORT, rng);

        let markers = map.room_markers(VIEWPORT);
        let [marker] = &markers[..] else {
            return Err("one marker".into());
        };
        assert_eq!(marker.at, at);
        assert_eq!(marker.fixture.icon.as_deref(), Some("candle_shrine"));

        // On the room's top left corner cell, a little smaller than it, not mid-room.
        let scale = ui_scale(VIEWPORT);
        let camera = map.camera();
        let origin = Layout::new(&map.house)
            .column(at.0)
            .ok_or("no column")?
            .origin(at.1);
        let to_ui = |world: Vec2| camera.world_to_screen(world, VIEWPORT) / scale;
        let (cell_min, cell_max) = (to_ui(origin), to_ui(origin + Vec2::splat(TILE)));
        assert!(marker.rect.min.cmpge(cell_min).all());
        assert!(marker.rect.max.cmple(cell_max).all());
        assert!((marker.rect.max - marker.rect.min).x < (cell_max - cell_min).x);

        let middle = (marker.rect.min + marker.rect.max) / 2.0;
        map.cursor_moved(Some(middle * ui_scale(VIEWPORT)), VIEWPORT);
        let (text, _) = map.fixture_tip(VIEWPORT).ok_or("nothing said")?;
        assert_eq!(text, ["Candle Shrine", "+1 Sanity, your turn ends"]);

        map.fixtures.clear();
        assert!(map.room_markers(VIEWPORT).is_empty());
        assert!(map.fixture_tip(VIEWPORT).is_none());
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
}
