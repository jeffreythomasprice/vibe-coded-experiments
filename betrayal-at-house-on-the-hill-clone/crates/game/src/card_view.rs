//! The card on screen: where its parts go, for drawing it and for clicking them.

use camera::Rect;
use cards::{
    Answer, Banner, Face, Resolution, Step, Target, condition_rules, describe_all, fixture_rules,
    item_rules, outcome_range, outcome_text,
};
use data::{DamageKind, Outcome, Stat};
use glam::{Vec2, vec2};

use crate::gfx::{Color, DrawList, FontId, SpriteId, SpriteTable, WHITE};
use crate::room_card_view::RoomLayout;
use crate::ui::dice;
use crate::ui::layout::{self, Column};
use crate::ui::widgets::{self, Button, Style};
use crate::ui::{self, CARD_LAYER, theme, ui_scale, wrap};

pub(crate) const WIDTH: f32 = 320.0;
const PAD: f32 = 10.0;
/// The column of a chart that holds the totals.
const RANGE: f32 = 36.0;
const PICTURE: f32 = 48.0;
const BUTTON_HEIGHT: f32 = 22.0;

/// What a button on a card does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Control {
    Answer(Answer),
    /// Gives the first of the two damaged stats this much of the damage.
    Share(u32),
    Continue,
    /// From reading the card to the pick on the map that it asks for.
    BeginPick,
    /// Cheat: rolls the dice so that they come to this total.
    Force(u32),
    /// Cheat: the same for the dice of the attack that is defended against.
    ForceAttack(u32),
    /// From a card being read again to the room it came from.
    Back,
}

/// One line of a card's chart, or of its rules.
struct Row {
    rect: Rect,
    range: String,
    lines: Vec<String>,
    lit: bool,
}

pub(crate) struct CardLayout {
    pub(crate) panel: Rect,
    /// Where the dice start, under the buttons.
    pub(crate) dice_top: f32,
    banner: &'static str,
    name: (Vec<String>, Vec2),
    picture: Option<(SpriteId, Rect)>,
    flavor: (Vec<String>, Vec2),
    text: (Vec<String>, Vec2),
    rows: Vec<Row>,
    pub(crate) status: (Vec<String>, Vec2),
    /// The damage split: a name and share for each of the two stats.
    shares: Vec<(String, Vec2)>,
    pub(crate) buttons: Vec<(Button, Control)>,
    /// A room shown to the right of the card, as one with it.
    beside: Option<RoomLayout>,
}

/// What a card is shown with beyond what its resolution knows.
pub(crate) struct CardContext<'a> {
    pub font: FontId,
    /// The name and color of whoever the card is waiting on.
    pub member: Option<(&'a str, Color)>,
    /// The name of whoever last rolled.
    pub roller: Option<&'a str>,
    /// Every character's name, by place in the party.
    pub names: Vec<&'a str>,
    pub picture: Option<SpriteId>,
    /// The first stat's share of damage being split.
    pub split: u32,
    /// Whether the dice have come to rest, so that what they came to can be shown.
    pub settled: bool,
    /// How many dice each stat the card may check would roll for whoever it waits on.
    pub dice: Vec<(Stat, u32)>,
    /// The card is being read again, long after it was put away: it asks for nothing.
    pub review: bool,
    /// The card is another seat's: whose it is, and nothing here can act on it.
    pub waiting: Option<&'a str>,
    /// The cheats are on: a roll can be forced.
    pub cheats: bool,
}

/// What is being laid out: a card in play, or only the face of one that nothing came of.
#[derive(Clone, Copy)]
struct Subject<'a> {
    face: &'a Face,
    resolution: Option<&'a Resolution>,
}

/// The chart of a face, with `lit` the row that was rolled.
fn chart(outcomes: &[Outcome], lit: Option<usize>) -> Vec<(String, String, bool)> {
    outcomes
        .iter()
        .enumerate()
        .map(|(i, row)| {
            (
                outcome_range(outcomes, i),
                outcome_text(row),
                lit == Some(i),
            )
        })
        .collect()
}

