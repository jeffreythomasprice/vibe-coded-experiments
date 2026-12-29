//! The haunt: when it starts, which one it is, who the traitor is, and what the traitor
//! can do (rulebook pages 15–18).
//!
//! What a particular haunt does once it has begun is not here: a haunt is data and, where
//! data cannot say it, a script (a later step). This is what every haunt shares.

use std::collections::HashSet;

use data::Stat;

/// Dice rolled at the end of a turn that drew an omen before the haunt (page 15).
pub const HAUNT_DICE: u32 = 6;

/// "If you roll less than the total number of omen cards all players have drawn this
/// game, the haunt starts." `omens_drawn` counts the one just drawn.
pub fn starts(total: u32, omens_drawn: u32) -> bool {
    total < omens_drawn
}

/// The most the haunt roll can total: every die showing 2.
pub const MAX_TOTAL: u32 = HAUNT_DICE * 2;

/// The least a haunt roll can total and still hold the haunt off when `omens` have been
/// drawn: the roll must not be less than the omens drawn.
pub fn hold_off_at(omens: u32) -> u32 {
    omens
}

/// Which haunt each omen and room make, from the chart in the Traitor's Tome: omens across
/// the top, rooms down the side, a haunt number in each place.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct Chart {
    omens: Vec<String>,
    rooms: Vec<String>,
    /// One row for each room, one number for each omen.
    cells: Vec<Vec<u32>>,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ChartError {
    #[error("the room {room} has {found} haunts, for {expected} omens")]
    RowLength {
        room: String,
        found: usize,
        expected: usize,
    },
    #[error("there are {found} rows of haunts, for {expected} rooms")]
    Rows { found: usize, expected: usize },
}

impl Chart {
    pub fn new(
        omens: Vec<String>,
        rooms: Vec<String>,
        cells: Vec<Vec<u32>>,
    ) -> Result<Self, ChartError> {
        if cells.len() != rooms.len() {
            return Err(ChartError::Rows {
                found: cells.len(),
                expected: rooms.len(),
            });
        }
        for (room, row) in rooms.iter().zip(&cells) {
            if row.len() != omens.len() {
                return Err(ChartError::RowLength {
                    room: room.clone(),
                    found: row.len(),
                    expected: omens.len(),
                });
            }
        }
        Ok(Self {
            omens,
            rooms,
            cells,
        })
    }

    /// The chart in the game data, which has been checked when it was loaded.
    pub fn from_data(chart: &data::HauntChart) -> Result<Self, ChartError> {
        Self::new(
            chart.omens.clone(),
            chart.rooms.clone(),
            chart.cells.clone(),
        )
    }

    /// The haunt for the omen that was drawn before the haunt roll and the room the
    /// haunt revealer's explorer was in when it was drawn. `None` if the room is not one
    /// of those on the chart (an omen room that is not listed starts no haunt by itself).
    pub fn haunt(&self, omen: &str, room: &str) -> Option<u32> {
        let column = self.omens.iter().position(|id| id == omen)?;
        let row = self.rooms.iter().position(|id| id == room)?;
        self.cells.get(row)?.get(column).copied()
    }

    /// The haunt for an omen drawn somewhere that is not on the chart: the first of its
    /// column. (An omen can come from an event card in any room.)
    pub fn for_omen(&self, omen: &str) -> Option<u32> {
        let column = self.omens.iter().position(|id| id == omen)?;
        self.cells.first()?.get(column).copied()
    }

    /// The optional rule, "Selecting the Haunt": going through the omen rooms and omens in
    /// the order a table gives them, the first haunt not already played.
    pub fn first_unplayed<'a>(
        &self,
        candidates: impl IntoIterator<Item = (&'a str, &'a str)>,
        played: &HashSet<u32>,
    ) -> Option<u32> {
        candidates
            .into_iter()
            .filter_map(|(omen, room)| self.haunt(omen, room))
            .find(|haunt| !played.contains(haunt))
    }
}

