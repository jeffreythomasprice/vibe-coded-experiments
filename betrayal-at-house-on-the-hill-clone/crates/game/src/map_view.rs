//! Drawing the map: the rooms in the world, and the text and labels over it in screen
//! space, where they stay the same size at any zoom.

use camera::{Camera, Rect};
use cards::{Target, item_rules};
use glam::{Vec2, vec2};
use house::{Board, Link, Pos, Tile};
use rooms::Side;
use stats::{Stat, Track};

use crate::card_view::{self, target_context, target_prompt};
use crate::colors::lighten;
use crate::gfx::{Color, DrawList, FontId, Paint, Sprite, SpriteId, SpriteTable, TILE, WHITE};
use crate::layout::{Layout, ROOM};
use crate::map::{Look, Map, Spot};
use crate::minimap::MINIMAP_PAD;
use crate::panel_view::{STAT_NAMES, STAT_ROW, STATS_HEADER, STATS_PAD, TRACK_STEP};
use crate::pointer_arrow;
use crate::room_view::{THING_LAYER, XRAY_LAYER};
use crate::ui::layout::rect;
use crate::ui::theme::{self, BACKING, DIMMED};
use crate::ui::widgets::{self, Button, Style};
use crate::ui::{self, PANEL_LAYER, TOOLTIP_LAYER, UI_LAYER, label, ui_scale, wrap};
use ::rules::game::{Explorer, MonsterToken, Object, Opening, Reveal};

/// Where the text at the top of the screen goes, in UI units.
pub(crate) struct StatusLayout {
    /// How far right the bar reaches.
    room: f32,
    /// Whose portrait goes where: a place in the party, its corner and its size.
    portraits: Vec<(usize, Vec2, f32)>,
    /// How far right the active character's name starts.
    left: f32,
    name: Vec<String>,
    name_top: f32,
    scale: f32,
    lines: Vec<String>,
    below: f32,
    counts: Vec<String>,
    text: f32,
    /// The omen tracker, under the counts.
    omen: Vec<String>,
    pub(crate) omen_rect: Rect,
    height: f32,
}

/// How far above the bottom of the screen the dice of a fight end.
const FIGHT_MARGIN: f32 = 90.0;

/// Over what hangs on the walls, and under the floor things.
const EXIT_LAYER: i32 = THING_LAYER - 1;
const PREVIEW_LAYER: i32 = 50;

const LEGAL_OUTLINE: Color = [200, 220, 160, 110];
/// Around a placed room that the active character can get to with the speed they have.
const REACH_OUTLINE: Color = [140, 190, 240, 170];
const PREVIEW_FILL: Color = [110, 140, 220, 90];
/// Over a placed room that the active character can get to.
const REACH_FILL: Color = [200, 220, 160, 60];
const CONNECTS: Color = [80, 220, 100, 255];
const BLOCKED: Color = [230, 70, 60, 255];
const OPEN: Color = [230, 230, 230, 220];
const MINI_BOARD: Color = [45, 45, 60, 255];
const MINI_ROOM: Color = [170, 160, 140, 255];
const EXIT: Color = [240, 190, 70, 130];
/// The width and height of a portrait, in screen space.
const PORTRAIT: f32 = 96.0;
/// How much smaller the portraits of those waiting their turn are.
const WAITING: f32 = 0.5;
const PORTRAIT_GAP: f32 = 8.0;
const MARK_EDGE: Color = [0, 0, 0, 255];
/// The eight ways an outline's copies are moved.
const OUTLINE: [(f32, f32); 8] = [
    (-1.0, -1.0),
    (0.0, -1.0),
    (1.0, -1.0),
    (-1.0, 0.0),
    (1.0, 0.0),
    (-1.0, 1.0),
    (0.0, 1.0),
    (1.0, 1.0),
];
/// What a marker's picture is drawn on.
const MARKER_BACKING: Color = [110, 110, 128, 255];

/// How solid a hidden character's shape is over what hides them.
const XRAY_ALPHA: u8 = 90;

/// Rooms narrower than this on screen go without their names.
const NAMED_FROM: f32 = 40.0;

/// The width and height of an icon.
const ICON: f32 = 16.0;

const HELP: &str = "Click a room: move there  Click a space: place room  Space: end turn  \
    Q/E: turn  Wheel or -/=: zoom  Right-drag/arrows: pan  Right-click a room: its text and cards  Click a portrait: stats and \
    items  Esc: close";

/// The text shown for what the pointer is over.
struct Hover {
    lines: Vec<String>,
    /// The world point it goes above.
    above: Vec2,
}

impl Hover {
    fn draw(&self, ui: &mut DrawList, font: FontId, screen: &Screen) {
        let height = 10.0 * self.lines.len() as f32 + 1.0;
        let top = screen.at(self.above) - vec2(0.0, height);
        // Zoomed in, the top of a room can be off the screen.
        let widths = self.lines.iter().map(|line| ui.text_width(font, line, 1.0));
        let half = widths.fold(0.0, f32::max) / 2.0 + 2.0;
        let size = screen.viewport / screen.scale;
        let x = top.x.min(size.x - half).max(half);
        let y = top.y.min(size.y - height).max(2.0);
        label(ui, font, &self.lines, vec2(x, y), 1.0, UI_LAYER);
    }
}

/// Screen space, in units of `scale` device pixels.
pub(crate) struct Screen {
    camera: Camera,
    viewport: Vec2,
    scale: f32,
}

impl Screen {
    pub fn new(camera: Camera, viewport: Vec2) -> Self {
        let scale = ui_scale(viewport);
        Self {
            camera,
            viewport,
            scale,
        }
    }

    /// The size of the screen in device pixels.
    pub(crate) fn viewport(&self) -> Vec2 {
        self.viewport
    }

    /// Where a world point shows.
    fn at(&self, world: Vec2) -> Vec2 {
        (self.camera.world_to_screen(world, self.viewport) / self.scale).round()
    }

    /// How large a world length shows.
    fn length(&self, world: f32) -> f32 {
        world * self.camera.zoom / self.scale
    }
}

/// One of the interface's icons over the stats, with the `origin` part of it at `at`.
fn icon(list: &mut DrawList, id: SpriteId, at: Vec2, origin: Vec2, tint: Color) {
    widgets::icon(list, id, at, origin, ICON, tint, PANEL_LAYER);
}

/// A square outline of `side` and line `width` with its corner at `min`.
fn outline(list: &mut DrawList, min: Vec2, side: f32, width: f32, color: Color, layer: i32) {
    widgets::outline_with(list, rect(min, Vec2::splat(side)), width, color, layer);
}