/// The rows of rules on the face: ranges, what they say, and whether they are lit.
fn rules(subject: Subject, settled: bool) -> Vec<(String, String, bool)> {
    let face = subject.face;
    let rule = |text: String| (String::new(), text, false);
    let lit = subject
        .resolution
        .and_then(Resolution::rolled)
        .filter(|_| settled)
        .and_then(|rolled| rolled.outcome);

    if let Some(fixture) = &face.fixture {
        let mut rows = vec![rule(fixture_rules(fixture))];
        rows.extend(chart(&fixture.outcomes, None));
        return rows;
    }
    if let Some(condition) = &face.condition {
        return vec![rule(condition_rules(condition))];
    }
    if let Some(item) = &face.item {
        let mut rows = vec![rule(item_rules(item))];
        rows.extend(chart(&item.outcomes, None));
        return rows;
    }
    if face.banner == Banner::Condition
        && let [shaken, lasting] = &face.outcomes[..]
    {
        // Its chart is only the check; what matters is which side of it came up.
        return vec![
            (
                format!("{}+", shaken.at_least),
                "You shake it off".to_owned(),
                lit == Some(0),
            ),
            (
                outcome_range(&face.outcomes, 1),
                if lasting.effects.is_empty() {
                    "It lasts".to_owned()
                } else {
                    describe_all(&lasting.effects)
                },
                lit == Some(1),
            ),
        ];
    }
    if face.outcomes.is_empty() {
        vec![rule(describe_all(&face.effects))]
    } else {
        chart(&face.outcomes, lit)
    }
}

/// What a card says, as lines of text: its name, story, printed text and chart or rules.
/// This is the card as it is shown when used, for reading it without using it.
pub(crate) fn face_lines(face: &Face) -> Vec<String> {
    let mut lines = vec![face.name.clone()];
    if !face.flavor.is_empty() {
        lines.push(face.flavor.clone());
    }
    if !face.text.is_empty() {
        lines.push(face.text.clone());
    }
    let subject = Subject {
        face,
        resolution: None,
    };
    for (range, text, _) in rules(subject, false) {
        lines.push(if range.is_empty() {
            text
        } else {
            format!("{range}  {text}")
        });
    }
    lines
}

/// What the card is waiting for, in words.
fn status(resolution: &Resolution, context: &CardContext) -> Vec<String> {
    // What a card for several came to for those it is done with.
    let mut status: Vec<String> = resolution
        .log()
        .iter()
        .map(|(member, said)| {
            let name = context.names.get(*member).copied().unwrap_or("Someone");
            format!("{name}: {said}")
        })
        .collect();
    status.extend(resolution.notes().iter().cloned());
    let logged = |member| resolution.log().iter().any(|(logged, _)| *logged == member);
    let rolled = resolution.rolled().filter(|rolled| !logged(rolled.member));
    if let Some(rolled) = rolled.filter(|_| context.settled) {
        let total = cards::dice::total(&rolled.faces);
        let who = context.roller.unwrap_or("Someone");
        status.push(format!("{who} rolled {total}"));
    }
    if let Some(name) = context.waiting {
        status.push(format!("Waiting for {name}"));
        return status;
    }
    if context.review {
        return status;
    }
    let who = context.member.map_or("", |(name, _)| name);
    match resolution.step() {
        Step::Offer => {
            status.extend(resolution.face().prompt.clone());
            // Said before it is accepted, so that taking it up is an informed choice.
            let face = resolution.face();
            let names: Vec<&str> = context.dice.iter().map(|(stat, _)| stat.name()).collect();
            let counts: Vec<String> = context.dice.iter().map(|(_, n)| n.to_string()).collect();
            if !names.is_empty() {
                let (names, counts) = (names.join(" or "), counts.join(" or "));
                status.push(format!("{who}: {names} check, {counts} dice"));
            } else if let Some(dice) = face.roll {
                status.push(format!("{who}: roll {dice} dice"));
            }
        }
        Step::ChooseStat(_) => status.push(format!("{who}: which will you check?")),
        Step::Roll { stat, dice } => status.push(match stat {
            Some(stat) => format!("{who}: {} check, {dice} dice", stat.name()),
            None => format!("{who}: roll {dice} dice"),
        }),
        Step::Choose { prompt, .. } => status.push(format!("{who}: {}", prompt.to_lowercase())),
        Step::PickStat { amount, .. } => {
            status.push(format!("{who}: choose a stat for {amount:+}"))
        }
        Step::Split { kind, amount, .. } => {
            let kind = match kind {
                DamageKind::Physical => "physical",
                DamageKind::Mental => "mental",
            };
            status.push(format!("{who}: split {amount} {kind} damage"));
        }
        Step::Target(target) => status.push(format!("{who}: {}", pick_next(target))),
        Step::Done => {}
    }
    status
}

