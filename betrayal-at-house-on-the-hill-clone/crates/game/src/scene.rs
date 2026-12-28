//! Screens that follow one another. A [`Scene`] is one screen (the title, picking who
//! plays, the house) and answers what it gets with a [`Transition`]; the
//! [`Stage`](crate::stage::Stage) keeps them on a stack and applies those.
//!
//! The stack lets a screen be put over another and taken off again, with what is under it
//! as it was. What happens within a scene (cards, the haunt) stays in the scene: the server
//! decides it, and the view has to carry on across it.

use data::GameData;
use glam::Vec2;

use crate::gfx::{Camera, DrawList, FontId, SpriteTable};
use crate::map::Key;

/// What a scene asks for once it has dealt with an input or a step.
pub(crate) enum Transition {
    /// Stay as it is.
    None,
    /// Put a scene over this one.
    Push(Box<dyn Scene>),
    /// Take this scene off and put another in its place.
    Replace(Box<dyn Scene>),
    /// Take this scene off, showing the one under it.
    #[allow(dead_code)] // Nothing is closed to go back to the scene under it yet.
    Pop,
    /// Drop every scene and start again from this one.
    Root(Box<dyn Scene>),
    /// Not this scene's: hand the same input to the scene under it. Only an input.
    Pass,
}

/// What a scene may use while it handles something.
pub(crate) struct Ctx<'a> {
    pub table: &'a mut SpriteTable,
    pub data: &'a GameData,
    pub rng: &'a mut fastrand::Rng,
    /// The font for text of any size.
    pub font: FontId,
    /// The bundle with the sprites of the game is in.
    pub main_ready: bool,
}

pub(crate) trait Scene {
    /// For the log and for tests.
    fn name(&self) -> &'static str;

    fn update(&mut self, _ctx: &mut Ctx, _dt: f32, _viewport: Vec2) -> Transition {
        Transition::None
    }

    fn cursor_moved(&mut self, _to: Option<Vec2>, _viewport: Vec2) {}

    /// The left button was pressed.
    fn click(&mut self, _ctx: &mut Ctx, _viewport: Vec2) -> Transition {
        Transition::None
    }

    /// The left button was released.
    fn release(&mut self) {}

    /// The right button was pressed or released.
    fn set_dragging(&mut self, _dragging: bool, _viewport: Vec2) {}

    fn wheel(&mut self, _notches: f32, _viewport: Vec2) {}

    fn key(
        &mut self,
        _ctx: &mut Ctx,
        _key: Key,
        _pressed: bool,
        _repeat: bool,
        _viewport: Vec2,
    ) -> Transition {
        Transition::None
    }

    /// Held keys and buttons are forgotten, as their release may never arrive.
    fn release_all(&mut self) {}

    /// The camera for what it draws in the world; `None` has it use the one for the
    /// interface.
    fn world_camera(&self) -> Option<Camera> {
        None
    }

    /// Whether the scene under this one is drawn too, because this one does not cover it.
    fn draws_below(&self) -> bool {
        false
    }

    /// Whether the scene under this one goes on being updated, as it is drawn.
    fn updates_below(&self) -> bool {
        false
    }

    /// Whether the scene under this one is also told of the pointer, the wheel, the
    /// buttons being let go and the like. (What can be pressed goes there only by
    /// [`Transition::Pass`].)
    fn input_below(&self) -> bool {
        false
    }

    /// `time` is in seconds.
    fn draw(&self, world: &mut DrawList, ui: &mut DrawList, viewport: Vec2, time: f32);
}
