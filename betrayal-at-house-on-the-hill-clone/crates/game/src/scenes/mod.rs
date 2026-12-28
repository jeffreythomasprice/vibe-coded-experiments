//! The screens of the game, each a [`Scene`](crate::scene::Scene).

pub(crate) mod end;
pub(crate) mod game;
pub(crate) mod loading;
pub(crate) mod title;

use crate::scene::{Ctx, Scene};
use crate::select::CharacterSelect;

/// Where the title and the loading screen lead: choosing who plays.
pub(crate) fn select(ctx: &mut Ctx) -> Box<dyn Scene> {
    Box::new(CharacterSelect::new(ctx.data, ctx.table, ctx.font))
}