/// What each door of a room that would go at `pos` would lead to.
fn door_colors(board: &Board, pos: Pos, tile: &Tile) -> Vec<(Side, Color)> {
    tile.doors
        .iter()
        .map(|&side| {
            let color = match board.link(pos, side) {
                Link::Connects => CONNECTS,
                Link::Blocked => BLOCKED,
                Link::Open | Link::Exit => OPEN,
            };
            (side, color)
        })
        .collect()
}

/// The room about to be placed: where its doors are, and what they would lead to.
fn placeholder(list: &mut DrawList, origin: Vec2, fill: Color, doors: &[(Side, Color)]) {
    list.rect(origin, Vec2::splat(ROOM), fill, PREVIEW_LAYER);
    outline(list, origin, ROOM, TILE / 4.0, OPEN, PREVIEW_LAYER);
    for &(side, color) in doors {
        door(list, origin, side, color, PREVIEW_LAYER + 1);
    }
}

/// Colors over a door of the room at `origin`.
fn door(list: &mut DrawList, origin: Vec2, side: Side, color: Color, layer: i32) {
    let [(col_a, row_a), (col_b, row_b)] = side.door_cells();
    let min = vec2(col_a.min(col_b) as f32, row_a.min(row_b) as f32) * TILE;
    let size = vec2(
        col_a.abs_diff(col_b) as f32 + 1.0,
        row_a.abs_diff(row_b) as f32 + 1.0,
    ) * TILE;
    list.rect(origin + min, size, color, layer);
}

impl Map {
    pub(crate) fn draw(&self, world: &mut DrawList, ui: &mut DrawList, screen: &Screen) {
        let layout = Layout::new(&self.game.house);
        self.draw_boards(world, ui, screen, &layout);
        for (index, (member, look)) in self.game.party.iter().zip(&self.looks).enumerate() {
            if !member.dead && !self.hidden_now(index) {
                let hovered = self.hovered_portrait(screen.viewport) == Some(index);
                self.draw_member(
                    world,
                    screen,
                    &layout,
                    (member, look),
                    index == self.game.active,
                    hovered,
                );
            }
        }
        self.draw_closed_rooms(world, ui, screen, &layout);
        self.draw_objects(world, ui, screen);
        self.draw_figures(world, &layout);
        self.draw_monsters(world, screen, &layout);
        let asked = self.game.asking().is_some_and(|ask| !ask.rooms.is_empty());
        let mut hover = if asked {
            self.draw_asked_rooms(world, screen, &layout);
            None
        } else if self.game.card.is_none() {
            self.draw_current(world, screen, &layout)
        } else {
            self.draw_targets(world, screen, &layout);
            None
        };
        // Under the bars, which stay on top of whatever the view is over.
        self.draw_markers(ui, screen);
        self.draw_tags(ui, screen);
        self.draw_portrait_arrow(ui, screen, &layout);
        let tip = self.tip_at(ui.table(), screen.viewport);
        self.draw_status(ui, screen);
        self.draw_minimap(ui, screen, &layout);
        self.draw_buttons(ui, screen);
        // What is pointed at is said in place of what it costs to get there.
        if tip.is_some() {
            hover = None;
        }
        if let Some(hover) = hover {
            hover.draw(ui, self.font, screen);
        }
        self.draw_card(ui, screen);
        self.draw_reading(ui, screen);
        self.draw_items(ui, screen);
        self.draw_log(ui, screen);
        self.draw_info(ui, screen);
        self.draw_options(ui, screen);
        self.draw_fight(ui, screen);
        if let Some((text, anchor)) = self.items_tip(ui.table(), screen.viewport) {
            let window = screen.viewport / screen.scale;
            widgets::tooltip_sized(ui, self.font, &text, anchor, window, card_view::WIDTH);
        }
        if let Some((text, anchor)) = tip {
            let window = screen.viewport / screen.scale;
            widgets::tooltip(ui, self.font, &text, anchor, window);
        }
        // Last, so nothing covers it.
        if let Some(index) = self.shown_panel() {
            self.draw_stats(ui, screen, index);
        }
        self.draw_sheet(ui, screen);
    }

    /// While a portrait is hovered, a big arrow to that character, turned to keep its body
    /// off the rooms.
    fn draw_portrait_arrow(&self, ui: &mut DrawList, screen: &Screen, layout: &Layout) {
        let Some(index) = self.hovered_portrait(screen.viewport) else {
            return;
        };
        let (Some(member), Some(look)) = (self.game.party.get(index), self.looks.get(index)) else {
            return;
        };
        if member.dead || self.hidden_now(index) {
            return;
        }
        let Some(spot) = Spot::of(layout, &member.mob) else {
            return;
        };
        let viewport = screen.viewport;
        let target = self.world_to_ui(spot.center(), viewport);
        let window = viewport / screen.scale;
        let mut blockers = Vec::new();
        for board in self.game.house.boards() {
            let Some(column) = layout.column(board.area()) else {
                continue;
            };
            let (min, max) = board.bounds();
            for y in min.y..=max.y {
                for x in min.x..=max.x {
                    let pos = Pos { x, y };
                    if board.room(pos).is_some() {
                        let origin = column.origin(pos);
                        blockers.push(Rect {
                            min: self.world_to_ui(origin, viewport),
                            max: self.world_to_ui(origin + Vec2::splat(ROOM), viewport),
                        });
                    }
                }
            }
        }
        blockers.extend(
            self.portraits(viewport)
                .iter()
                .map(|&(_, min, side)| rect(min, Vec2::splat(side))),
        );
        blockers.push(self.minimap(viewport).rect);
        if let Some(panel) = self.stat_panel(index, viewport) {
            blockers.push(panel.rect);
        }
        let gap = screen.length(TILE) / 2.0 + 6.0;
        let screen_rect = Rect {
            min: Vec2::ZERO,
            max: window,
        };
        let arrow = pointer_arrow::place(target, gap, 90.0, screen_rect, &blockers);
        let along = (arrow.tail - arrow.tip).normalize_or_zero();
        let head = 20.0;
        let barb = |degrees: f32| {
            let (sin, cos) = degrees.to_radians().sin_cos();
            arrow.tip + vec2(along.x * cos - along.y * sin, along.x * sin + along.y * cos) * head
        };
        let color = lighten(look.color, 0.3);
        for (extra, color) in [(3.0, MARK_EDGE), (0.0, color)] {
            ui.line(arrow.tail, arrow.tip, 6.0 + extra, color, UI_LAYER - 2);
            ui.line(arrow.tip, barb(30.0), 6.0 + extra, color, UI_LAYER - 2);
            ui.line(arrow.tip, barb(-30.0), 6.0 + extra, color, UI_LAYER - 2);
        }
    }