/// What each haunt says about who its traitor is, in the line above its title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TraitorRule {
    /// The haunt revealer.
    Revealer,
    /// The player to the revealer's left.
    LeftOfRevealer,
    /// Whoever has the highest or the lowest of a trait.
    Extreme {
        stat: Stat,
        highest: bool,
        except_revealer: bool,
    },
    /// The explorer with this character, or else whoever the other rule picks.
    Character {
        id: String,
        otherwise: Box<TraitorRule>,
    },
    Oldest {
        except_revealer: bool,
    },
    Youngest {
        except_revealer: bool,
    },
    /// No traitor, or none until a hero turns on the others.
    Nobody,
    /// A traitor whom nobody knows (page 17).
    Hidden,
}

impl TraitorRule {
    /// The rule as the game data gives it. A haunt whose traitor is named later in play
    /// has none to begin with.
    pub fn from_data(rule: &data::TraitorRule) -> Self {
        use data::TraitorRule as Data;
        match rule {
            Data::Revealer => Self::Revealer,
            Data::LeftOfRevealer => Self::LeftOfRevealer,
            Data::Extreme {
                stat,
                highest,
                except_revealer,
            } => Self::Extreme {
                stat: *stat,
                highest: *highest,
                except_revealer: *except_revealer,
            },
            Data::Character { id, otherwise } => Self::Character {
                id: id.clone(),
                otherwise: Box::new(Self::from_data(otherwise)),
            },
            Data::Oldest { except_revealer } => Self::Oldest {
                except_revealer: *except_revealer,
            },
            Data::Youngest { except_revealer } => Self::Youngest {
                except_revealer: *except_revealer,
            },
            Data::Nobody | Data::Later => Self::Nobody,
            Data::Hidden => Self::Hidden,
        }
    }
}

/// One player at the table, in seat order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seat {
    /// The id of the explorer's character.
    pub character: String,
    pub age: u32,
    /// The present value of each stat, by [`Stat::ALL`] order.
    pub stats: [u32; 4],
}

impl Seat {
    fn stat(&self, stat: Stat) -> u32 {
        let place = Stat::ALL.iter().position(|&each| each == stat);
        place
            .and_then(|place| self.stats.get(place))
            .copied()
            .unwrap_or(0)
    }
}

/// Who the traitor turns out to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Traitor {
    /// This seat.
    Player(usize),
    Nobody,
    /// Found out by dealing tokens (see [`deal_hidden`]).
    Hidden,
}

/// Picks the traitor. Among several who qualify, the revealer if they are one of them,
/// otherwise the closest to the revealer's left (page 15).
pub fn traitor(rule: &TraitorRule, seats: &[Seat], revealer: usize) -> Traitor {
    let count = seats.len();
    if count == 0 {
        return Traitor::Nobody;
    }
    // Seats in the order from the revealer's left, the revealer last.
    let from_left = |except_revealer: bool| -> Vec<usize> {
        (1..=count)
            .map(|step| (revealer + step) % count)
            .filter(|&seat| !(except_revealer && seat == revealer))
            .collect()
    };
    let best = |except_revealer: bool, key: &dyn Fn(&Seat) -> i64| -> Traitor {
        let candidates = from_left(except_revealer);
        let top = candidates
            .iter()
            .filter_map(|&seat| seats.get(seat).map(key))
            .max();
        let tied: Vec<usize> = candidates
            .into_iter()
            .filter(|&seat| seats.get(seat).map(key) == top)
            .collect();
        if tied.contains(&revealer) {
            Traitor::Player(revealer)
        } else {
            tied.first()
                .map_or(Traitor::Nobody, |&seat| Traitor::Player(seat))
        }
    };
    match rule {
        TraitorRule::Revealer => Traitor::Player(revealer),
        TraitorRule::LeftOfRevealer => Traitor::Player((revealer + 1) % count),
        TraitorRule::Extreme {
            stat,
            highest,
            except_revealer,
        } => best(*except_revealer, &|seat| {
            let value = i64::from(seat.stat(*stat));
            if *highest { value } else { -value }
        }),
        TraitorRule::Character { id, otherwise } => {
            match seats.iter().position(|seat| &seat.character == id) {
                Some(seat) => Traitor::Player(seat),
                None => traitor(otherwise, seats, revealer),
            }
        }
        TraitorRule::Oldest { except_revealer } => {
            best(*except_revealer, &|seat| i64::from(seat.age))
        }
        TraitorRule::Youngest { except_revealer } => {
            best(*except_revealer, &|seat| -i64::from(seat.age))
        }
        TraitorRule::Nobody => Traitor::Nobody,
        TraitorRule::Hidden => Traitor::Hidden,
    }
}