/// The button that goes from a card to the pick it asks for.
fn pick_label(target: &Target) -> &'static str {
    match target {
        Target::Spot(_) => "Move the room",
        Target::NewRoom(_) => "Place the room",
        Target::Link { .. } => "Choose the other end",
        Target::Doorway => "Choose a doorway",
        Target::Explorer => "Choose an explorer",
        Target::Room { .. } | Target::AnyRoom | Target::OneOf(_) | Target::Adjacent { .. } => {
            "Choose a room"
        }
    }
}

/// What the card says is coming, once it is read.
fn pick_next(target: &Target) -> &'static str {
    match target {
        Target::Spot(_) => "you will pick where the room goes",
        Target::NewRoom(_) => "you will pick where the room goes",
        Target::Link { .. } => "you will pick the other end",
        Target::Doorway => "you will pick a doorway",
        Target::Explorer => "you will pick a room with an explorer",
        Target::Room { .. } | Target::AnyRoom | Target::OneOf(_) | Target::Adjacent { .. } => {
            "you will pick a room"
        }
    }
}

/// The buttons for what the card is waiting for.
fn controls(resolution: &Resolution, split: u32, cheats: bool) -> Vec<(String, Style, Control)> {
    let go = |text: String, answer| (text, Style::Go, Control::Answer(answer));
    let plain = |text: String, answer| (text, Style::Plain, Control::Answer(answer));
    let stats = |options: &[Stat]| {
        options
            .iter()
            .map(|&stat| plain(stat.name().to_owned(), Answer::Stat(stat)))
            .collect()
    };
    match resolution.step() {
        Step::Offer => vec![
            go("Yes".to_owned(), Answer::Accept),
            plain("Leave it".to_owned(), Answer::Decline),
        ],
        Step::ChooseStat(options) | Step::PickStat { options, .. } => stats(options),
        Step::Roll { dice, .. } => {
            let mut buttons = vec![go(format!("Roll {dice} dice"), Answer::Roll)];
            if cheats {
                // Every total the dice can come to, to force.
                buttons.extend(
                    (0..=2 * *dice)
                        .map(|total| (format!("={total}"), Style::Plain, Control::Force(total))),
                );
                if let Some(strength) = resolution.defending_against() {
                    buttons.extend((0..=2 * strength).map(|total| {
                        (
                            format!("Attack ={total}"),
                            Style::Plain,
                            Control::ForceAttack(total),
                        )
                    }));
                }
            }
            buttons
        }
        Step::Choose { options, .. } => options
            .iter()
            .enumerate()
            .map(|(place, label)| plain(label.clone(), Answer::Option(place)))
            .collect(),
        Step::Split { .. } => vec![go("Confirm".to_owned(), Answer::Split(split))],
        Step::Target(target) => {
            vec![(pick_label(target).to_owned(), Style::Go, Control::BeginPick)]
        }
        Step::Done => vec![("Continue".to_owned(), Style::Go, Control::Continue)],
    }
}

impl CardLayout {
    /// The card with its flavor, or without it if the card and its buttons would not
    /// fit on the screen with it.
    pub fn new(
        resolution: &Resolution,
        context: &CardContext,
        table: &SpriteTable,
        viewport: Vec2,
    ) -> Self {
        let subject = Subject {
            face: resolution.face(),
            resolution: Some(resolution),
        };
        Self::fitted(subject, context, table, viewport)
    }

