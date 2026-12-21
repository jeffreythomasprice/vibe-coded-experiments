//! Drawing the map: the rooms in the world, and the text and labels over it in screen
//! space, where they stay the same size at any zoom.

use camera::{Camera, Rect};
use glam::{Vec2, vec2};
use house::{Link, Placement, Pos, Tile};
use rooms::Side;
use stats::{Stat, Track};

use crate::gfx::{Color, DrawList, FontId, Paint, Sprite, SpriteId, TILE, WHITE};
use crate::layout::{Layout, ROOM};
use crate::map::{Map, Member, Spot};
use crate::minimap::MINIMAP_PAD;
use crate::room_view::{THING_LAYER, XRAY_LAYER};

/// Over what hangs on the walls, and under the floor things.
const EXIT_LAYER: i32 = THING_LAYER - 1;
const PREVIEW_LAYER: i32 = 50;
pub(crate) const UI_LAYER: i32 = 100;

const BACKING: Color = [0, 0, 0, 190];
/// Nearly solid, as the stats go over text.
const STATS_BACKING: Color = [10, 10, 14, 245];
const DIMMED: Color = [150, 145, 135, 255];
const LEGAL_OUTLINE: Color = [200, 220, 160, 110];
const PREVIEW_FILL: Color = [110, 140, 220, 90];
const ILLEGAL_FILL: Color = [220, 60, 60, 110];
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
const PORTRAIT_EDGE: Color = [170, 160, 140, 255];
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
/// How solid a hidden character's shape is over what hides them.
const XRAY_ALPHA: u8 = 90;

/// Rooms narrower than this on screen go without their names.
const NAMED_FROM: f32 = 40.0;

/// Over the rest of the interface.
const STATS_LAYER: i32 = UI_LAYER + 1;
/// The column of stat names, wide enough for the longest.
const STAT_NAMES: f32 = 80.0;
/// Between the points of a stat track.
const TRACK_STEP: f32 = 18.0;
/// The height of one stat: the arrow, the track and its numbers.
const STAT_ROW: f32 = 34.0;
/// Above the first stat, for the character's name.
const STATS_HEADER: f32 = 22.0;
const STATS_PAD: f32 = 8.0;
/// The width and height of an icon.
const ICON: f32 = 16.0;

const HELP: &str = "Click a room: move there  Click a space: place room  Space: end turn  \
    Q/E: turn  Wheel or -/=: zoom  Right-drag/arrows: pan  Click a portrait: find them";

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
        label(ui, font, &self.lines, vec2(x, y), 1.0);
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

    /// Where a world point shows.
    fn at(&self, world: Vec2) -> Vec2 {
        (self.camera.world_to_screen(world, self.viewport) / self.scale).round()
    }

    /// How large a world length shows.
    fn length(&self, world: f32) -> f32 {
        world * self.camera.zoom / self.scale
    }
}

/// Whole, so that text stays crisp.
pub(crate) fn ui_scale(viewport: Vec2) -> f32 {
    if viewport.y >= 720.0 { 2.0 } else { 1.0 }
}

/// Breaks `text` between words so that no line is wider than `width`, if words allow.
pub(crate) fn wrap(
    list: &DrawList,
    font: FontId,
    text: &str,
    scale: f32,
    width: f32,
) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        match lines.last_mut() {
            Some(line) if list.text_width(font, &format!("{line} {word}"), scale) <= width => {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(word.to_owned()),
        }
    }
    lines
}

/// Text on a dark box, with the middle of its top at `top`.
pub(crate) fn label(list: &mut DrawList, font: FontId, lines: &[String], top: Vec2, scale: f32) {
    let line_height = 10.0 * scale;
    for (row, line) in lines.iter().enumerate() {
        let width = list.text_width(font, line, scale);
        let at = (top + vec2(-width / 2.0, row as f32 * line_height)).round();
        let pad = Vec2::splat(scale);
        list.rect(
            at - pad,
            vec2(width, 8.0 * scale) + 2.0 * pad,
            BACKING,
            UI_LAYER,
        );
        list.text(font, line, at, scale, WHITE, UI_LAYER);
    }
}

/// One of the interface's icons over the stats, with the `origin` part of it at `at`.
fn icon(list: &mut DrawList, id: SpriteId, at: Vec2, origin: Vec2, tint: Color) {
    let Some(size) = list.sprite_size(id) else {
        return;
    };
    let mut sprite = Sprite::new(id, at);
    sprite.scale = Vec2::splat(ICON) / size;
    sprite.origin = origin;
    sprite.tint = tint;
    sprite.layer = STATS_LAYER;
    list.sprite(sprite);
}

