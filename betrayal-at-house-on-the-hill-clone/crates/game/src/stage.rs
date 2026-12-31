//! The stack of scenes on screen, and what is passed to the one on top.

use data::GameData;
use glam::Vec2;

use crate::gfx::{Camera, DrawList, FontId, SpriteTable};
use crate::map::Key;
use crate::saves::Saves;
use crate::scene::{Ctx, Scene, Transition};
use crate::scenes::loading::Loading;
use crate::scenes::title::Title;
use crate::ui::ui_scale;

const GAME_DATA: &str = include_str!("../../../data.toml");

pub struct Stage {
    font: FontId,
    rng: fastrand::Rng,
    data: GameData,
    /// The scene on top is the one that gets what the player does.
    stack: Vec<Box<dyn Scene>>,
    /// The bundle with the sprites of the game has arrived.
    main_ready: bool,
}

impl Stage {
    pub fn new(table: &mut SpriteTable, seed: u64) -> Result<Self, data::ParseError> {
        let font = table.resolve_font("gameboy");
        let mut rng = fastrand::Rng::with_seed(seed);
        let data: GameData = GAME_DATA.parse()?;
        // A game that was kept comes back without the title in between.
        let first: Box<dyn Scene> = if Saves::default().present() {
            Box::new(Loading::resuming(font))
        } else {
            Box::new(Title::new(&mut Ctx {
                table,
                data: &data,
                rng: &mut rng,
                font,
                main_ready: false,
            }))
        };
        Ok(Self {
            font,
            rng,
            data,
            stack: vec![first],
            main_ready: false,
        })
    }

    /// Call once the sprites of the game are there.
    pub fn main_loaded(&mut self) {
        self.main_ready = true;
    }

    /// Hands `what` to the scene at `index` with the means to act, and returns what it
    /// asks for.
    fn run(
        &mut self,
        index: usize,
        table: &mut SpriteTable,
        what: &mut impl FnMut(&mut dyn Scene, &mut Ctx) -> Transition,
    ) -> Transition {
        let Some(scene) = self.stack.get_mut(index) else {
            return Transition::None;
        };
        let mut ctx = Ctx {
            table,
            data: &self.data,
            rng: &mut self.rng,
            font: self.font,
            main_ready: self.main_ready,
        };
        what(scene.as_mut(), &mut ctx)
    }

    /// Hands `what` to the top scene, or, if that passes it on, to the one under it, and
    /// does what is asked.
    fn with_top(
        &mut self,
        table: &mut SpriteTable,
        mut what: impl FnMut(&mut dyn Scene, &mut Ctx) -> Transition,
    ) {
        let top = self.stack.len().saturating_sub(1);
        let mut transition = self.run(top, table, &mut what);
        if matches!(transition, Transition::Pass) && top > 0 {
            transition = self.run(top - 1, table, &mut what);
            // That scene is not on top: all it may do is put something over itself.
            if !matches!(transition, Transition::Push(_)) {
                transition = Transition::None;
            }
        }
        self.apply(transition);
    }

    /// The scene under the top one, if the top one is seen through or lets input by.
    fn below(&mut self, wanted: impl Fn(&dyn Scene) -> bool) -> Option<&mut dyn Scene> {
        let top = self.stack.len().checked_sub(1)?;
        if !wanted(self.stack[top].as_ref()) {
            return None;
        }
        let below = self.stack.get_mut(top.checked_sub(1)?)?;
        Some(below.as_mut())
    }

    fn apply(&mut self, transition: Transition) {
        match transition {
            Transition::None | Transition::Pass => {}
            Transition::Push(scene) => {
                tracing::info!(scene = scene.name(), "pushing a scene");
                self.stack.push(scene);
            }
            Transition::Replace(scene) => {
                tracing::info!(scene = scene.name(), "replacing the scene");
                self.stack.pop();
                self.stack.push(scene);
            }
            Transition::Root(scene) => {
                tracing::info!(scene = scene.name(), "starting again from a scene");
                self.stack.clear();
                self.stack.push(scene);
            }
            Transition::Pop => {
                // The last scene stays; there is nothing to show without one.
                if self.stack.len() > 1 {
                    self.stack.pop();
                }
            }
        }
    }

