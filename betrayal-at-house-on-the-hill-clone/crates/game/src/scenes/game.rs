//! The house itself: a [`Map`] over a server it plays on, as a scene.

use client::Client;
use glam::Vec2;
use server::save::SaveStore;
use server::{LocalHost, Server};

use crate::gfx::{Camera, DrawList};
use crate::map::{Key, Map};
use crate::map_view::Screen;
use crate::saves::{self, Saves};
use crate::scene::{Ctx, Scene, Transition};
use crate::scenes::end::EndScreen;
use crate::scenes::title::Title;

#[derive(Debug, thiserror::Error)]
pub(crate) enum StartError {
    #[error(transparent)]
    Server(#[from] server::ServerError),
    #[error(transparent)]
    Client(#[from] client::ClientError),
    #[error(transparent)]
    Map(#[from] crate::map::MapError),
    #[error(transparent)]
    Save(#[from] server::save::SaveError),
}

/// Starts a server for those chosen, in this program, with one seat that plays them all,
/// and a screen connected to it.
pub(crate) fn start(ctx: &mut Ctx, chosen: &[usize]) -> Result<Map, StartError> {
    let (mut server, seat) = Server::new(
        ctx.data,
        chosen,
        today(),
        fastrand::Rng::with_seed(ctx.rng.u64(..)),
    )?;
    // `?haunt=N` on a debug build starts that haunt at once.
    if cfg!(debug_assertions)
        && let Some(number) = crate::debug_haunt()
    {
        server.force_haunt(number);
    }
    // A new game is the one kept from now on.
    saves::forget();
    server.keep_saves(Box::new(Saves::default()), saves::stamp());
    let connection = LocalHost::new(server).connect(seat);
    let client = Client::new(Box::new(connection), ctx.data)?;
    Ok(Map::new(ctx.data, ctx.table, ctx.font, chosen, client)?)
}

/// The game that was kept, if there is one, brought back as it stood.
pub(crate) fn resume(ctx: &mut Ctx) -> Result<Option<Map>, StartError> {
    let mut store = Saves::default();
    let Some(saved) = store.load()? else {
        return Ok(None);
    };
    let chosen = saved.header.setup.chosen.clone();
    let (mut server, seat) = Server::restore(
        ctx.data,
        saves::stamp(),
        saved.header,
        saved.entries,
        saved.snapshots,
    )?;
    server.resume_saves(Box::new(store), saves::stamp());
    let connection = LocalHost::new(server).connect(seat);
    let client = Client::new(Box::new(connection), ctx.data)?;
    Ok(Some(Map::new(
        ctx.data, ctx.table, ctx.font, &chosen, client,
    )?))
}

impl Map {
    /// Back to the title, if the player has said so.
    fn leaving(&mut self, ctx: &mut Ctx) -> Transition {
        if self.take_leave() {
            saves::forget();
            return Transition::Root(Box::new(Title::new(ctx)));
        }
        Transition::None
    }
}

impl Scene for Map {
    fn name(&self) -> &'static str {
        "game"
    }

    fn update(&mut self, ctx: &mut Ctx, dt: f32, viewport: Vec2) -> Transition {
        Map::update(self, dt, viewport);
        self.show_new_rooms(ctx.table);
        self.clamp_scrolls(ctx.table, viewport);
        if self.end_due(dt) {
            let summary = self.end_summary();
            return Transition::Push(Box::new(EndScreen::new(summary, ctx)));
        }
        Transition::None
    }

    fn cursor_moved(&mut self, to: Option<Vec2>, viewport: Vec2) {
        Map::cursor_moved(self, to, viewport);
    }

    fn click(&mut self, ctx: &mut Ctx, viewport: Vec2) -> Transition {
        if let Err(error) = Map::click(self, ctx.table, viewport) {
            tracing::error!(%error, "cannot handle the click");
        }
        self.leaving(ctx)
    }

    fn release(&mut self) {
        Map::release(self);
    }

    fn set_dragging(&mut self, dragging: bool, viewport: Vec2) {
        Map::set_dragging(self, dragging, viewport);
    }

    fn wheel(&mut self, notches: f32, viewport: Vec2) {
        Map::wheel(self, notches, viewport);
    }

    fn key(
        &mut self,
        ctx: &mut Ctx,
        key: Key,
        pressed: bool,
        repeat: bool,
        viewport: Vec2,
    ) -> Transition {
        Map::key(self, key, pressed, repeat, viewport);
        self.leaving(ctx)
    }

    fn release_all(&mut self) {
        Map::release_all(self);
    }

    fn world_camera(&self) -> Option<Camera> {
        Some(self.camera())
    }

    fn draw(&self, world: &mut DrawList, ui: &mut DrawList, viewport: Vec2, _time: f32) {
        Map::draw(self, world, ui, &Screen::new(self.camera(), viewport));
    }
}

/// The day of the year it is, which decides who goes first.
#[cfg(target_arch = "wasm32")]
fn today() -> u32 {
    let now = js_sys::Date::new_0();
    rules::turns::day_of_year(now.get_month() + 1, now.get_date()).unwrap_or(1)
}

/// Off the web there is no clock to ask.
#[cfg(not(target_arch = "wasm32"))]
fn today() -> u32 {
    1
}