fn outline(list: &mut DrawList, min: Vec2, size: f32, width: f32, color: Color, layer: i32) {
    let corners = [
        min,
        min + vec2(size, 0.0),
        min + vec2(size, size),
        min + vec2(0.0, size),
    ];
    for (i, &from) in corners.iter().enumerate() {
        list.line(from, corners[(i + 1) % 4], width, color, layer);
    }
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
        let layout = Layout::new(&self.house);
        self.draw_boards(world, ui, screen, &layout);
        for (index, member) in self.party.iter().enumerate() {
            self.draw_member(world, screen, &layout, member, index == self.active);
        }
        let hover = self.draw_current(world, screen, &layout);
        self.draw_status(ui, screen);
        self.draw_minimap(ui, screen, &layout);
        self.draw_end_turn(ui, screen);
        // Last, so nothing covers it.
        if let Some(hover) = hover {
            hover.draw(ui, self.font, screen);
        }
        if let Some(index) = self.hovered_portrait(screen.viewport) {
            self.draw_stats(ui, screen, index);
        }
    }

    fn draw_boards(
        &self,
        world: &mut DrawList,
        ui: &mut DrawList,
        screen: &Screen,
        layout: &Layout,
    ) {
        for board in self.house.boards() {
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
                    let lines = wrap(ui, self.font, &room.tile.name, 1.0, width);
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
                    label(ui, self.font, &lines, top, 1.0);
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
            let title = wrap(ui, self.font, area.title(), scale, width);
            let height = 10.0 * scale * title.len() as f32 + 2.0;
            let above = screen.at(vec2(middle, layout.top)) - vec2(0.0, height);
            label(ui, self.font, &title, above, scale);
        }
    }

    /// Draws a character. While something in front hides them, their outline and a tint
    /// of their shape, in their color, show through it.
    fn draw_member(
        &self,
        world: &mut DrawList,
        screen: &Screen,
        layout: &Layout,
        member: &Member,
        active: bool,
    ) {
        let Some(spot) = Spot::of(layout, &member.mob) else {
            return;
        };
        let Some(id) = member.character.frame(member.mob.pose()) else {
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
        if !hidden {
            return;
        }
        let mut shade = sprite;
        shade.layer = XRAY_LAYER;
        shade.tint = member.color;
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

    fn draw_current(
        &self,
        world: &mut DrawList,
        screen: &Screen,
        layout: &Layout,
    ) -> Option<Hover> {
        let cursor = self.pointer_on_map(screen.viewport);
        let under = cursor.map(|at| screen.camera.screen_to_world(at, screen.viewport));
        // Over a placed room a click moves the active character, so leave the room in view.
        let placed = under
            .and_then(|under| layout.pick(under))
            .filter(|&(area, pos)| {
                let board = self.house.board(area);
                board.is_some_and(|board| board.room(pos).is_some())
            });
        let hover = placed.and_then(|(area, pos)| {
            let cost = self.move_cost(area, pos)?;
            let origin = layout.column(area)?.origin(pos);
            world.rect(origin, Vec2::splat(ROOM), REACH_FILL, PREVIEW_LAYER);
            Some(Hover {
                lines: self.cost_lines(cost),
                above: origin + vec2(ROOM / 2.0, 0.0),
            })
        });

        let Some(tile) = self.house.current() else {
            return hover;
        };
        // At least two device pixels wide.
        let width = (2.0 / screen.camera.zoom).max(TILE / 8.0);
        let revealable = self
            .house
            .placements(tile)
            .filter(|&placement| self.reveal_cost(placement).is_some());
        for Placement { area, pos, .. } in revealable {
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

        let Some(under) = under.filter(|_| placed.is_none()) else {
            return hover;
        };
        let turned: Tile = tile.turned(self.turns);
        let mut lines = vec![tile.name.clone()];
        let origin = match self.hovered(layout, under) {
            Some(placement) => {
                let (column, board) = layout
                    .column(placement.area)
                    .zip(self.house.board(placement.area))?;
                let origin = column.origin(placement.pos);
                let doors: Vec<(Side, Color)> = turned
                    .doors
                    .iter()
                    .map(|&side| {
                        let color = match board.link(placement.pos, side) {
                            Link::Connects => CONNECTS,
                            Link::Blocked => BLOCKED,
                            // The front door is only on a room already placed.
                            Link::Open | Link::Exit => OPEN,
                        };
                        (side, color)
                    })
                    .collect();
                let fill = if let Some(cost) = self.reveal_cost(placement) {
                    lines.extend(self.cost_lines(cost));
                    PREVIEW_FILL
                } else {
                    ILLEGAL_FILL
                };
                placeholder(world, origin, fill, &doors);
                origin
            }
            None => {
                let origin = under - Vec2::splat(ROOM / 2.0);
                let doors: Vec<(Side, Color)> =
                    turned.doors.iter().map(|&side| (side, OPEN)).collect();
                placeholder(world, origin, PREVIEW_FILL, &doors);
                origin
            }
        };
        Some(Hover {
            lines,
            above: origin + vec2(ROOM / 2.0, 0.0),
        })
    }

    /// What the hover text says about getting somewhere.
    fn cost_lines(&self, cost: u32) -> Vec<String> {
        vec![
            format!("Distance: {cost}"),
            format!("Remaining speed: {}", self.moves_left),
        ]
    }

    fn draw_end_turn(&self, ui: &mut DrawList, screen: &Screen) {
        let button = self.end_turn_button(screen.viewport);
        let size = button.max - button.min;
        let cursor = self.cursor.map(|at| at / screen.scale);
        let over =
            cursor.is_some_and(|at| at.cmpge(button.min).all() && at.cmple(button.max).all());
        ui.rect(button.min, size, BACKING, UI_LAYER);
        let corners = [
            button.min,
            vec2(button.max.x, button.min.y),
            button.max,
            vec2(button.min.x, button.max.y),
        ];
        let edge = if over { WHITE } else { PORTRAIT_EDGE };
        for (i, &from) in corners.iter().enumerate() {
            ui.line(from, corners[(i + 1) % 4], 1.0, edge, UI_LAYER);
        }
        let text = "End turn";
        let width = ui.text_width(self.font, text, 1.0);
        let at = (button.min + (size - vec2(width, 8.0)) / 2.0).round();
        ui.text(self.font, text, at, 1.0, WHITE, UI_LAYER);
    }

    /// Where the stats of the member at `index` in `party` go, in UI units: under
    /// their portrait, and kept on screen.
    pub(crate) fn stat_panel(&self, index: usize, viewport: Vec2) -> Option<Rect> {
        let mut portraits = self.portraits(viewport).into_iter();
        let (_, portrait, side) = portraits.find(|&(at, ..)| at == index)?;
        let points = self.party.get(index)?.stats.might.values().len() + 1;
        let size = vec2(
            2.0 * STATS_PAD + STAT_NAMES + points as f32 * TRACK_STEP,
            STATS_HEADER + Stat::ALL.len() as f32 * STAT_ROW + STATS_PAD / 2.0,
        );
        let right = self.status_width(viewport);
        let min = vec2(
            portrait.x.min(right - size.x).max(4.0),
            portrait.y + side + 6.0,
        );
        Some(Rect {
            min,
            max: min + size,
        })
    }

    fn draw_stats(&self, ui: &mut DrawList, screen: &Screen, index: usize) {
        let panel = self.stat_panel(index, screen.viewport);
        let Some((panel, member)) = panel.zip(self.party.get(index)) else {
            return;
        };
        let edge = Vec2::splat(2.0);
        let size = panel.max - panel.min;
        ui.rect(
            panel.min - edge,
            size + 2.0 * edge,
            member.color,
            STATS_LAYER,
        );
        ui.rect(panel.min, size, STATS_BACKING, STATS_LAYER);
        let title = panel.min + Vec2::splat(STATS_PAD);
        let name = &member.character.name;
        ui.text(self.font, name, title, 1.0, WHITE, STATS_LAYER);
        for (row, stat) in Stat::ALL.into_iter().enumerate() {
            let top = panel.min + vec2(STATS_PAD, STATS_HEADER + row as f32 * STAT_ROW);
            let at = top + vec2(0.0, 14.0);
            ui.text(self.font, stat.name(), at, 1.0, WHITE, STATS_LAYER);
            // The middle of the death end.
            let start = top + vec2(STAT_NAMES + TRACK_STEP / 2.0, 18.0);
            self.draw_track(ui, start, member.stats.get(stat), member.color);
        }
    }

    /// A stat track running right from a skull at `start`, with an arrow over where it
    /// is.
    fn draw_track(&self, ui: &mut DrawList, start: Vec2, track: &Track, color: Color) {
        let point = |level: usize| start + vec2(level as f32 * TRACK_STEP, 0.0);
        let end = point(track.values().len());
        ui.line(start, end, 2.0, PORTRAIT_EDGE, STATS_LAYER);
        icon(ui, self.skull, start, vec2(0.5, 0.5), WHITE);
        for (level, value) in (1..).zip(track.values()) {
            let at = point(level);
            let tick = at - vec2(1.0, 3.0);
            ui.rect(tick, vec2(2.0, 6.0), PORTRAIT_EDGE, STATS_LAYER);
            let text = value.to_string();
            let width = ui.text_width(self.font, &text, 1.0);
            let under = (at + vec2(-width / 2.0, 5.0)).round();
            let shade = if level == track.level() {
                WHITE
            } else {
                DIMMED
            };
            ui.text(self.font, &text, under, 1.0, shade, STATS_LAYER);
        }
        // Clear of the skull, which is taller than a tick.
        let lift = if track.is_dead() { 9.0 } else { 3.0 };
        let tip = point(track.level()) - vec2(0.0, lift);
        icon(ui, self.arrow, tip, vec2(0.5, 1.0), color);
    }

    fn draw_minimap(&self, ui: &mut DrawList, screen: &Screen, layout: &Layout) {
        let minimap = self.minimap(screen.viewport);
        let pad = Vec2::splat(MINIMAP_PAD);
        let panel = minimap.rect.size() + 2.0 * pad;
        ui.rect(minimap.rect.min - pad, panel, BACKING, UI_LAYER);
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
        for board in self.house.boards() {
            let Some(column) = layout.column(board.area()) else {
                continue;
            };
            for (pos, _) in board.rooms() {
                let origin = column.origin(pos);
                let far = origin + Vec2::splat(ROOM) - inset;
                fill(ui, origin + inset, far, MINI_ROOM);
            }
        }
        if let Some(tile) = self.house.current() {
            let revealable = self
                .house
                .placements(tile)
                .filter(|&placement| self.reveal_cost(placement).is_some());
            for Placement { area, pos, .. } in revealable {
                if let Some(column) = layout.column(area) {
                    let min = minimap.to_map(column.origin(pos) + inset);
                    let side = minimap.to_map(column.origin(pos) + ROOM - inset).x - min.x;
                    outline(ui, min, side, 1.0, LEGAL_OUTLINE, UI_LAYER);
                }
            }
        }
        // The active one last, so their mark is on top.
        let order = self.party.iter().cycle().skip(self.active + 1);
        for (turn, member) in order.take(self.party.len()).enumerate() {
            let Some(spot) = Spot::of(layout, &member.mob) else {
                continue;
            };
            let side = if turn + 1 == self.party.len() {
                5.0
            } else {
                3.0
            };
            let min = (minimap.to_map(spot.center()) - side / 2.0).round();
            let edge = Vec2::ONE;
            let framed = Vec2::splat(side) + 2.0 * edge;
            ui.rect(min - edge, framed, MARK_EDGE, UI_LAYER);
            ui.rect(min, Vec2::splat(side), member.color, UI_LAYER);
        }
        let view = minimap.view(screen.camera, screen.viewport);
        let [a, b] = [view.min, view.max];
        let corners = [a, vec2(b.x, a.y), b, vec2(a.x, b.y)];
        for (i, &from) in corners.iter().enumerate() {
            ui.line(from, corners[(i + 1) % 4], 1.0, WHITE, UI_LAYER);
        }
    }

    /// How far right the status at the top may reach: short of the minimap and its panel.
    fn status_width(&self, viewport: Vec2) -> f32 {
        self.minimap(viewport).rect.min.x - MINIMAP_PAD - 8.0
    }

    /// Whose portrait goes where, as a place in `party`, and how large, in UI units. Those
    /// playing are in turn order from the left: the active one full size, then the others.
    pub(crate) fn portraits(&self, viewport: Vec2) -> Vec<(usize, Vec2, f32)> {
        let right = self.status_width(viewport);
        let small = PORTRAIT * WAITING;
        let start = 8.0 + PORTRAIT + 10.0;
        let mut at = vec2(start, 8.0);
        let order = (0..self.party.len()).cycle().skip(self.active);
        order
            .take(self.party.len())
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

    fn draw_status(&self, ui: &mut DrawList, screen: &Screen) {
        let size = screen.viewport / screen.scale;
        let status = match (self.house.current(), self.house.ended()) {
            (Some(tile), _) => {
                let areas: Vec<&str> = tile.areas.iter().map(|area| area.title()).collect();
                format!("Next: {} ({})", tile.name, areas.join(", "))
            }
            (None, Some(reason)) => format!("Placement finished: {}", reason.message()),
            (None, None) => String::new(),
        };
        let counts = format!(
            "Deck: {}  Discard: {}",
            self.house.deck_len(),
            self.house.discard_len()
        );
        // Everything up here stays to the left of the minimap and its panel. The portraits
        // come first, in turn order, with the text under them.
        let room = self.status_width(screen.viewport);
        let width = room - 16.0;
        // The large font, unless that takes more than two lines or splits no further.
        let large = wrap(ui, self.font, &status, 2.0, width);
        let fits = large.len() <= 2
            && large
                .iter()
                .all(|line| ui.text_width(self.font, line, 2.0) <= width);
        let (scale, lines) = if fits {
            (2.0, large)
        } else {
            (1.0, wrap(ui, self.font, &status, 1.0, width))
        };
        let counts = wrap(ui, self.font, &counts, 1.0, width);
        let portraits = self.portraits(screen.viewport);
        // The active one's name goes beside their portrait, under any waiting their turn.
        let left = 8.0 + PORTRAIT + 10.0;
        let name_top = portraits
            .iter()
            .skip(1)
            .map(|&(_, min, size)| min.y + size + 8.0)
            .fold(8.0, f32::max);
        let mut name = self.party.get(self.active).map_or_else(Vec::new, |member| {
            wrap(
                ui,
                self.font,
                &member.character.name,
                1.0,
                room - left - 8.0,
            )
        });
        name.push(format!("Speed: {} left", self.moves_left));
        let below = (name_top + 10.0 * name.len() as f32)
            // Room for "Active" under the first portrait.
            .max(8.0 + PORTRAIT + 14.0)
            + 6.0;
        let text = below + 10.0 * scale * lines.len() as f32 + 6.0;
        let height = text + 10.0 * counts.len() as f32 + 6.0;
        ui.rect(Vec2::ZERO, vec2(room, height), BACKING, UI_LAYER);

        for &(index, min, size) in &portraits {
            let Some(member) = self.party.get(index) else {
                continue;
            };
            let edge = Vec2::splat(2.0);
            ui.rect(
                min - edge,
                Vec2::splat(size) + 2.0 * edge,
                member.color,
                UI_LAYER,
            );
            let mut portrait = Sprite::new(member.character.portrait, min);
            portrait.scale = Vec2::splat(size / PORTRAIT);
            portrait.layer = UI_LAYER;
            ui.sprite(portrait);
        }
        let under_active = vec2(8.0 + PORTRAIT / 2.0, 8.0 + PORTRAIT + 5.0);
        label(ui, self.font, &["Active".to_owned()], under_active, 1.0);
        for (row, line) in name.iter().enumerate() {
            let at = vec2(left, name_top + 10.0 * row as f32);
            ui.text(self.font, line, at, 1.0, PORTRAIT_EDGE, UI_LAYER);
        }
        for (row, line) in lines.iter().enumerate() {
            let at = vec2(8.0, below + 10.0 * scale * row as f32);
            ui.text(self.font, line, at, scale, WHITE, UI_LAYER);
        }
        for (row, line) in counts.iter().enumerate() {
            let at = vec2(8.0, text + 10.0 * row as f32);
            ui.text(self.font, line, at, 1.0, WHITE, UI_LAYER);
        }

        let help = wrap(ui, self.font, HELP, 1.0, size.x - 16.0);
        let top = size.y - 10.0 * help.len() as f32 - 6.0;
        ui.rect(
            vec2(0.0, top - 6.0),
            vec2(size.x, size.y - top + 6.0),
            BACKING,
            UI_LAYER,
        );
        for (row, line) in help.iter().enumerate() {
            let at = vec2(8.0, (top + 10.0 * row as f32).round());
            ui.text(self.font, line, at, 1.0, WHITE, UI_LAYER);
        }
    }
}
