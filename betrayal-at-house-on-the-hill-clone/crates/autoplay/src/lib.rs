//! Whole games played without a screen: players that make weighted random moves, scenario
//! files that say how a game is set up and what should come of it, and a log of what
//! happened. A seed always plays out the same way. See `SIMULATE.md`.

mod expect;
mod parallel;
mod play;
mod player;
mod profile;
mod run;
mod scenario;

pub use expect::{Check, check};
pub use parallel::par_map;
pub use profile::{Cost, Policy, TurnSample, costs};
pub use run::{Ending, Report, StartState, play, play_profiled};
pub use scenario::{Scenario, ScenarioError};
