//! The event, item and omen cards: the three decks, what characters hold, and how a card is
//! resolved. Where people and things are is the caller's business; anything a card does
//! about that comes back as a [`Command`].

mod deck;
mod describe;
pub mod dice;
mod face;
mod inventory;
mod resolve;

#[cfg(test)]
mod tests;

pub use deck::{Decks, Piles};
pub use describe::{
    condition_rules, describe, describe_aid, describe_all, describe_test, fixture_details,
    fixture_rules, item_rules, outcome_range, outcome_text,
};
pub use face::{
    Banner, Face, check_face, combat_face, condition_face, fixture_face, haunt_roll_face,
    upkeep_face,
};
pub use inventory::{AidOffer, Inventory, Item, MOST_DICE};
pub use resolve::{
    Answer, Command, CommandKind, DiceMod, Guard, Holder, Placing, Resolution, Rolled, StackOp,
    Step, Table, Target,
};