/// Deals the numbered tokens of a hidden traitor haunt (page 17): one for each player,
/// face down. Whoever gets 1 is the traitor. Returns each seat's number.
pub fn deal_hidden(players: usize, rng: &mut fastrand::Rng) -> Vec<u32> {
    let mut tokens: Vec<u32> = (1..=players as u32).collect();
    rng.shuffle(&mut tokens);
    tokens
}

/// The seat that holds token 1.
pub fn hidden_traitor(tokens: &[u32]) -> Option<usize> {
    tokens.iter().position(|&token| token == 1)
}

/// What an explorer is once the haunt has begun.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub enum Role {
    Hero,
    Traitor,
    /// A traitor not yet revealed.
    HiddenTraitor,
}

/// What the traitor and the monsters can do that the heroes cannot (page 17, "The
/// Traitor's New Powers"), unless a haunt says otherwise.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Powers {
    /// Use what is good on a room tile and ignore what is bad, pass the Revolving Wall
    /// without rolling, and so on.
    pub ignores_harmful_room_text: bool,
    /// Choose not to be affected by an event card or the Bite, deciding after reading it
    /// but before any roll.
    pub may_decline_events: bool,
    /// Choose where the Mystic Elevator goes.
    pub chooses_elevator: bool,
}

impl Role {
    pub fn powers(self) -> Powers {
        match self {
            Role::Hero => Powers::default(),
            Role::Traitor | Role::HiddenTraitor => Powers {
                ignores_harmful_room_text: true,
                may_decline_events: true,
                chooses_elevator: true,
            },
        }
    }
}