    /// A card that was drawn and never resolved, to read.
    pub fn of_face(
        face: &Face,
        context: &CardContext,
        table: &SpriteTable,
        viewport: Vec2,
    ) -> Self {
        let subject = Subject {
            face,
            resolution: None,
        };
        Self::fitted(subject, context, table, viewport)
    }

    fn fitted(
        subject: Subject,
        context: &CardContext,
        table: &SpriteTable,
        viewport: Vec2,
    ) -> Self {
        let full = Self::lay_out(subject, context, table, viewport, true);
        if full.bottom() <= viewport.y / ui_scale(viewport) {
            full
        } else {
            Self::lay_out(subject, context, table, viewport, false)
        }
    }

    /// The lowest edge of the card or its buttons.
    fn bottom(&self) -> f32 {
        let buttons = self.buttons.iter().map(|(button, _)| button.rect.max.y);
        buttons.fold(self.panel.max.y, f32::max)
    }

    fn lay_out(
        subject: Subject,
        context: &CardContext,
        table: &SpriteTable,
        viewport: Vec2,
        flavored: bool,
    ) -> Self {
        let font = context.font;
        let window = viewport / ui_scale(viewport);
        let Subject { face, resolution } = subject;
        let inner = WIDTH - 2.0 * PAD;
        let left = ((window.x - WIDTH) / 2.0).round();
        // Laid out from zero, then moved to the middle once the height is known.
        let mut column = Column::new(vec2(left + PAD, PAD), inner, 6.0);
        let tall = |lines: &[String]| 10.0 * lines.len() as f32;
        let wrapped = |text: &str, scale: f32, width: f32| wrap(table, font, text, scale, width);

        column.next(8.0);
        let name = wrapped(&face.name, 2.0, inner);
        let name_at = column.next(2.0 * tall(&name)).min;
        let picture = context.picture.map(|sprite| {
            let row = column.next(PICTURE);
            let at = vec2(row.min.x + (inner - PICTURE) / 2.0, row.min.y);
            (sprite, layout::rect(at.round(), Vec2::splat(PICTURE)))
        });
        let flavor = if flavored {
            wrapped(&face.flavor, 1.0, inner)
        } else {
            Vec::new()
        };
        // A card without any takes no room for it, nor the gap after.
        let flavor_at = if flavor.is_empty() {
            Vec2::ZERO
        } else {
            column.next(tall(&flavor)).min
        };
        let text = wrapped(&face.text, 1.0, inner);
        let text_at = column.next(tall(&text)).min;

        let rows: Vec<Row> = rules(subject, context.settled)
            .into_iter()
            .map(|(range, text, lit)| {
                let indent = if range.is_empty() { 0.0 } else { RANGE };
                let lines = wrapped(&text, 1.0, inner - indent - 8.0);
                let rect = column.next(tall(&lines) + 6.0);
                Row {
                    rect,
                    range,
                    lines,
                    lit,
                }
            })
            .collect();

        let status: Vec<String> = resolution
            .map_or_else(Vec::new, |resolution| status(resolution, context))
            .iter()
            .flat_map(|line| wrapped(line, 1.0, inner))
            .collect();
        let status_at = column.next(tall(&status)).min;

        let mut buttons = Vec::new();
        let mut shares = Vec::new();
        if let Some(&Step::Split { amount, stats, .. }) = resolution.map(Resolution::step)
            && !context.review
            && context.waiting.is_none()
        {
            let split = context.split.min(amount);
            for (i, stat) in stats.into_iter().enumerate() {
                let share = if i == 0 { split } else { amount - split };
                let row = column.next(18.0);
                shares.push((
                    format!("{}: -{share}", stat.name()),
                    row.min + vec2(40.0, 5.0),
                ));
                // Each stat's buttons move a point from or to the other.
                let (less, more) = if i == 0 {
                    (split.checked_sub(1), (split < amount).then(|| split + 1))
                } else {
                    ((split < amount).then(|| split + 1), split.checked_sub(1))
                };
                let steps = [("-", less, 190.0), ("+", more, 214.0)];
                for (sign, to, x) in steps {
                    let style = if to.is_some() {
                        Style::Plain
                    } else {
                        Style::Disabled
                    };
                    let rect = layout::rect(row.min + vec2(x, 0.0), Vec2::splat(18.0));
                    let control = Control::Share(to.unwrap_or(split));
                    buttons.push((Button::new(rect, sign, style), control));
                }
            }
        }
        let height = (column.bottom() + PAD).round();

        // The buttons go under the card.
        let controls = match resolution {
            Some(_) if context.waiting.is_some() => Vec::new(),
            Some(resolution) if !context.review => {
                controls(resolution, context.split, context.cheats)
            }
            _ => vec![("Back".to_owned(), Style::Go, Control::Back)],
        };
        let widths: Vec<f32> = controls
            .iter()
            .map(|(text, ..)| {
                let least = if text.starts_with('=') { 30.0 } else { 70.0 };
                (table.text_width(font, text, 1.0) + 20.0).max(least)
            })
            .collect();
        // Buttons that do not fit across go on lines of their own.
        let room = window.x - 40.0;
        let mut lines: Vec<Vec<usize>> = vec![Vec::new()];
        let mut used = 0.0;
        for (place, width) in widths.iter().enumerate() {
            if used + width > room && used > 0.0 {
                lines.push(Vec::new());
                used = 0.0;
            }
            used += width + 6.0;
            if let Some(line) = lines.last_mut() {
                line.push(place);
            }
        }
        let mut controls: Vec<Option<(String, Style, Control)>> =
            controls.into_iter().map(Some).collect();
        for (row, line) in lines.iter().enumerate() {
            let total = line.iter().map(|&i| widths[i] + 6.0).sum::<f32>() - 6.0;
            let mut x = (window.x / 2.0 - total / 2.0).round();
            let y = height + 8.0 + row as f32 * (BUTTON_HEIGHT + 4.0);
            for &place in line {
                let Some((text, style, control)) = controls[place].take() else {
                    continue;
                };
                let rect = layout::rect(vec2(x, y), vec2(widths[place], BUTTON_HEIGHT));
                buttons.push((Button::new(rect, text, style), control));
                x += widths[place] + 6.0;
            }
        }
        let extra_lines = lines.len().saturating_sub(1) as f32 * (BUTTON_HEIGHT + 4.0);

        // Room is kept for the dice before they are thrown, so that nothing jumps.
        let under = 8.0 + BUTTON_HEIGHT + extra_lines + 8.0 + dice::ROW_HEIGHT;
        let top = ((window.y - height - under) / 2.0).max(4.0).round();
        let down = vec2(0.0, top);
        let moved = |rect: Rect| Rect {
            min: rect.min + down,
            max: rect.max + down,
        };
        Self {
            panel: moved(layout::rect(vec2(left, 0.0), vec2(WIDTH, height))),
            dice_top: top + height + under - dice::ROW_HEIGHT,
            banner: face.banner.title(),
            name: (name, name_at + down),
            picture: picture.map(|(sprite, rect)| (sprite, moved(rect))),
            flavor: (flavor, flavor_at + down),
            text: (text, text_at + down),
            rows: rows
                .into_iter()
                .map(|row| Row {
                    rect: moved(row.rect),
                    ..row
                })
                .collect(),
            status: (status, status_at + down),
            shares: shares
                .into_iter()
                .map(|(text, at)| (text, at + down))
                .collect(),
            buttons: buttons
                .into_iter()
                .map(|(button, control)| {
                    let rect = moved(button.rect);
                    (Button { rect, ..button }, control)
                })
                .collect(),
            beside: None,
        }
    }