    /// The rooms that a haunt's question can be answered with.
    fn draw_asked_rooms(&self, world: &mut DrawList, screen: &Screen, layout: &Layout) {
        let Some(ask) = self.game.asking() else {
            return;
        };
        let pointer = self
            .pointer_on_map(screen.viewport)
            .map(|at| screen.camera.screen_to_world(at, screen.viewport));
        for &(area, pos) in &ask.rooms {
            let Some(column) = layout.column(area) else {
                continue;
            };
            let room = rect(column.origin(pos), Vec2::splat(ROOM));
            let over = pointer.is_some_and(|at| ui::contains(room, at));
            // The room to be put down is shown where it would go, doors and all.
            if let Some(placing) = &ask.placing
                && (over || ask.rooms.len() == 1)
                && let Some((board, turns)) =
                    self.game.house.board(area).zip(ask.turns_at((area, pos)))
            {
                let doors = door_colors(board, pos, &placing.tile.turned(turns));
                placeholder(world, room.min, PREVIEW_FILL, &doors);
                continue;
            }
            let fill = if over { PREVIEW_FILL } else { REACH_FILL };
            world.rect(room.min, Vec2::splat(ROOM), fill, PREVIEW_LAYER);
            outline(
                world,
                room.min,
                ROOM,
                TILE / 8.0,
                theme::ACCENT,
                PREVIEW_LAYER,
            );
        }
    }

    /// Rooms that nobody can go into any more: darkened, with why.
    fn draw_closed_rooms(
        &self,
        world: &mut DrawList,
        ui: &mut DrawList,
        screen: &Screen,
        layout: &Layout,
    ) {
        for (&(area, pos), why) in &self.game.closed {
            let Some(column) = layout.column(area) else {
                continue;
            };
            let origin = column.origin(pos);
            world.rect(origin, Vec2::splat(ROOM), [0, 0, 0, 170], PREVIEW_LAYER);
            let middle = screen.at(origin + Vec2::splat(ROOM / 2.0));
            label(
                ui,
                self.font,
                std::slice::from_ref(why),
                middle,
                1.0,
                UI_LAYER - 1,
            );
        }
    }

    /// The monsters that have figures, walking and standing about like the explorers. The
    /// number of each is put over it by `draw_tags`.
    fn draw_monsters(&self, world: &mut DrawList, screen: &Screen, layout: &Layout) {
        let current = self.game.current_monster().map(|(token, _)| token);
        for each in &self.game.monsters {
            let Some((sprite_id, spot, mob)) = self.monster_figure(world, layout, each) else {
                continue;
            };
            let mut sprite = Sprite::new(sprite_id, spot.at);
            sprite.layer = THING_LAYER + spot.near.row as i32;
            if each.monster.stunned {
                sprite.tint = [130, 90, 90, 255];
            } else if each.twin_of.is_some() {
                sprite.tint = [150, 190, 255, 255];
            }
            world.sprite(sprite);
            // The one being moved by hand stands out from the rest of its kind.
            if current == Some(each.monster.token)
                && let Some(size) = world.sprite_size(sprite_id)
            {
                let width = (3.0 / screen.camera.zoom).max(2.0);
                for offset in OUTLINE.map(|(x, y)| vec2(x, y) * width) {
                    let mut edge = sprite;
                    edge.pos += offset;
                    edge.layer = XRAY_LAYER;
                    edge.tint = theme::ACCENT;
                    edge.paint = Paint::Rim(offset / size);
                    world.sprite(edge);
                }
            }
            tracing::trace!(pose = ?mob.pose(), "drew a monster");
        }
    }

