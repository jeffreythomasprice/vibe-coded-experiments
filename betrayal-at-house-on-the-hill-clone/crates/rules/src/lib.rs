//! The rules of the core rulebook, as pure logic: dice, damage, combat, the haunt,
//! turns, movement costs, items on the floor and monsters. Where people and rooms are is
//! the caller's business; what they need to know is passed in, and what the rules decide
//! comes back.
//!
//! `RULES.md` lists each rule of the rulebook beside the code and the test for it.

pub mod combat;
pub mod damage;
pub mod framework;
pub mod game;
pub mod haunt;
mod haunts;
pub mod monsters;
pub mod movement;
pub mod piles;
pub mod roll;
pub mod turns;