    /// Moves the card itself, not the buttons under it.
    fn shift_card(&mut self, by: Vec2) {
        let moved = |rect: Rect| Rect {
            min: rect.min + by,
            max: rect.max + by,
        };
        let under = self.panel.max.y;
        self.panel = moved(self.panel);
        self.name.1 += by;
        if let Some((_, rect)) = &mut self.picture {
            *rect = moved(*rect);
        }
        self.flavor.1 += by;
        self.text.1 += by;
        for row in &mut self.rows {
            row.rect = moved(row.rect);
        }
        self.status.1 += by;
        for (_, at) in &mut self.shares {
            *at += by;
        }
        // The damage split's buttons are in the card; the others are under it.
        for (button, _) in &mut self.buttons {
            if button.rect.min.y < under {
                button.rect = moved(button.rect);
            }
        }
    }

    /// The card with `room` beside it on the right, in one block in the middle of the
    /// screen, with the buttons under both. A screen too narrow for both keeps the card.
    pub fn with_room(mut self, room: RoomLayout, viewport: Vec2) -> Self {
        const SPACE: f32 = 10.0;
        const MARGIN: f32 = 20.0;
        let window = viewport / ui_scale(viewport);
        let card_width = self.panel.max.x - self.panel.min.x;
        let room_width = room.panel.max.x - room.panel.min.x;
        if card_width + room_width + SPACE + MARGIN > window.x {
            return self;
        }
        let card_height = self.panel.max.y - self.panel.min.y;
        let room_height = room.panel.max.y - room.panel.min.y;
        let tallest = card_height.max(room_height);
        // What is under the card: its buttons and the room kept for the dice.
        let under = self.dice_top + dice::ROW_HEIGHT - self.panel.max.y;
        let top = ((window.y - tallest - under) / 2.0).max(4.0).round();
        let left = ((window.x - card_width - room_width - SPACE) / 2.0).round();

        let to_card = vec2(left - self.panel.min.x, top - self.panel.min.y);
        let to_room = vec2(
            left + card_width + SPACE - room.panel.min.x,
            top - room.panel.min.y,
        );
        // The buttons stay in the middle of the screen, but go under the taller of the two.
        let down = top + tallest - self.panel.max.y;
        let bottom = self.panel.max.y;
        self.shift_card(to_card);
        for (button, _) in &mut self.buttons {
            if button.rect.min.y >= bottom {
                button.rect.min.y += down;
                button.rect.max.y += down;
            }
        }
        self.dice_top = top + tallest + under - dice::ROW_HEIGHT;
        self.beside = Some(room.shifted(to_room));
        self
    }