    /// For tests.
    #[cfg(test)]
    fn top(&self) -> &'static str {
        self.stack.last().map_or("", |scene| scene.name())
    }

    pub fn update(&mut self, dt: f32, viewport: Vec2, table: &mut SpriteTable) {
        // A scene that is seen through is still going: the one under it may put
        // something over itself, such as the end screen, but nothing else.
        let top = self.stack.len().saturating_sub(1);
        if top > 0 && self.stack[top].updates_below() {
            let transition = self.run(top - 1, table, &mut |scene, ctx| {
                scene.update(ctx, dt, viewport)
            });
            if matches!(transition, Transition::Push(_)) {
                self.apply(transition);
            }
        }
        // What is on top may have changed.
        self.with_top(table, |scene, ctx| scene.update(ctx, dt, viewport));
    }

    pub fn cursor_moved(&mut self, to: Option<Vec2>, viewport: Vec2) {
        if let Some(scene) = self.below(|scene| scene.draws_below()) {
            scene.cursor_moved(to, viewport);
        }
        if let Some(scene) = self.stack.last_mut() {
            scene.cursor_moved(to, viewport);
        }
    }

    /// The left button was pressed.
    pub fn click(&mut self, table: &mut SpriteTable, viewport: Vec2) {
        self.with_top(table, |scene, ctx| scene.click(ctx, viewport));
    }

    /// The left button was released.
    pub fn release(&mut self) {
        if let Some(scene) = self.below(|scene| scene.input_below()) {
            scene.release();
        }
        if let Some(scene) = self.stack.last_mut() {
            scene.release();
        }
    }

    /// The right button was pressed or released.
    pub fn set_dragging(&mut self, dragging: bool, viewport: Vec2) {
        if let Some(scene) = self.below(|scene| scene.input_below()) {
            scene.set_dragging(dragging, viewport);
        }
        if let Some(scene) = self.stack.last_mut() {
            scene.set_dragging(dragging, viewport);
        }
    }

    pub fn wheel(&mut self, notches: f32, viewport: Vec2) {
        if let Some(scene) = self.below(|scene| scene.input_below()) {
            scene.wheel(notches, viewport);
        }
        if let Some(scene) = self.stack.last_mut() {
            scene.wheel(notches, viewport);
        }
    }

    pub fn key(
        &mut self,
        table: &mut SpriteTable,
        key: Key,
        pressed: bool,
        repeat: bool,
        viewport: Vec2,
    ) {
        self.with_top(table, |scene, ctx| {
            scene.key(ctx, key, pressed, repeat, viewport)
        });
    }

    pub fn release_all(&mut self) {
        if let Some(scene) = self.below(|scene| scene.draws_below()) {
            scene.release_all();
        }
        if let Some(scene) = self.stack.last_mut() {
            scene.release_all();
        }
    }

    /// The cameras for the two lists of [`Self::draw`].
    pub fn cameras(&self, viewport: Vec2) -> (Camera, Camera) {
        let scale = ui_scale(viewport);
        let ui = Camera {
            center: viewport / (2.0 * scale),
            zoom: scale,
        };
        // The first scene from the top that has a world of its own, through those that
        // are seen through.
        let mut world = ui;
        for scene in self.stack.iter().rev() {
            if let Some(camera) = scene.world_camera() {
                world = camera;
                break;
            }
            if !scene.draws_below() {
                break;
            }
        }
        (world, ui)
    }

    /// `time` is in seconds. Draws from the lowest scene that is seen through to the top.
    pub fn draw(&self, world: &mut DrawList, ui: &mut DrawList, viewport: Vec2, time: f32) {
        let mut first = self.stack.len().saturating_sub(1);
        while first > 0 && self.stack[first].draws_below() {
            first -= 1;
        }
        for scene in &self.stack[first..] {
            scene.draw(world, ui, viewport, time);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx::test_bundle;

    const VIEWPORT: Vec2 = Vec2::new(1600.0, 900.0);

    fn stage() -> (Stage, SpriteTable) {
        let mut table = SpriteTable::default();
        table.install(&test_bundle(&["white", "missing"]));
        let stage = Stage::new(&mut table, 1).expect("data parses");
        (stage, table)
    }

    #[test]
    fn starts_on_the_title() {
        let (stage, _) = stage();
        assert_eq!(stage.top(), "title");
    }

    #[test]
    fn a_click_before_the_sprites_arrive_waits_for_them() {
        let (mut stage, mut table) = stage();
        stage.click(&mut table, VIEWPORT);
        assert_eq!(stage.top(), "loading");
        stage.update(0.1, VIEWPORT, &mut table);
        assert_eq!(stage.top(), "loading");
        stage.main_loaded();
        stage.update(0.1, VIEWPORT, &mut table);
        assert_eq!(stage.top(), "select");
    }

    #[test]
    fn a_click_with_the_sprites_there_goes_to_select() {
        let (mut stage, mut table) = stage();
        stage.main_loaded();
        stage.click(&mut table, VIEWPORT);
        assert_eq!(stage.top(), "select");
    }

    #[test]
    fn space_leaves_the_title_too() {
        let (mut stage, mut table) = stage();
        stage.main_loaded();
        stage.key(&mut table, Key::Left, true, false, VIEWPORT);
        assert_eq!(stage.top(), "title");
        stage.key(&mut table, Key::EndTurn, true, false, VIEWPORT);
        assert_eq!(stage.top(), "select");
    }

    #[test]
    fn the_last_scene_cannot_be_popped() {
        let (mut stage, _) = stage();
        stage.apply(Transition::Pop);
        assert_eq!(stage.top(), "title");
    }

    #[test]
    fn a_pushed_scene_can_be_popped_to_show_what_was_under() {
        let (mut stage, mut table) = stage();
        stage.main_loaded();
        stage.apply(Transition::Push(Box::new(
            crate::scenes::loading::Loading::new(stage.font),
        )));
        assert_eq!(stage.top(), "loading");
        stage.apply(Transition::Pop);
        assert_eq!(stage.top(), "title");
        let _ = &mut table;
    }

    use std::cell::RefCell;
    use std::rc::Rc;

    /// Notes what it is told, and asks for what it is told to.
    struct Probe {
        name: &'static str,
        log: Rc<RefCell<Vec<String>>>,
        on_click: fn() -> Transition,
        on_update: fn() -> Transition,
        see_through: bool,
    }

    impl Probe {
        fn new(name: &'static str, log: &Rc<RefCell<Vec<String>>>) -> Self {
            Self {
                name,
                log: log.clone(),
                on_click: || Transition::None,
                on_update: || Transition::None,
                see_through: false,
            }
        }
    }

    impl Scene for Probe {
        fn name(&self) -> &'static str {
            self.name
        }
        fn update(&mut self, _: &mut Ctx, _: f32, _: Vec2) -> Transition {
            self.log.borrow_mut().push(format!("{} update", self.name));
            (self.on_update)()
        }
        fn click(&mut self, _: &mut Ctx, _: Vec2) -> Transition {
            self.log.borrow_mut().push(format!("{} click", self.name));
            (self.on_click)()
        }
        fn draws_below(&self) -> bool {
            self.see_through
        }
        fn updates_below(&self) -> bool {
            self.see_through
        }
        fn draw(&self, _: &mut DrawList, _: &mut DrawList, _: Vec2, _: f32) {}
    }

    #[test]
    fn a_passed_click_goes_to_the_scene_under_and_its_answer_is_limited()
    -> Result<(), Box<dyn std::error::Error>> {
        let (mut stage, mut table) = stage();
        let log = Rc::new(RefCell::new(Vec::new()));
        let mut under = Probe::new("under", &log);
        // What is under may put something over itself, but not take itself off.
        under.on_click = || Transition::Pop;
        let mut over = Probe::new("over", &log);
        over.on_click = || Transition::Pass;
        stage.stack = vec![Box::new(under), Box::new(over)];
        stage.click(&mut table, VIEWPORT);
        assert_eq!(*log.borrow(), ["over click", "under click"]);
        assert_eq!(stage.top(), "over");
        assert_eq!(stage.stack.len(), 2);
        Ok(())
    }

    #[test]
    fn a_scene_seen_through_updates_the_one_under_it_which_can_put_one_over_itself() {
        let (mut stage, mut table) = stage();
        let log = Rc::new(RefCell::new(Vec::new()));
        let mut under = Probe::new("under", &log);
        under.on_update = || Transition::Push(Box::new(DoNothing));
        let mut over = Probe::new("over", &log);
        over.see_through = true;
        stage.stack = vec![Box::new(under), Box::new(over)];
        stage.update(0.1, VIEWPORT, &mut table);
        // What it put up is on top by then, and has the rest of the frame.
        assert_eq!(*log.borrow(), ["under update"]);
        assert_eq!(stage.top(), "nothing");
        stage.update(0.1, VIEWPORT, &mut table);
        assert_eq!(stage.stack.len(), 3);
    }

    #[test]
    fn a_scene_not_seen_through_leaves_the_one_under_it_alone() {
        let (mut stage, mut table) = stage();
        let log = Rc::new(RefCell::new(Vec::new()));
        stage.stack = vec![
            Box::new(Probe::new("under", &log)),
            Box::new(Probe::new("over", &log)),
        ];
        stage.update(0.1, VIEWPORT, &mut table);
        assert_eq!(*log.borrow(), ["over update"]);
    }

    #[test]
    fn root_drops_every_scene_under_it() {
        let (mut stage, mut table) = stage();
        let log = Rc::new(RefCell::new(Vec::new()));
        let mut over = Probe::new("over", &log);
        over.on_click = || Transition::Root(Box::new(DoNothing));
        stage.stack = vec![Box::new(Probe::new("under", &log)), Box::new(over)];
        stage.click(&mut table, VIEWPORT);
        assert_eq!(stage.stack.len(), 1);
        assert_eq!(stage.top(), "nothing");
    }

    struct DoNothing;

    impl Scene for DoNothing {
        fn name(&self) -> &'static str {
            "nothing"
        }
        fn draw(&self, _: &mut DrawList, _: &mut DrawList, _: Vec2, _: f32) {}
    }
}
