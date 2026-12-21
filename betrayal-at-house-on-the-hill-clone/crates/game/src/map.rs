//! The map screen's state and how input changes it. Drawing is in `map_view`.

use std::collections::{BTreeMap, HashMap, HashSet};

use camera::{Camera, CameraController, Rect};
use data::{Area, Facing, GameData, Pose};
use glam::{Vec2, vec2};
use house::{House, HouseError, Link, Location, Placement, Pos};
use mobs::{Mob, MobError, MobKind, Motion};
use stats::Stats;

use crate::gfx::{Color, FontId, SpriteId, SpriteTable, TILE};
use crate::layout::Layout;
use crate::map_view::ui_scale;
use crate::minimap::{MINIMAP_PAD, Minimap};
use crate::room_view::RoomView;

/// How much one press of a zoom key, or one notch of the wheel, zooms.
const KEY_ZOOM: f32 = 1.25;
const WHEEL_ZOOM: f32 = 1.15;
/// The End turn button, in UI units.
const END_TURN_SIZE: Vec2 = vec2(80.0, 18.0);

/// What marks each of those playing, by their place in the turn order. There is one for
/// every character in the data.
const PLAYER_COLORS: [Color; 12] = [
    [255, 215, 0, 255],
    [0, 220, 255, 255],
    [255, 80, 200, 255],
    [110, 240, 80, 255],
    [255, 140, 0, 255],
    [170, 120, 255, 255],
    [255, 70, 70, 255],
    [70, 130, 255, 255],
    [255, 255, 255, 255],
    [0, 230, 160, 255],
    [255, 170, 170, 255],
    [210, 240, 40, 255],
];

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
    pub(crate) font: FontId,
    /// The boards over a blocked door.
    pub(crate) boards: SpriteId,
    /// The death end of a stat track.
    pub(crate) skull: SpriteId,
    /// Points at the present value on a stat track.
    pub(crate) arrow: SpriteId,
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
    /// How far the waiting room is turned, in clockwise quarter turns.
    pub(crate) turns: u8,
    camera: CameraController,
    fitted: bool,
    held: HashSet<Key>,
    /// Where the pointer was last, while dragging the map.
    drag: Option<Vec2>,
    /// The left button went down on the minimap and is still held.
    scrubbing: bool,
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
        let mut order: Vec<&data::Character> = chosen
            .iter()
            .filter_map(|&index| data.characters.get(index))
            .collect();
        if order.is_empty() {
            return Err(MapError::NoCharacters);
        }
        rng.shuffle(&mut order);

        let mut free: Vec<Location> = house
            .boards()
            .iter()
            .flat_map(|board| house.standable_cells(board.area(), Pos::ORIGIN))
            .collect();
        rng.shuffle(&mut free);
        let party = order
            .into_iter()
            .zip(PLAYER_COLORS.into_iter().cycle())
            .map(|(character, color)| {
                let at = free.pop().ok_or(MobError::NowhereToStand)?;
                Ok(Member {
                    character: PlayerCharacter::new(character, table),
                    mob: Mob::new(MobKind::Player, at),
                    stats: Stats::roll(&character.stats, &data.stats, rng),
                    color,
                })
            })
            .collect::<Result<Vec<_>, MobError>>()?;

        let camera = CameraController::new(Layout::new(&house).content());
        let mut map = Self {
            font,
            boards: table.resolve("things/blocked_door"),
            skull: table.resolve("icons/skull"),
            arrow: table.resolve("icons/arrow"),
            house,
            views: BTreeMap::new(),
            party,
            active: 0,
            moves_left: 0,
            reach: HashMap::new(),
            cursor: None,
            turns: 0,
            camera,
            fitted: false,
            held: HashSet::new(),
            drag: None,
            scrubbing: false,
        };
        map.add_views(table);
        map.begin_turn();
        Ok(map)
    }

    /// Gives whoever's turn it is their speed to move with.
    fn begin_turn(&mut self) {
        let member = self.party.get(self.active);
        let speed = member.and_then(|member| member.stats.speed.value());
        self.moves_left = speed.unwrap_or(0);
        self.refresh_reach();
    }

    fn end_turn(&mut self) {
        self.turns = 0;
        self.active = (self.active + 1) % self.party.len();
        self.begin_turn();
    }

    /// Works out again how far off the rooms are, after the active character or the
    /// house has changed.
    fn refresh_reach(&mut self) {
        let member = self.party.get(self.active);
        self.reach = member.map_or_else(HashMap::new, |member| {
            self.house.room_hops(member.mob.destination())
        });
    }

    /// What moving the active character into a placed room would cost, if they have
    /// the speed for it.
    pub(crate) fn move_cost(&self, area: Area, pos: Pos) -> Option<u32> {
        let cost = *self.reach.get(&(area, pos))?;
        (cost <= self.moves_left).then_some(cost)
    }

    /// What placing the waiting room like this would cost, if it can be done: the active
    /// character has to go into it through a door of a room they can get to.
    pub(crate) fn reveal_cost(&self, placement: Placement) -> Option<u32> {
        if !self.house.is_legal(placement) {
            return None;
        }
        let tile = self.house.current()?.turned(placement.turns);
        let board = self.house.board(placement.area)?;
        let doors = tile.doors.iter().copied();
        let cost = doors
            .filter(|&side| board.link(placement.pos, side) == Link::Connects)
            .filter_map(|side| {
                let neighbor = (placement.area, placement.pos.neighbor(side));
                self.reach.get(&neighbor)
            })
            .min()?
            + 1;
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
        let direction: Vec2 = self.held.iter().map(|key| key.direction()).sum();
        self.camera.pan(direction, dt, viewport);
        for member in &mut self.party {
            member.mob.update(&self.house, dt);
        }
        self.wander(dt, rng);
    }

    /// Lets those left standing drift about their rooms, keeping to cells of their own.
    fn wander(&mut self, dt: f32, rng: &mut fastrand::Rng) {
        for index in 0..self.party.len() {
            let taken = self.taken(index);
            if let Some(member) = self.party.get_mut(index) {
                member.mob.wander(&self.house, dt, &taken, rng);
            }
        }
    }

    /// The cells that those other than the member at `index` are on or heading for.
    fn taken(&self, index: usize) -> HashSet<Location> {
        self.party
            .iter()
            .enumerate()
            .filter(|&(other, _)| other != index)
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

    /// The pointer, unless it is over the minimap, a portrait or a button rather than the
    /// map.
    pub(crate) fn pointer_on_map(&self, viewport: Vec2) -> Option<Vec2> {
        let minimap = self.minimap(viewport);
        self.cursor.filter(|&cursor| {
            !self.scrubbing
                && !minimap.contains(cursor)
                && !self.on_end_turn(cursor, viewport)
                && self.portrait_at(cursor, viewport).is_none()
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
    pub fn key(&mut self, key: Key, pressed: bool, repeat: bool, viewport: Vec2) {
        if !pressed {
            self.held.remove(&key);
            return;
        }
        match key {
            Key::ZoomIn => self.camera.zoom_by(KEY_ZOOM, viewport / 2.0, viewport),
            Key::ZoomOut => self
                .camera
                .zoom_by(KEY_ZOOM.recip(), viewport / 2.0, viewport),
            Key::TurnLeft if !repeat => self.turns = (self.turns + 3) % 4,
            Key::TurnRight if !repeat => self.turns = (self.turns + 1) % 4,
            Key::TurnLeft | Key::TurnRight => {}
            Key::EndTurn if !repeat => self.end_turn(),
            Key::EndTurn => {}
            Key::Left | Key::Right | Key::Up | Key::Down => {
                self.held.insert(key);
            }
        }
    }

    /// Forgets held keys and buttons, whose release may never arrive.
    pub fn release_all(&mut self) {
        self.held.clear();
        self.drag = None;
        self.scrubbing = false;
    }

    /// Where the waiting room would go with the pointer over `world`: an empty position
    /// on a board it is allowed on. It may still not be legal there.
    pub(crate) fn hovered(&self, layout: &Layout, world: Vec2) -> Option<Placement> {
        let tile = self.house.current()?;
        let (area, pos) = layout.pick(world)?;
        let free = tile.areas.contains(&area) && self.house.board(area)?.is_empty_at(pos);
        free.then_some(Placement {
            area,
            pos,
            turns: self.turns,
        })
    }

    /// Sends whoever's turn it is to a random cell of a placed room, one that nobody
    /// else is on or heading for, if there is such a cell.
    fn send_active(&mut self, area: Area, pos: Pos, rng: &mut fastrand::Rng) {
        let taken = self.taken(self.active);
        let cells: Vec<Location> = self.house.standable_cells(area, pos).collect();
        let free: Vec<Location> = cells
            .iter()
            .copied()
            .filter(|cell| !taken.contains(cell))
            .collect();
        let Some(target) = rng.choice(free).or_else(|| rng.choice(cells)) else {
            tracing::warn!(?area, ?pos, "nowhere to stand in the room");
            return;
        };
        let Some(member) = self.party.get_mut(self.active) else {
            return;
        };
        if !member.mob.go(&self.house, target) {
            tracing::warn!(?target, "no way there");
            member.mob.teleport(target);
        }
    }

    /// Jumps to whoever's portrait was clicked, or to the place clicked on the minimap, or
    /// ends the turn at its button, or sends whoever's turn it is to the room clicked, or
    /// else places the waiting room under the pointer. Moving costs speed, and either
    /// running out of it or placing a room, which takes them into it, ends their turn.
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
        if let Some(index) = self.portrait_at(cursor, viewport) {
            self.look_at(index, viewport);
            return Ok(());
        }
        let minimap = self.minimap(viewport);
        if minimap.contains(cursor) {
            self.scrubbing = true;
            self.camera.center_on(minimap.world_at(cursor), viewport);
            return Ok(());
        }
        if self.on_end_turn(cursor, viewport) {
            self.end_turn();
            return Ok(());
        }
        let before = Layout::new(&self.house);
        let under = self.camera().screen_to_world(cursor, viewport);
        if let Some((area, pos)) = before.pick(under)
            && self
                .house
                .board(area)
                .is_some_and(|board| board.room(pos).is_some())
        {
            let Some(cost) = self.move_cost(area, pos) else {
                return Ok(());
            };
            self.send_active(area, pos, rng);
            self.moves_left -= cost;
            if self.moves_left == 0 {
                self.end_turn();
            } else {
                self.refresh_reach();
            }
            return Ok(());
        }
        let Some(placement) = self
            .hovered(&before, under)
            .filter(|&placement| self.reveal_cost(placement).is_some())
        else {
            return Ok(());
        };
        self.house.place(data, placement, rng)?;
        self.add_views(table);
        self.send_active(placement.area, placement.pos, rng);
        self.end_turn();

        // A board that grew to the left pushed things along; follow the new room, so it
        // does not jump away from the pointer.
        let after = Layout::new(&self.house);
        let origin = |layout: &Layout| {
            layout
                .column(placement.area)
                .map(|column| column.origin(placement.pos))
        };
        if let Some((old, new)) = origin(&before).zip(origin(&after)) {
            self.follow(&after);
            self.camera
                .drag((old - new) * self.camera.camera().zoom, viewport);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx::test_bundle;
    use crate::layout::ROOM;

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
        assert_eq!(map.views.len(), 4);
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
            assert_eq!(map.views.len(), 4);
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

        for area in [Area::Basement, Area::Grounds, Area::SecondFloor] {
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
            assert_eq!(map.views.len(), 4, "nothing was placed");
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

        while let Some(tile) = map.house.current().cloned() {
            map.moves_left = 100;
            let placement = map
                .house
                .placements(&tile)
                .find(|&placement| map.reveal_cost(placement).is_some())
                .ok_or("a drawn tile must be revealable")?;
            let layout = Layout::new(&map.house);
            let column = layout.column(placement.area).ok_or("no column")?;
            let middle = column.origin(placement.pos) + Vec2::splat(ROOM / 2.0);
            map.turns = placement.turns;
            map.camera.zoom_by(1000.0, VIEWPORT / 2.0, VIEWPORT);
            map.camera.center_on(middle, VIEWPORT);
            let on_screen = map.camera().world_to_screen(middle, VIEWPORT);
            map.cursor_moved(Some(on_screen), VIEWPORT);
            let before = map.views.len();
            let mover = map.active;
            map.click(&data, &mut table, &mut rng, VIEWPORT)?;
            assert_eq!(map.views.len(), before + 1);
            assert_eq!(map.active, (mover + 1) % 3);
            let to = map.party[mover].mob.destination();
            assert_eq!((to.area, to.pos), (placement.area, placement.pos));
            // Look at everything again, so the next position is on screen.
            map.fitted = false;
            map.update(0.0, VIEWPORT, &mut rng);
        }
        assert!(map.house.ended().is_some());
        let rooms = (0..3)
            .map(|index| room_of(&map, index))
            .collect::<Result<Vec<_>, _>>()?;
        settle(&mut map, &mut rng);
        for (index, room) in rooms.into_iter().enumerate() {
            assert_eq!(room_of(&map, index)?, room);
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
        let (_, _, _, mut map) = three_players()?;
        for _ in 0..4 {
            let speed = map.party[map.active].stats.speed.value();
            assert_eq!(Some(map.moves_left), speed);
            let mover = map.active;
            map.moves_left = 0;
            map.key(Key::EndTurn, true, false, VIEWPORT);
            assert_eq!(map.active, (mover + 1) % 3);
            // Holding the key does not skip anyone else.
            map.key(Key::EndTurn, true, true, VIEWPORT);
            assert_eq!(map.active, (mover + 1) % 3);
        }
        Ok(())
    }

    #[test]
    fn moving_spends_speed_until_the_turn_ends() -> Result<(), Box<dyn std::error::Error>> {
        let (data, mut table, mut rng, mut map) = three_players()?;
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
        let (back, cost) = (start.0, map.move_cost(start.0, start.1));
        assert_eq!(cost, Some(1));
        point_at(&mut map, back, start.1)?;
        map.click(&data, &mut table, &mut rng, VIEWPORT)?;
        assert_eq!(room_of(&map, 0)?, start);
        assert_eq!(map.active, 1);
        assert_eq!(Some(map.moves_left), map.party[1].stats.speed.value());
        Ok(())
    }

    #[test]
    fn a_room_out_of_reach_is_not_revealed() -> Result<(), Box<dyn std::error::Error>> {
        let (data, mut table, mut rng, mut map) = three_players()?;
        let tile = map.house.current().cloned().ok_or("no tile")?;
        map.moves_left = 100;
        let placements: Vec<Placement> = map.house.placements(&tile).collect();
        let (placement, cost) = placements
            .into_iter()
            .find_map(|placement| Some((placement, map.reveal_cost(placement)?)))
            .ok_or("nothing to reveal")?;
        map.turns = placement.turns;

        map.moves_left = cost - 1;
        point_at(&mut map, placement.area, placement.pos)?;
        map.click(&data, &mut table, &mut rng, VIEWPORT)?;
        assert_eq!((map.views.len(), map.active), (4, 0));

        map.moves_left = cost;
        map.click(&data, &mut table, &mut rng, VIEWPORT)?;
        assert_eq!((map.views.len(), map.active), (5, 1));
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
        assert_eq!((map.active, map.views.len()), (1, 4));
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
            assert!(panel.min.cmpge(Vec2::ZERO).all(), "{panel:?}");
            assert!(panel.max.cmple(window).all(), "{panel:?}");
            // Under the portrait, so as not to hide whose it is.
            assert!(panel.min.y >= min.y + size, "{panel:?}");
        }
        Ok(())
    }
}
