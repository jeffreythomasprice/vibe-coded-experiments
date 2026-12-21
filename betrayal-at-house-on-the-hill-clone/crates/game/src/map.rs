//! The map screen's state and how input changes it. Drawing is in `map_view`.

use std::collections::{BTreeMap, HashSet};

use camera::{Camera, CameraController};
use data::{Area, Facing, GameData, Pose};
use glam::{Vec2, vec2};
use house::{House, HouseError, Placement, Pos};
use mobs::{Mob, MobError, MobKind};

use crate::gfx::{FontId, SpriteId, SpriteTable, TILE};
use crate::layout::Layout;
use crate::minimap::Minimap;
use crate::room_view::RoomView;

/// How much one press of a zoom key, or one notch of the wheel, zooms.
const KEY_ZOOM: f32 = 1.25;
const WHEEL_ZOOM: f32 = 1.15;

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
    #[error("cannot place the player: {0}")]
    Player(#[from] MobError),
    #[error("there is nobody to play: the data has no characters")]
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

pub(crate) struct Map {
    pub(crate) font: FontId,
    /// The boards over a blocked door.
    pub(crate) boards: SpriteId,
    pub(crate) house: House,
    pub(crate) views: BTreeMap<(Area, Pos), RoomView>,
    pub(crate) player: Mob,
    pub(crate) character: PlayerCharacter,
    /// In device pixels, when the pointer is over the page.
    pub(crate) cursor: Option<Vec2>,
    /// How far the waiting room is turned, in clockwise quarter turns.
    pub(crate) turns: u8,
    camera: CameraController,
    fitted: bool,
    held: HashSet<Key>,
    /// Where the pointer was last, while dragging the map.
    drag: Option<Vec2>,
}

impl Map {
    pub fn new(
        data: &GameData,
        table: &mut SpriteTable,
        font: FontId,
        rng: &mut fastrand::Rng,
    ) -> Result<Self, MapError> {
        let house = House::new(data, rng)?;
        let player = Mob::place_random(MobKind::Player, &house, rng)?;
        let character = rng.choice(&data.characters).ok_or(MapError::NoCharacters)?;
        let camera = CameraController::new(Layout::new(&house).content());
        let mut map = Self {
            font,
            boards: table.resolve("things/blocked_door"),
            house,
            views: BTreeMap::new(),
            player,
            character: PlayerCharacter::new(character, table),
            cursor: None,
            turns: 0,
            camera,
            fitted: false,
            held: HashSet::new(),
            drag: None,
        };
        map.add_views(table);
        Ok(map)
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

    /// Moves the camera; `dt` is the seconds since the last call.
    pub fn update(&mut self, dt: f32, viewport: Vec2) {
        self.follow(&Layout::new(&self.house));
        if !self.fitted {
            self.camera.fit(viewport);
            self.fitted = true;
        }
        let direction: Vec2 = self.held.iter().map(|key| key.direction()).sum();
        self.camera.pan(direction, dt, viewport);
        self.player.update(&self.house, dt);
    }

    /// Tells the camera where things are now.
    fn follow(&mut self, layout: &Layout) {
        self.camera.set_content(layout.content());
    }

    pub(crate) fn minimap(&self, viewport: Vec2) -> Minimap {
        Minimap::new(Layout::new(&self.house).content(), viewport)
    }

    /// The pointer, unless it is over the minimap rather than the map.
    pub(crate) fn pointer_on_map(&self, viewport: Vec2) -> Option<Vec2> {
        let minimap = self.minimap(viewport);
        self.cursor.filter(|&cursor| !minimap.contains(cursor))
    }

    pub fn cursor_moved(&mut self, to: Option<Vec2>, viewport: Vec2) {
        if let (Some(from), Some(to)) = (self.drag, to) {
            self.camera.drag(to - from, viewport);
            self.drag = Some(to);
        }
        self.cursor = to;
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
            Key::Left | Key::Right | Key::Up | Key::Down => {
                self.held.insert(key);
            }
        }
    }

    /// Forgets held keys and buttons, whose release may never arrive.
    pub fn release_all(&mut self) {
        self.held.clear();
        self.drag = None;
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

    /// Sends the player toward the point `under`, if it is in a placed room.
    fn send_player(&mut self, layout: &Layout, under: Vec2) -> bool {
        let Some((area, pos)) = layout.pick(under) else {
            return false;
        };
        let placed = self
            .house
            .board(area)
            .is_some_and(|board| board.room(pos).is_some());
        let Some(column) = layout.column(area).filter(|_| placed) else {
            return false;
        };
        let cell = (under - column.origin(pos)) / TILE;
        if let Some(target) = self.house.nearest_standable(area, pos, cell.into()) {
            self.player.go(&self.house, target);
        }
        true
    }

    /// Jumps to the place clicked on the minimap, or sends the player to the room clicked,
    /// or else places the waiting room under the pointer, if it can go there.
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
        let minimap = self.minimap(viewport);
        if minimap.contains(cursor) {
            self.camera.center_on(minimap.world_at(cursor), viewport);
            return Ok(());
        }
        let before = Layout::new(&self.house);
        let under = self.camera().screen_to_world(cursor, viewport);
        if self.send_player(&before, under) {
            return Ok(());
        }
        let Some(placement) = self
            .hovered(&before, under)
            .filter(|&placement| self.house.is_legal(placement))
        else {
            return Ok(());
        };
        self.house.place(data, placement, rng)?;
        self.turns = 0;
        self.add_views(table);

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
    use mobs::Motion;

    const VIEWPORT: Vec2 = vec2(1600.0, 900.0);

    #[test]
    fn clicking_the_minimap_moves_the_view_and_places_nothing()
    -> Result<(), Box<dyn std::error::Error>> {
        let data: GameData = include_str!("../../../data.toml").parse()?;
        let mut table = SpriteTable::default();
        table.install(&test_bundle(&["white", "missing"]));
        let font = table.resolve_font("gameboy");
        let mut rng = fastrand::Rng::with_seed(5);
        let mut map = Map::new(&data, &mut table, font, &mut rng)?;
        map.update(0.0, VIEWPORT);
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
    fn clicking_a_room_walks_the_player_there() -> Result<(), Box<dyn std::error::Error>> {
        let data: GameData = include_str!("../../../data.toml").parse()?;
        let mut table = SpriteTable::default();
        table.install(&test_bundle(&["white", "missing"]));
        let font = table.resolve_font("gameboy");
        let mut rng = fastrand::Rng::with_seed(5);
        let mut map = Map::new(&data, &mut table, font, &mut rng)?;
        map.update(0.0, VIEWPORT);

        for area in [Area::Basement, Area::Grounds, Area::SecondFloor] {
            let layout = Layout::new(&map.house);
            let column = layout.column(area).ok_or("no column")?;
            let middle = column.origin(Pos::ORIGIN) + Vec2::splat(ROOM / 2.0);
            map.camera.zoom_by(1000.0, VIEWPORT / 2.0, VIEWPORT);
            map.camera.center_on(middle, VIEWPORT);
            let on_screen = map.camera().world_to_screen(middle, VIEWPORT);
            map.cursor_moved(Some(on_screen), VIEWPORT);
            map.click(&data, &mut table, &mut rng, VIEWPORT)?;
            for _ in 0..600 {
                map.update(1.0 / 60.0, VIEWPORT);
            }
            assert!(map.player.is_idle());
            let Motion::At(at) = map.player.motion() else {
                return Err("still moving".into());
            };
            assert_eq!((at.area, at.pos), (area, Pos::ORIGIN));
            assert_eq!(map.views.len(), 4, "nothing was placed");
        }
        Ok(())
    }

    #[test]
    fn clicking_places_rooms_until_the_end() -> Result<(), Box<dyn std::error::Error>> {
        let data: GameData = include_str!("../../../data.toml").parse()?;
        let mut table = SpriteTable::default();
        table.install(&test_bundle(&["white", "missing"]));
        let font = table.resolve_font("gameboy");
        let mut rng = fastrand::Rng::with_seed(5);
        let mut map = Map::new(&data, &mut table, font, &mut rng)?;
        map.update(0.0, VIEWPORT);

        while let Some(tile) = map.house.current().cloned() {
            let placement = map
                .house
                .placements(&tile)
                .next()
                .ok_or("a drawn tile must fit")?;
            let layout = Layout::new(&map.house);
            let column = layout.column(placement.area).ok_or("no column")?;
            let middle = column.origin(placement.pos) + Vec2::splat(ROOM / 2.0);
            map.turns = placement.turns;
            map.camera.zoom_by(1000.0, VIEWPORT / 2.0, VIEWPORT);
            map.camera.center_on(middle, VIEWPORT);
            let on_screen = map.camera().world_to_screen(middle, VIEWPORT);
            map.cursor_moved(Some(on_screen), VIEWPORT);
            let before = map.views.len();
            map.click(&data, &mut table, &mut rng, VIEWPORT)?;
            assert_eq!(map.views.len(), before + 1);
            // Look at everything again, so the next position is on screen.
            map.fitted = false;
            map.update(0.0, VIEWPORT);
        }
        assert!(map.house.ended().is_some());
        Ok(())
    }
}