    /// The figure of a monster as it is now, if it is alive and its art is in.
    fn monster_figure<'a>(
        &self,
        list: &DrawList,
        layout: &Layout,
        monster: &'a MonsterToken,
    ) -> Option<(SpriteId, Spot, &'a mobs::Mob)> {
        if monster.monster.dead || self.game.monster_unmarked(monster.monster.token) {
            return None;
        }
        let key = self.art_of(monster)?;
        let mob = monster.mob.as_ref()?;
        let sprite = self.monster_looks.get(&key)?.frame(mob.pose())?;
        if !list.table().is_loaded(sprite) {
            return None;
        }
        Some((sprite, Spot::of(layout, mob)?, mob))
    }

    /// The open card with its dice, or what it wants picked.
    fn draw_card(&self, ui: &mut DrawList, screen: &Screen) {
        let size = screen.viewport / screen.scale;
        if let Some(target) = self.picking() {
            let room = self
                .game
                .falling
                .as_ref()
                .map(|falling| falling.tile.name.as_str());
            let lines = wrap(
                ui.table(),
                self.font,
                &target_prompt(&target, room),
                1.0,
                size.x - 16.0,
            );
            let top = vec2(size.x / 2.0, size.y - 60.0).round();
            label(ui, self.font, &lines, top, 1.0, TOOLTIP_LAYER);
            self.draw_roll_for_target(ui, size, top.y);
        }
        let Some(layout) = self.card_layout(ui.table(), screen.viewport) else {
            return;
        };
        // Once resolved, the card keeps the color of whoever it was last about.
        let member = self.game.card.as_ref().and_then(|card| {
            let resolution = &card.resolution;
            resolution
                .member()
                .or_else(|| resolution.rolled().map(|rolled| rolled.member))
        });
        let member = self.looks.get(member.unwrap_or(self.game.active));
        let edge = member.map_or(theme::EDGE, |member| member.color);
        let pointer = self
            .cursor
            .filter(|_| !self.dialog_open())
            .map(|at| at / screen.scale);
        layout.draw(ui, self.font, edge, pointer);
        // A defence's dice are drawn with the attack's, below.
        if let Some(dice) = self.dice.as_ref().filter(|_| self.fight.is_none()) {
            dice.draw(ui, layout.middle(), layout.dice_top);
        }
    }

    /// The dice of the fight just rolled, at the bottom of the screen above the bars.
    fn draw_fight(&self, ui: &mut DrawList, screen: &Screen) {
        let Some(fight) = &self.fight else {
            return;
        };
        let window = screen.viewport / screen.scale;
        let top = window.y - FIGHT_MARGIN - fight.height();
        fight.draw(ui, self.font, (window.x / 2.0).round(), top.round());
    }

    /// Above the prompt for a pick, the dice that led to it and what they came to, since
    /// the card itself is out of the way while picking.
    fn draw_roll_for_target(&self, ui: &mut DrawList, size: Vec2, prompt_top: f32) {
        let Some(resolution) = self.game.card.as_ref().map(|card| &card.resolution) else {
            return;
        };
        let roller = resolution
            .rolled()
            .and_then(|rolled| self.looks.get(rolled.member))
            .map(|member| member.character.name.as_str());
        let mut top = prompt_top;
        if self.settled()
            && let Some(text) = target_context(resolution, roller)
        {
            let lines = wrap(ui.table(), self.font, &text, 1.0, size.x - 16.0);
            top -= 10.0 * lines.len() as f32 + 4.0;
            label(
                ui,
                self.font,
                &lines,
                vec2(size.x / 2.0, top),
                1.0,
                TOOLTIP_LAYER,
            );
        }
        if let Some(dice) = &self.dice {
            dice.draw(
                ui,
                (size.x / 2.0).round(),
                (top - dice.height() - 4.0).round(),
            );
        }
    }

    /// Highlights what can be picked for the open card.
    fn draw_targets(&self, world: &mut DrawList, screen: &Screen, layout: &Layout) {
        let Some(target) = self.picking() else {
            return;
        };
        let member = self
            .game
            .card
            .as_ref()
            .and_then(|card| card.resolution.member());
        let Some(here) = member.and_then(|index| self.game.room_of(index)) else {
            return;
        };
        let pointer = self
            .pointer_on_map(screen.viewport)
            .map(|at| screen.camera.screen_to_world(at, screen.viewport));
        let over = |rect| pointer.is_some_and(|at| ui::contains(rect, at));
        match target {
            Target::Doorway => {
                for (_, rect) in self.doorways(here) {
                    let fill = if over(rect) { PREVIEW_FILL } else { REACH_FILL };
                    world.rect(rect.min, rect.max - rect.min, fill, PREVIEW_LAYER);
                    widgets::outline(world, rect, theme::ACCENT, PREVIEW_LAYER);
                }
            }
            Target::Spot(areas) => {
                let from = self.game.spot_source(here);
                for (area, pos, _) in self.game.house.spots_for(from, &areas) {
                    let Some(column) = layout.column(area) else {
                        continue;
                    };
                    let spot = rect(column.origin(pos), Vec2::splat(ROOM));
                    let fill = if over(spot) { PREVIEW_FILL } else { REACH_FILL };
                    world.rect(spot.min, spot.max - spot.min, fill, PREVIEW_LAYER);
                    widgets::outline(world, spot, theme::ACCENT, PREVIEW_LAYER);
                }
            }
            Target::NewRoom(area) => {
                let Some((column, board)) = layout.column(area).zip(self.game.house.board(area))
                else {
                    return;
                };
                let Some(falling) = &self.game.falling else {
                    return;
                };
                for pos in board.openings() {
                    let Some(turns) = self.game.falling_turns_at(area, pos) else {
                        continue;
                    };
                    let origin = column.origin(pos);
                    let spot = rect(origin, Vec2::splat(ROOM));
                    if over(spot) {
                        let doors = door_colors(board, pos, &falling.tile.turned(turns));
                        placeholder(world, origin, PREVIEW_FILL, &doors);
                    } else {
                        world.rect(spot.min, spot.max - spot.min, REACH_FILL, PREVIEW_LAYER);
                        widgets::outline(world, spot, theme::ACCENT, PREVIEW_LAYER);
                    }
                }
            }
            Target::Link { .. } | Target::OneOf(_) | Target::Explorer | Target::Adjacent { .. } => {
                for (area, pos) in self.game.target_rooms() {
                    let Some(column) = layout.column(area) else {
                        continue;
                    };
                    let room = rect(column.origin(pos), Vec2::splat(ROOM));
                    let fill = if over(room) { PREVIEW_FILL } else { REACH_FILL };
                    world.rect(room.min, room.max - room.min, fill, PREVIEW_LAYER);
                    widgets::outline(world, room, theme::ACCENT, PREVIEW_LAYER);
                }
            }
            Target::AnyRoom => {
                for area in [
                    data::Area::Basement,
                    data::Area::GroundFloor,
                    data::Area::SecondFloor,
                ] {
                    let Some((column, board)) =
                        layout.column(area).zip(self.game.house.board(area))
                    else {
                        continue;
                    };
                    for (pos, _) in board.rooms() {
                        let room = rect(column.origin(pos), Vec2::splat(ROOM));
                        let fill = if over(room) { PREVIEW_FILL } else { REACH_FILL };
                        world.rect(room.min, room.max - room.min, fill, PREVIEW_LAYER);
                    }
                }
            }
            Target::Room { area: on, .. } => {
                let on = on.unwrap_or(here.0);
                let Some((column, board)) = layout.column(on).zip(self.game.house.board(on)) else {
                    return;
                };
                for (pos, _) in board.rooms() {
                    let room = rect(column.origin(pos), Vec2::splat(ROOM));
                    let fill = if over(room) { PREVIEW_FILL } else { REACH_FILL };
                    world.rect(room.min, room.max - room.min, fill, PREVIEW_LAYER);
                }
            }
        }
    }

    fn draw_boards(
        &self,
        world: &mut DrawList,
        ui: &mut DrawList,
        screen: &Screen,
        layout: &Layout,
    ) {
        for board in self.game.house.boards() {
            let area = board.area();
            let Some(column) = layout.column(area) else {
                continue;
            };
            for (pos, room) in board.rooms() {
                let origin = column.origin(pos);
                if let Some(view) = self.views.get(&(area, pos)) {
                    view.draw(world, origin, &board.blocked_doors(pos), self.boards);
                }
                if let Some(side) = board.exit().filter(|_| pos == Pos::ORIGIN) {
                    door(world, origin, side, EXIT, EXIT_LAYER);
                }
                if screen.length(ROOM) >= NAMED_FROM {
                    let width = screen.length(ROOM) - 4.0;
                    let lines = wrap(ui.table(), self.font, &room.tile.name, 1.0, width);
                    // Zoomed far out, a long name is wider than its room. Lower every other
                    // one, so that neighbours do not run together.
                    let crowded = lines
                        .iter()
                        .any(|line| ui.text_width(self.font, line, 1.0) > width);
                    let down = if crowded && pos.x.rem_euclid(2) == 1 {
                        ROOM / 2.0
                    } else {
                        // Below the top wall, where a boarded up door would be.
                        TILE * 1.25
                    };
                    let top = screen.at(origin + vec2(ROOM / 2.0, down));
                    label(ui, self.font, &lines, top, 1.0, UI_LAYER);
                }
            }
            let middle = (column.left + column.right) / 2.0;
            // Smaller, and on two lines if need be, when the board is narrow on screen.
            let width = screen.length(column.right - column.left);
            let scale = if ui.text_width(self.font, area.title(), 2.0) > width {
                1.0
            } else {
                2.0
            };
            let title = wrap(ui.table(), self.font, area.title(), scale, width);
            let height = 10.0 * scale * title.len() as f32 + 2.0;
            let above = screen.at(vec2(middle, layout.top)) - vec2(0.0, height);
            label(ui, self.font, &title, above, scale, UI_LAYER);
        }
    }

    /// Draws a character. While something in front hides them, their outline and a tint
    /// of their shape, in their color, show through it.
    fn draw_member(
        &self,
        world: &mut DrawList,
        screen: &Screen,
        layout: &Layout,
        (member, look): (&Explorer, &Look),
        active: bool,
        hovered: bool,
    ) {
        let Some(spot) = Spot::of(layout, &member.mob) else {
            return;
        };
        let Some(id) = look.character.frame(member.mob.pose()) else {
            return;
        };
        let Some(size) = world.sprite_size(id) else {
            return;
        };
        let mut sprite = Sprite::new(id, spot.at);
        // In front of whatever is on the nearer of the two rows.
        sprite.layer = THING_LAYER + spot.near.row as i32;

        world.sprite(sprite);

        // The middle of the sprite, where the body is.
        let min = spot.at + vec2(size.x * 0.2, 0.0);
        let max = spot.at + vec2(size.x * 0.8, size.y);
        let hidden = [spot.from, spot.to].iter().any(|at| {
            let view = self.views.get(&(at.area, at.pos));
            let column = layout.column(at.area);
            view.zip(column).is_some_and(|(view, column)| {
                view.covers(world, column.origin(at.pos), min, max, sprite.layer)
            })
        });
        if !hidden && !hovered && !active {
            return;
        }
        let mut shade = sprite;
        shade.layer = XRAY_LAYER;
        shade.tint = look.color;
        // Some device pixels wide, and never thinner than the art's own.
        let (pixels, least) = if active { (3.0, 2.0) } else { (2.0, 1.0) };
        let width = (pixels / screen.camera.zoom).max(least);
        // Over what hides them, the outline has to leave the inside clear.
        for offset in OUTLINE.map(|(x, y)| vec2(x, y) * width) {
            let mut edge = shade;
            edge.pos += offset;
            edge.paint = Paint::Rim(offset / size);
            world.sprite(edge);
        }
        shade.tint[3] = XRAY_ALPHA;
        shade.paint = Paint::Silhouette;
        world.sprite(shade);
    }

    /// The rule printed on a room, in short lines.
    fn rule_lines(&self, area: data::Area, pos: Pos) -> Vec<String> {
        const WIDTH: usize = 32;
        let id = self
            .game
            .house
            .board(area)
            .and_then(|board| board.room(pos))
            .map(|room| room.tile.room.as_str());
        let text = self
            .game
            .data
            .rooms
            .iter()
            .find(|room| Some(room.id.as_str()) == id)
            .and_then(|room| room.text.as_deref());
        let mut lines: Vec<String> = Vec::new();
        for word in text.unwrap_or_default().split_whitespace() {
            match lines.last_mut() {
                Some(line) if line.len() + 1 + word.len() <= WIDTH => {
                    line.push(' ');
                    line.push_str(word);
                }
                _ => lines.push(word.to_owned()),
            }
        }
        lines
    }

    fn draw_current(
        &self,
        world: &mut DrawList,
        screen: &Screen,
        layout: &Layout,
    ) -> Option<Hover> {
        // Reach, costs and openings would all show where the unseen are.
        if self.veiled() && self.game.reveal.is_none() {
            return None;
        }
        let cursor = self.pointer_on_map(screen.viewport);
        let under = cursor.map(|at| screen.camera.screen_to_world(at, screen.viewport));
        // Over a placed room a click moves the active character, so leave the room in view.
        let placed = under
            .filter(|_| self.game.reveal.is_none())
            .and_then(|under| layout.pick(under))
            .filter(|&(area, pos)| {
                let board = self.game.house.board(area);
                board.is_some_and(|board| board.room(pos).is_some())
            });
        let hover = placed.and_then(|(area, pos)| {
            let cost = self.game.move_cost(area, pos)?;
            let origin = layout.column(area)?.origin(pos);
            world.rect(origin, Vec2::splat(ROOM), REACH_FILL, PREVIEW_LAYER);
            let mut lines = self.cost_lines(cost);
            lines.extend(self.rule_lines(area, pos));
            Some(Hover {
                lines,
                above: origin + vec2(ROOM / 2.0, 0.0),
            })
        });

        // A room is being discovered: its position is settled, and once a room has been
        // drawn for it, so are its doors.
        if let Some((opening, tile)) = self.game.reveal.as_ref().and_then(Reveal::shown) {
            let (column, board) = layout
                .column(opening.area)
                .zip(self.game.house.board(opening.area))?;
            let origin = column.origin(opening.pos);
            let lines = match tile {
                None => {
                    placeholder(world, origin, PREVIEW_FILL, &[]);
                    return hover;
                }
                Some(tile) => {
                    let doors = door_colors(board, opening.pos, &tile.turned(self.game.turns));
                    placeholder(world, origin, PREVIEW_FILL, &doors);
                    vec![tile.name.clone()]
                }
            };
            return Some(Hover {
                lines,
                above: origin + vec2(ROOM / 2.0, 0.0),
            });
        }

        // At least two device pixels wide.
        let width = (2.0 / screen.camera.zoom).max(TILE / 8.0);
        for (area, pos) in self.game.reachable_rooms() {
            if let Some(column) = layout.column(area) {
                let inset = Vec2::splat(width / 2.0);
                outline(
                    world,
                    column.origin(pos) + inset,
                    ROOM - width,
                    width,
                    REACH_OUTLINE,
                    PREVIEW_LAYER,
                );
            }
        }
        for Opening { area, pos, .. } in self.game.openings() {
            if let Some(column) = layout.column(area) {
                let inset = Vec2::splat(width / 2.0);
                outline(
                    world,
                    column.origin(pos) + inset,
                    ROOM - width,
                    width,
                    LEGAL_OUTLINE,
                    PREVIEW_LAYER,
                );
            }
        }

        // Over a spot that a door leads to, which is not known to hold anything yet.
        let (area, pos) = under
            .filter(|_| placed.is_none())
            .and_then(|under| self.hovered(layout, under))?;
        let opening = self.game.opening_at(area, pos)?;
        let origin = layout.column(area)?.origin(pos);
        placeholder(world, origin, PREVIEW_FILL, &[]);
        let mut lines = vec!["Unexplored".to_owned()];
        lines.extend(self.cost_lines(opening.cost));
        Some(Hover {
            lines,
            above: origin + vec2(ROOM / 2.0, 0.0),
        })
    }

    /// What the hover text says about getting somewhere.
    fn cost_lines(&self, cost: u32) -> Vec<String> {
        vec![
            format!("Distance: {cost}"),
            format!("Remaining speed: {}", self.game.moves_left),
        ]
    }

    /// The markers on the rooms' walls, with how many of each when there are several.
    fn draw_markers(&self, ui: &mut DrawList, screen: &Screen) {
        for marker in self.wall_markers(screen.viewport) {
            let picture = marker.picture.and_then(|id| self.item_pictures.get(id));
            if let Some(&picture) = picture {
                // Lighter than a card's slot, so that a dark picture can be made out.
                let inside = crate::ui::layout::grow(marker.rect, -1.0);
                widgets::fill(ui, marker.rect, theme::EDGE, UI_LAYER);
                widgets::fill(ui, inside, MARKER_BACKING, UI_LAYER);
                let side = marker.rect.max - marker.rect.min;
                let min = marker.rect.min + 1.0;
                widgets::image(ui, picture, min, side - 2.0, UI_LAYER);
            }
            if marker.count > 1 {
                self.draw_count(ui, marker.rect, marker.count);
            }
        }
    }

    /// The number of things that a picture stands for, in its bottom right corner.
    fn draw_count(&self, ui: &mut DrawList, over: Rect, count: usize) {
        let text = count.to_string();
        let size = vec2(ui.text_width(self.font, &text, 1.0) + 1.0, 9.0);
        let min = (over.max - size).round();
        widgets::fill(ui, rect(min, size), BACKING, UI_LAYER);
        ui.text(
            self.font,
            &text,
            min + Vec2::splat(1.0),
            1.0,
            WHITE,
            UI_LAYER,
        );
    }

    /// The objects and item piles on the floors, among the rooms' things.
    fn draw_objects(&self, world: &mut DrawList, ui: &mut DrawList, screen: &Screen) {
        let layout = Layout::new(&self.game.house);
        for stood in self.stood(screen.viewport) {
            let cell = stood.standing.cell;
            let Some(column) = layout.column(stood.at.0) else {
                continue;
            };
            let at = column.origin(stood.at.1) + vec2(cell.col as f32, cell.row as f32) * TILE;
            if let Some(&picture) = self.item_pictures.get(Map::object_picture(&stood.standing)) {
                let mut sprite = Sprite::new(picture, at);
                sprite.layer = THING_LAYER + cell.row as i32;
                world.sprite(sprite);
            }
            let pile = stood.standing.object == Object::Pile;
            if pile || stood.standing.count > 1 {
                self.draw_count(ui, stood.rect, stood.standing.count);
            }
        }
    }

    /// The figures of the tokens that walk.
    fn draw_figures(&self, world: &mut DrawList, layout: &Layout) {
        for figure in &self.game.figures {
            let Some(token) = self.game.data.token(&figure.token) else {
                continue;
            };
            let look = self.monster_looks.get(&token.art_id());
            let sprite = look.and_then(|look| look.frame(figure.mob.pose()));
            let Some((sprite, spot)) = sprite.zip(Spot::of(layout, &figure.mob)) else {
                continue;
            };
            let mut sprite = Sprite::new(sprite, spot.at);
            sprite.layer = THING_LAYER + spot.near.row as i32;
            world.sprite(sprite);
        }
    }

    /// The numbers of the monsters (dimmed and marked `S` while stunned): over the head of
    /// one with a figure, and in place of one without.
    fn draw_tags(&self, ui: &mut DrawList, screen: &Screen) {
        for tag in self.monster_tags(screen.viewport) {
            let each = tag.monster;
            let color: Color = if each.monster.stunned {
                [90, 40, 40, 200]
            } else {
                [200, 40, 40, 255]
            };
            let mut text = if each.monster.stunned {
                format!("{}S", each.monster.token)
            } else {
                each.monster.token.to_string()
            };
            if !each.carried.is_empty() {
                text.push_str(&format!("+{}", each.carried.len()));
            }
            // A figure has only a small tag, which leaves it to be seen; one without is
            // its tag.
            let (min, size) = if tag.spot.is_some() {
                let small = vec2(ui.text_width(self.font, &text, 1.0) + 3.0, 11.0);
                ((tag.at - vec2(small.x / 2.0, small.y)).round(), small)
            } else {
                (tag.at - tag.size / 2.0, tag.size)
            };
            widgets::fill(ui, rect(min, size), color, UI_LAYER);
            ui.text(self.font, &text, min + vec2(2.0, 2.0), 1.0, WHITE, UI_LAYER);
        }
    }

    /// End turn, and whatever can be used in the room.
    fn draw_buttons(&self, ui: &mut DrawList, screen: &Screen) {
        let pointer = self
            .cursor
            .filter(|_| !self.dialog_open())
            .map(|at| at / screen.scale);
        let style = if self.game.idle() && !self.game.everyone_dead() {
            Style::Plain
        } else {
            Style::Disabled
        };
        let end = self.end_turn_button(screen.viewport);
        Button::new(end, "End turn", style).draw(ui, self.font, pointer, 1.0, UI_LAYER);
        for (_, text, rect) in self.fixture_buttons(screen.viewport) {
            let button = Button::new(rect, text, Style::Go);
            button.draw(ui, self.font, pointer, 1.0, UI_LAYER);
        }
        for (_, text, rect) in self.action_buttons(screen.viewport) {
            let button = Button::new(rect, text, Style::Go);
            button.draw(ui, self.font, pointer, 1.0, UI_LAYER);
        }
    }

    fn draw_stats(&self, ui: &mut DrawList, screen: &Screen, index: usize) {
        let panel = self.stat_panel(index, screen.viewport);
        let member = self.game.party.get(index).zip(self.looks.get(index));
        let Some((panel, (member, look))) = panel.zip(member) else {
            return;
        };
        let area = panel.rect;
        widgets::panel(ui, area, look.color, PANEL_LAYER);
        if self.pinned == Some(index) {
            widgets::outline(ui, area, lighten(look.color, 0.4), PANEL_LAYER);
        }
        let title = area.min + Vec2::splat(STATS_PAD);
        let mut name = look.character.name.clone();
        if let Some(side) = self.side_label(index) {
            name.push_str(" - ");
            name.push_str(side);
        }
        if self.game.has_escaped(index) {
            name.push_str(" (escaped)");
        } else if member.dead {
            name.push_str(" (dead)");
        }
        ui.text(self.font, &name, title, 1.0, WHITE, PANEL_LAYER);
        for (row, stat) in Stat::ALL.into_iter().enumerate() {
            let top = area.min + vec2(STATS_PAD, STATS_HEADER + row as f32 * STAT_ROW);
            let at = top + vec2(0.0, 14.0);
            ui.text(self.font, stat.name(), at, 1.0, WHITE, PANEL_LAYER);
            // The middle of the death end.
            let start = top + vec2(STAT_NAMES + TRACK_STEP / 2.0, 18.0);
            self.draw_track(ui, start, member.stats.get(stat), look.color);
        }
        if let Some(at) = panel.conditions {
            let names: Vec<String> = member.conditions.iter().map(|c| c.name.clone()).collect();
            ui::lines(ui, self.font, &names, at, theme::DANGER, PANEL_LAYER);
        }
        let pointer = self.cursor.map(|at| at / screen.scale);
        let mut hovered = None;
        for slot in &panel.slots {
            let Some(item) = member.inventory.get(slot.serial) else {
                continue;
            };
            let over = pointer.is_some_and(|at| ui::contains(slot.rect, at));
            let usable = index == self.game.active && self.game.can_use(item);
            let opens = index == self.game.active && self.can_open_items();
            let edge = if usable && over {
                WHITE
            } else if usable {
                theme::ACCENT
            } else {
                theme::EDGE
            };
            if let Some(&picture) = self.item_pictures.get(&item.id) {
                widgets::slot(ui, slot.rect, picture, edge, PANEL_LAYER);
            }
            if over {
                let how = if opens { " Click for options." } else { "" };
                let tip = format!("{}: {}{how}", item.name, item_rules(item));
                hovered = Some((tip, slot.rect));
            }
        }
        if let Some((tip, over)) = hovered {
            // Under the whole panel, so as not to hide the other slots.
            let anchor = rect(
                vec2(over.min.x, over.min.y),
                vec2(over.max.x - over.min.x, area.max.y - over.min.y),
            );
            let window = screen.viewport / screen.scale;
            widgets::tooltip(ui, self.font, &[tip], anchor, window);
        }
    }

    /// A stat track running right from a skull at `start`, with an arrow over where it
    /// is.
    fn draw_track(&self, ui: &mut DrawList, start: Vec2, track: &Track, color: Color) {
        let point = |level: usize| start + vec2(level as f32 * TRACK_STEP, 0.0);
        let end = point(track.values().len());
        ui.line(start, end, 2.0, theme::EDGE, PANEL_LAYER);
        icon(ui, self.skull, start, vec2(0.5, 0.5), WHITE);
        for (level, value) in (1..).zip(track.values()) {
            let at = point(level);
            let tick = at - vec2(1.0, 3.0);
            ui.rect(tick, vec2(2.0, 6.0), theme::EDGE, PANEL_LAYER);
            let text = value.to_string();
            let width = ui.text_width(self.font, &text, 1.0);
            let under = (at + vec2(-width / 2.0, 5.0)).round();
            let shade = if level == track.level() {
                WHITE
            } else {
                DIMMED
            };
            ui.text(self.font, &text, under, 1.0, shade, PANEL_LAYER);
        }
        // Clear of the skull, which is taller than a tick.
        let lift = if track.is_dead() { 9.0 } else { 3.0 };
        let tip = point(track.level()) - vec2(0.0, lift);
        icon(ui, self.arrow, tip, vec2(0.5, 1.0), color);
    }

    fn draw_minimap(&self, ui: &mut DrawList, screen: &Screen, layout: &Layout) {
        let minimap = self.minimap(screen.viewport);
        widgets::border(ui, minimap.rect, MINIMAP_PAD, BACKING, UI_LAYER);
        let fill = |ui: &mut DrawList, min: Vec2, max: Vec2, color| {
            let (min, max) = (minimap.to_map(min), minimap.to_map(max));
            ui.rect(min, max - min, color, UI_LAYER);
        };
        for column in &layout.columns {
            let content = layout.content();
            let min = vec2(column.left, content.min.y + ROOM / 2.0);
            let max = vec2(column.right, content.max.y - ROOM / 2.0);
            fill(ui, min, max, MINI_BOARD);
        }
        // A little smaller than the room, so that neighbours stay distinct.
        let inset = Vec2::splat(ROOM / 16.0);
        for board in self.game.house.boards() {
            let Some(column) = layout.column(board.area()) else {
                continue;
            };
            for (pos, _) in board.rooms() {
                let origin = column.origin(pos);
                let far = origin + Vec2::splat(ROOM) - inset;
                fill(ui, origin + inset, far, MINI_ROOM);
            }
        }
        let shown = (!self.veiled()).then(|| (self.game.reachable_rooms(), self.game.openings()));
        let (reach, openings) = shown.unwrap_or_default();
        for (area, pos) in reach {
            if let Some(column) = layout.column(area) {
                let min = minimap.to_map(column.origin(pos) + inset);
                let side = minimap.to_map(column.origin(pos) + ROOM - inset).x - min.x;
                outline(ui, min, side, 1.0, REACH_OUTLINE, UI_LAYER);
            }
        }
        for Opening { area, pos, .. } in openings {
            if let Some(column) = layout.column(area) {
                let min = minimap.to_map(column.origin(pos) + inset);
                let side = minimap.to_map(column.origin(pos) + ROOM - inset).x - min.x;
                outline(ui, min, side, 1.0, LEGAL_OUTLINE, UI_LAYER);
            }
        }
        // The active one last, so their mark is on top.
        let order = (0..self.game.party.len())
            .cycle()
            .skip(self.game.active + 1);
        for (turn, index) in order.take(self.game.party.len()).enumerate() {
            if self.hidden_now(index) {
                continue;
            }
            let Some((member, look)) = self.game.party.get(index).zip(self.looks.get(index)) else {
                continue;
            };
            let Some(spot) = Spot::of(layout, &member.mob).filter(|_| !member.dead) else {
                continue;
            };
            let side = if turn + 1 == self.game.party.len() {
                5.0
            } else {
                3.0
            };
            let min = (minimap.to_map(spot.center()) - side / 2.0).round();
            let mark = rect(min, Vec2::splat(side));
            widgets::border(ui, mark, 1.0, MARK_EDGE, UI_LAYER);
            widgets::fill(ui, mark, look.color, UI_LAYER);
        }
        let view = minimap.view(screen.camera, screen.viewport);
        widgets::outline(ui, view, WHITE, UI_LAYER);
    }

    /// How far right the status at the top may reach: short of the minimap and its panel.
    pub(crate) fn status_width(&self, viewport: Vec2) -> f32 {
        self.minimap(viewport).rect.min.x - MINIMAP_PAD - 8.0
    }

    /// Whose portrait goes where, as a place in `party`, and how large, in UI units. Those
    /// playing are in turn order from the left: the active one full size, then the others.
    pub(crate) fn portraits(&self, viewport: Vec2) -> Vec<(usize, Vec2, f32)> {
        let right = self.status_width(viewport);
        let small = PORTRAIT * WAITING;
        let start = 8.0 + PORTRAIT + 10.0;
        let mut at = vec2(start, 8.0);
        let order = (0..self.game.party.len()).cycle().skip(self.game.active);
        order
            .take(self.game.party.len())
            .enumerate()
            .map(|(turn, index)| {
                if turn == 0 {
                    return (index, Vec2::splat(8.0), PORTRAIT);
                }
                if at.x + small > right - 8.0 && at.x > start {
                    at = vec2(start, at.y + small + PORTRAIT_GAP);
                }
                let min = at;
                at.x += small + PORTRAIT_GAP;
                (index, min, small)
            })
            .collect()
    }

    /// What the status line says: how the haunt ended, what is being asked or told, the
    /// room being placed, or the haunt's banner.
    pub(crate) fn status_text(&self) -> String {
        let drawn = self.game.reveal.as_ref().and_then(Reveal::shown);
        match drawn {
            _ if self.game.outcome().is_some() => self
                .game
                .outcome()
                .map(rules::game::Outcome::text)
                .unwrap_or_default(),
            _ if self.game.everyone_dead() && self.game.escaped().is_empty() => {
                "Everyone is dead".to_owned()
            }
            _ if self.game.everyone_dead() => "Nobody is left in the house".to_owned(),
            // A haunt's question holds everything up, so no passing notice may hide it.
            _ if self.game.asking().is_some() => self.question().unwrap_or_default(),
            _ if self.notice().is_some() => self.notice().unwrap_or_default().to_owned(),
            _ if self.question().is_some() => self.question().unwrap_or_default(),
            Some((_, Some(tile))) => {
                let areas: Vec<&str> = tile.areas.iter().map(|area| area.title()).collect();
                let turn = "Q/E turns it, click the spot to place it";
                format!("{} ({}): {turn}", tile.name, areas.join(", "))
            }
            Some((_, None)) => "Drawing a room".to_owned(),
            None if self.game.house.ended() => "No rooms are left to discover".to_owned(),
            None if self.veiled() => "You are unseen: hold P to see yourself".to_owned(),
            None => self.game.haunt_banner().unwrap_or_default(),
        }
    }

    /// Where the text at the top goes, in UI units, so that drawing it and pointing at it
    /// agree.
    pub(crate) fn status_layout(&self, table: &SpriteTable, viewport: Vec2) -> StatusLayout {
        let status = self.status_text();
        let mut counts = format!(
            "Deck: {}  Discard: {}",
            self.game.house.deck_len(),
            self.game.house.discard_len()
        );
        if let Some(hud) = self.game.haunt_hud() {
            counts = format!("{hud}  {counts}");
        }
        // Everything up here stays to the left of the minimap and its panel. The portraits
        // come first, in turn order, with the text under them.
        let room = self.status_width(viewport);
        let width = room - 16.0;
        // The large font, unless that takes more than two lines or splits no further.
        let large = wrap(table, self.font, &status, 2.0, width);
        let fits = large.len() <= 2
            && large
                .iter()
                .all(|line| table.text_width(self.font, line, 2.0) <= width);
        let (scale, lines) = if fits {
            (2.0, large)
        } else {
            (1.0, wrap(table, self.font, &status, 1.0, width))
        };
        let counts = wrap(table, self.font, &counts, 1.0, width);
        let omen = wrap(table, self.font, &self.omen_line(), 1.0, width);
        let portraits = self.portraits(viewport);
        // The active one's name goes beside their portrait, under any waiting their turn.
        let left = 8.0 + PORTRAIT + 10.0;
        let name_top = portraits
            .iter()
            .skip(1)
            .map(|&(_, min, size)| min.y + size + 8.0)
            .fold(8.0, f32::max);
        let mut name = self
            .looks
            .get(self.game.active)
            .map_or_else(Vec::new, |member| {
                wrap(
                    table,
                    self.font,
                    &member.character.name,
                    1.0,
                    room - left - 8.0,
                )
            });
        name.push(format!("Speed: {} left", self.game.moves_left));
        let below = (name_top + 10.0 * name.len() as f32)
            // Room for "Active" under the first portrait.
            .max(8.0 + PORTRAIT + 14.0)
            + 6.0;
        let text = below + 10.0 * scale * lines.len() as f32 + 6.0;
        let omen_top = text + 10.0 * counts.len() as f32;
        let height = omen_top + 10.0 * omen.len() as f32 + 6.0;
        StatusLayout {
            room,
            portraits,
            left,
            name,
            name_top,
            scale,
            lines,
            below,
            counts,
            text,
            omen_rect: rect(
                vec2(8.0, omen_top),
                vec2(room - 16.0, 10.0 * omen.len() as f32),
            ),
            omen,
            height,
        }
    }

    fn draw_status(&self, ui: &mut DrawList, screen: &Screen) {
        let size = screen.viewport / screen.scale;
        let StatusLayout {
            room,
            portraits,
            left,
            name,
            name_top,
            scale,
            lines,
            below,
            counts,
            text,
            omen,
            omen_rect,
            height,
        } = self.status_layout(ui.table(), screen.viewport);
        ui.rect(Vec2::ZERO, vec2(room, height), BACKING, UI_LAYER);

        let hovered = self.hovered_portrait(screen.viewport);
        for &(index, min, size) in &portraits {
            let Some((member, look)) = self.game.party.get(index).zip(self.looks.get(index)) else {
                continue;
            };
            // Whose turn it is, and who the pointer is on, stand out in their color.
            let marked = index == self.game.active || hovered == Some(index);
            let (edge, color) = if marked {
                (4.0, lighten(look.color, 0.3))
            } else {
                (2.0, look.color)
            };
            widgets::border(ui, rect(min, Vec2::splat(size)), edge, color, UI_LAYER);
            let mut portrait = Sprite::new(look.character.portrait, min);
            portrait.scale = Vec2::splat(size / PORTRAIT);
            portrait.layer = UI_LAYER;
            ui.sprite(portrait);
            if member.dead {
                let middle = min + Vec2::splat(size / 2.0);
                let tint = WHITE;
                let symbol = if self.game.has_escaped(index) {
                    self.escaped
                } else {
                    self.skull
                };
                widgets::icon(
                    ui,
                    symbol,
                    middle,
                    vec2(0.5, 0.5),
                    size * 0.6,
                    tint,
                    UI_LAYER,
                );
            }
        }
        let under_active = vec2(8.0 + PORTRAIT / 2.0, 8.0 + PORTRAIT + 5.0);
        label(
            ui,
            self.font,
            &["Active".to_owned()],
            under_active,
            1.0,
            UI_LAYER,
        );
        let name_color = self
            .looks
            .get(self.game.active)
            .map_or(WHITE, |member| lighten(member.color, 0.3));
        ui::lines(
            ui,
            self.font,
            &name,
            vec2(left, name_top),
            name_color,
            UI_LAYER,
        );
        ui::scaled_lines(
            ui,
            self.font,
            &lines,
            vec2(8.0, below),
            scale,
            WHITE,
            UI_LAYER,
        );
        ui::lines(ui, self.font, &counts, vec2(8.0, text), WHITE, UI_LAYER);
        ui::lines(ui, self.font, &omen, omen_rect.min, WHITE, UI_LAYER);

        let help = wrap(ui.table(), self.font, HELP, 1.0, size.x - 16.0);
        let top = size.y - 10.0 * help.len() as f32 - 6.0;
        let backing = rect(vec2(0.0, top - 6.0), vec2(size.x, size.y - top + 6.0));
        widgets::fill(ui, backing, BACKING, UI_LAYER);
        ui::lines(ui, self.font, &help, vec2(8.0, top), WHITE, UI_LAYER);
    }
}