    /// The middle of the card, and of the room beside it if there is one.
    pub fn middle(&self) -> f32 {
        let right = self
            .beside
            .as_ref()
            .map_or(self.panel.max.x, |room| room.panel.max.x);
        ((self.panel.min.x + right) / 2.0).round()
    }

    /// The room shown beside the card, if one is.
    #[cfg(test)]
    pub(crate) fn room_beside(&self) -> Option<&RoomLayout> {
        self.beside.as_ref()
    }

    /// The button at `at`, in UI units.
    pub fn control_at(&self, at: Vec2) -> Option<Control> {
        let hit = self.buttons.iter().find(|(button, _)| button.hit(at));
        hit.map(|&(_, control)| control)
    }

    /// Whether `at` is on the card or one of its buttons.
    pub fn covers(&self, at: Vec2) -> bool {
        ui::contains(self.panel, at)
            || self.beside.as_ref().is_some_and(|room| room.covers(at))
            || self
                .buttons
                .iter()
                .any(|(button, _)| ui::contains(button.rect, at))
    }

    pub fn draw(&self, list: &mut DrawList, font: FontId, edge: Color, pointer: Option<Vec2>) {
        if let Some(room) = &self.beside {
            room.draw(list, font, pointer);
        }
        widgets::panel(list, self.panel, edge, CARD_LAYER);
        let middle = (self.panel.min.x + self.panel.max.x) / 2.0;
        let centered = |list: &mut DrawList, text: &str, y: f32, scale: f32, color: Color| {
            widgets::text_centered(list, font, text, vec2(middle, y), scale, color, CARD_LAYER);
        };
        let top = self.panel.min.y + PAD;
        centered(list, self.banner, top, 1.0, theme::DIMMED);
        let (name, at) = &self.name;
        for (row, line) in name.iter().enumerate() {
            centered(list, line, at.y + 20.0 * row as f32, 2.0, theme::ACCENT);
        }
        if let Some((sprite, rect)) = self.picture {
            widgets::image(list, sprite, rect.min, rect.max - rect.min, CARD_LAYER);
        }
        let (flavor, at) = &self.flavor;
        ui::lines(list, font, flavor, *at, theme::DIMMED, CARD_LAYER);
        ui::lines(list, font, &self.text.0, self.text.1, WHITE, CARD_LAYER);
        for row in &self.rows {
            let fill = if row.lit {
                theme::HIGHLIGHT
            } else {
                theme::BACKING
            };
            widgets::fill(list, row.rect, fill, CARD_LAYER);
            if row.lit {
                widgets::outline(list, row.rect, theme::ACCENT, CARD_LAYER);
            }
            let at = row.rect.min + vec2(4.0, 3.0);
            let indent = if row.range.is_empty() { 0.0 } else { RANGE };
            list.text(font, &row.range, at, 1.0, theme::ACCENT, CARD_LAYER);
            let at = at + vec2(indent, 0.0);
            ui::lines(list, font, &row.lines, at, WHITE, CARD_LAYER);
        }
        ui::lines(
            list,
            font,
            &self.status.0,
            self.status.1,
            theme::EDGE,
            CARD_LAYER,
        );
        for (text, at) in &self.shares {
            list.text(font, text, at.round(), 1.0, WHITE, CARD_LAYER);
        }
        for (button, _) in &self.buttons {
            button.draw(list, font, pointer, 1.0, CARD_LAYER);
        }
    }
}