/// The side that wins when every hero is dead: the traitor's, by default. A haunt says
/// when else a side wins; the heroes have no goal in common.
pub fn traitor_wins_by_default(heroes_alive: usize) -> bool {
    heroes_alive == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chart() -> Result<Chart, ChartError> {
        // The part of the chart printed in the rulebook (page 15).
        Chart::new(
            ["bite", "book", "crystal_ball", "dog", "girl"]
                .map(String::from)
                .to_vec(),
            ["abandoned_room", "balcony", "catacombs", "charred_room"]
                .map(String::from)
                .to_vec(),
            vec![
                vec![18, 7, 12, 38, 1],
                vec![24, 7, 32, 5, 16],
                vec![4, 7, 23, 46, 1],
                vec![24, 33, 23, 38, 30],
            ],
        )
    }

    fn seat(character: &str, age: u32, stats: [u32; 4]) -> Seat {
        Seat {
            character: character.into(),
            age,
            stats,
        }
    }

    // Might, speed, sanity, knowledge.
    fn table() -> Vec<Seat> {
        vec![
            seat("a", 30, [3, 4, 5, 3]),
            seat("b", 12, [5, 4, 3, 3]),
            seat("c", 50, [5, 3, 4, 6]),
            seat("d", 20, [2, 4, 4, 5]),
        ]
    }

    #[test]
    fn the_haunt_starts_on_less_than_the_omens_drawn() {
        // "It's the fifth omen card drawn: you need 4 or less."
        assert!(starts(4, 5));
        assert!(!starts(5, 5));
        assert!(!starts(0, 0));
        assert!(starts(0, 1), "the first omen can start it only with a 0");
    }

    #[test]
    fn holding_off_is_the_opposite_of_starting() {
        for omens in 0..=13 {
            for total in 0..=MAX_TOTAL {
                assert_eq!(starts(total, omens), total < hold_off_at(omens));
            }
        }
    }

    #[test]
    fn the_chart_gives_the_haunt_for_the_omen_and_the_room() -> Result<(), ChartError> {
        let chart = chart()?;
        // The example in the rulebook: the Girl, in the Catacombs, is Haunt 1.
        assert_eq!(chart.haunt("girl", "catacombs"), Some(1));
        assert_eq!(chart.haunt("dog", "balcony"), Some(5));
        assert_eq!(chart.haunt("ring", "balcony"), None);
        assert_eq!(chart.haunt("girl", "kitchen"), None);
        Ok(())
    }

    #[test]
    fn a_chart_with_a_short_row_is_refused() {
        let chart = Chart::new(
            vec!["a".into(), "b".into()],
            vec!["r".into()],
            vec![vec![1]],
        );
        assert!(matches!(chart, Err(ChartError::RowLength { .. })));
        let chart = Chart::new(
            vec!["a".into()],
            vec!["r".into(), "s".into()],
            vec![vec![1]],
        );
        assert!(matches!(chart, Err(ChartError::Rows { .. })));
    }

    #[test]
    fn selecting_the_haunt_skips_those_already_played() -> Result<(), ChartError> {
        let chart = chart()?;
        let played = HashSet::from([1]);
        // The Girl in the Catacombs is 1, so look on to the next omen room, the Balcony.
        let next = chart.first_unplayed([("girl", "catacombs"), ("girl", "balcony")], &played);
        assert_eq!(next, Some(16));
        let none = chart.first_unplayed([("girl", "catacombs")], &played);
        assert_eq!(none, None);
        Ok(())
    }

    #[test]
    fn the_revealer_is_the_traitor_when_the_haunt_says_so() {
        assert_eq!(
            traitor(&TraitorRule::Revealer, &table(), 2),
            Traitor::Player(2)
        );
    }

    #[test]
    fn the_player_to_the_left_wraps_around_the_table() {
        let rule = TraitorRule::LeftOfRevealer;
        assert_eq!(traitor(&rule, &table(), 1), Traitor::Player(2));
        assert_eq!(traitor(&rule, &table(), 3), Traitor::Player(0));
    }

    #[test]
    fn the_highest_or_lowest_of_a_trait() {
        let high = TraitorRule::Extreme {
            stat: Stat::Knowledge,
            highest: true,
            except_revealer: false,
        };
        assert_eq!(traitor(&high, &table(), 0), Traitor::Player(2));
        let low = TraitorRule::Extreme {
            stat: Stat::Might,
            highest: false,
            except_revealer: false,
        };
        assert_eq!(traitor(&low, &table(), 0), Traitor::Player(3));
    }

    #[test]
    fn among_those_tied_the_revealer_is_the_traitor() {
        let rule = TraitorRule::Extreme {
            stat: Stat::Might,
            highest: true,
            except_revealer: false,
        };
        // b and c both have 5 Might; with c revealing, c is the traitor.
        assert_eq!(traitor(&rule, &table(), 2), Traitor::Player(2));
        assert_eq!(traitor(&rule, &table(), 1), Traitor::Player(1));
    }

    #[test]
    fn among_those_tied_who_are_not_the_revealer_the_one_closest_to_the_left_is() {
        let rule = TraitorRule::Extreme {
            stat: Stat::Might,
            highest: true,
            except_revealer: false,
        };
        // b and c tie, and a, who is not one of them, reveals: b is closer on a's left.
        assert_eq!(traitor(&rule, &table(), 0), Traitor::Player(1));
        // With d revealing, a is next to the left, then b: b still comes before c.
        assert_eq!(traitor(&rule, &table(), 3), Traitor::Player(1));
    }

    #[test]
    fn except_the_revealer_never_picks_the_revealer() {
        let rule = TraitorRule::Extreme {
            stat: Stat::Knowledge,
            highest: true,
            except_revealer: true,
        };
        // c has the most Knowledge but is revealing: d is next.
        assert_eq!(traitor(&rule, &table(), 2), Traitor::Player(3));
        let oldest = TraitorRule::Oldest {
            except_revealer: true,
        };
        assert_eq!(traitor(&oldest, &table(), 2), Traitor::Player(0));
        let youngest = TraitorRule::Youngest {
            except_revealer: true,
        };
        assert_eq!(traitor(&youngest, &table(), 1), Traitor::Player(3));
    }

    #[test]
    fn a_named_character_is_the_traitor_if_they_are_playing_otherwise_the_fallback() {
        let rule = TraitorRule::Character {
            id: "c".into(),
            otherwise: Box::new(TraitorRule::LeftOfRevealer),
        };
        assert_eq!(traitor(&rule, &table(), 0), Traitor::Player(2));
        let absent = TraitorRule::Character {
            id: "z".into(),
            otherwise: Box::new(TraitorRule::LeftOfRevealer),
        };
        assert_eq!(traitor(&absent, &table(), 0), Traitor::Player(1));
    }

    #[test]
    fn some_haunts_have_no_traitor_or_a_hidden_one() {
        assert_eq!(traitor(&TraitorRule::Nobody, &table(), 0), Traitor::Nobody);
        assert_eq!(traitor(&TraitorRule::Hidden, &table(), 0), Traitor::Hidden);
        assert_eq!(traitor(&TraitorRule::Revealer, &[], 0), Traitor::Nobody);
    }

    #[test]
    fn hidden_tokens_number_every_player_once_and_one_is_the_traitor() {
        let mut rng = fastrand::Rng::with_seed(5);
        let tokens = deal_hidden(5, &mut rng);
        let mut sorted = tokens.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, vec![1, 2, 3, 4, 5]);
        let traitor = hidden_traitor(&tokens);
        assert!(traitor.is_some_and(|seat| tokens.get(seat) == Some(&1)));
    }

    #[test]
    fn the_traitor_has_powers_the_heroes_lack() {
        assert_eq!(Role::Hero.powers(), Powers::default());
        let powers = Role::Traitor.powers();
        assert!(powers.ignores_harmful_room_text && powers.may_decline_events);
        assert!(powers.chooses_elevator);
        assert_eq!(Role::HiddenTraitor.powers(), powers);
    }

    #[test]
    fn the_traitor_wins_when_no_hero_is_left() {
        assert!(traitor_wins_by_default(0));
        assert!(!traitor_wins_by_default(1));
    }

    fn real_data() -> Result<data::GameData, data::ParseError> {
        include_str!("../../../data.toml").parse()
    }

    #[test]
    fn the_chart_in_the_data_gives_the_rulebooks_example() -> Result<(), Box<dyn std::error::Error>>
    {
        let data = real_data()?;
        let chart = Chart::from_data(&data.haunt_chart)?;
        // Page 15: the girl drawn in the catacombs makes haunt 1.
        assert_eq!(chart.haunt("girl", "catacombs"), Some(1));
        // Every place on the chart is a haunt the data defines.
        for omen in &data.haunt_chart.omens {
            for room in &data.haunt_chart.rooms {
                let number = chart.haunt(omen, room).ok_or("a hole in the chart")?;
                assert!(data.haunt(number).is_some(), "{omen} {room}: {number}");
            }
        }
        assert_eq!(data.haunt_chart.omens.len(), 13);
        assert_eq!(data.haunt_chart.rooms.len(), 13);
        Ok(())
    }

    #[test]
    fn every_haunt_has_a_typed_traitor_rule() -> Result<(), Box<dyn std::error::Error>> {
        let data = real_data()?;
        assert_eq!(data.haunts.len(), 50);
        let numbers: Vec<u32> = data.haunts.iter().map(|haunt| haunt.number).collect();
        assert_eq!(numbers, (1..=50).collect::<Vec<u32>>());
        let first = data.haunt(1).ok_or("no haunt 1")?;
        assert_eq!(
            TraitorRule::from_data(&first.traitor),
            TraitorRule::Revealer
        );
        for haunt in &data.haunts {
            // None of them panics, and those that name a character name one that is there.
            let rule = TraitorRule::from_data(&haunt.traitor);
            let mut named = Vec::new();
            haunt.traitor.characters(&mut named);
            if let TraitorRule::Character { id, .. } = &rule {
                assert!(named.contains(&id.as_str()));
            }
        }
        Ok(())
    }

    #[test]
    fn a_later_traitor_starts_as_nobody() {
        assert_eq!(
            TraitorRule::from_data(&data::TraitorRule::Later),
            TraitorRule::Nobody
        );
        let nested = data::TraitorRule::Character {
            id: "x".to_owned(),
            otherwise: Box::new(data::TraitorRule::LeftOfRevealer),
        };
        assert_eq!(
            TraitorRule::from_data(&nested),
            TraitorRule::Character {
                id: "x".to_owned(),
                otherwise: Box::new(TraitorRule::LeftOfRevealer),
            }
        );
    }
}