fn link_name(kind: data::LinkKind) -> &'static str {
    match kind {
        data::LinkKind::SecretStairs => "secret stairs",
        data::LinkKind::SecretPassage => "secret passage",
        data::LinkKind::WallSwitch => "wall switch",
        data::LinkKind::Slide => "slide",
    }
}

/// What the player is asked to point at. `room` is the name of the room that was drawn,
/// if one was.
pub(crate) fn target_prompt(target: &Target, room: Option<&str>) -> String {
    let area = |area: Option<data::Area>| {
        area.map_or("this floor".to_owned(), |area| {
            format!("the {}", area.title().to_lowercase())
        })
    };
    match target {
        Target::Room { area: on, optional } => {
            let cancel = if *optional { " (Esc: cancel)" } else { "" };
            format!("Click a room on {} to go there{cancel}", area(*on))
        }
        Target::AnyRoom => "Click any room in the house to go there".to_owned(),
        Target::Doorway => "Click a blocked doorway of your room (Esc: cancel)".to_owned(),
        Target::Link { kind, .. } => format!(
            "Click a lit room for the other end of the {}",
            link_name(*kind)
        ),
        Target::OneOf(_) => "Click a lit room to go to".to_owned(),
        Target::Explorer => "Click a lit room with an explorer to go to".to_owned(),
        Target::Adjacent { .. } => "Click a lit room next door to move into".to_owned(),
        // Once the dice have said it moves, it has to.
        Target::Spot(_) => "Click a lit place for the room to move to".to_owned(),
        Target::NewRoom(on) => format!(
            "Click a lit place in {} to put the {} (Q/E: turn it)",
            area(Some(*on)),
            room.unwrap_or("room"),
        ),
    }
}

/// What was rolled to bring the player to a pick, and what it came to.
pub(crate) fn target_context(resolution: &Resolution, roller: Option<&str>) -> Option<String> {
    let rolled = resolution.rolled()?;
    let total = cards::dice::total(&rolled.faces);
    let who = roller.unwrap_or("Someone");
    let row = rolled
        .outcome
        .and_then(|row| resolution.face().outcomes.get(row));
    let said = row.map_or_else(|| "nothing happens".to_owned(), outcome_text);
    Some(format!("{who} rolled {total}: {said}"))
}
