//! Whose turn it is, and what a turn has used up (rulebook pages 4, 6, 16 and 23).

use crate::piles::ItemLedger;
use crate::roll::Attempts;

/// The fewest explorers the rulebook plays with.
pub const MIN_PLAYERS: usize = 3;

/// The day of the year of a birthday written as the characters' data has it, such as
/// "February 14th". Leap days are not told apart: February 29th counts as March 1st.
pub fn birthday(text: &str) -> Option<u32> {
    const MONTHS: [(&str, u32); 12] = [
        ("january", 31),
        ("february", 28),
        ("march", 31),
        ("april", 30),
        ("may", 31),
        ("june", 30),
        ("july", 31),
        ("august", 31),
        ("september", 30),
        ("october", 31),
        ("november", 30),
        ("december", 31),
    ];
    let mut words = text.split_whitespace();
    let month = words.next()?.to_lowercase();
    let day: u32 = words
        .next()?
        .trim_end_matches(|c: char| !c.is_ascii_digit())
        .parse()
        .ok()?;
    let mut before = 0;
    for (name, length) in MONTHS {
        if name == month {
            return (1..=length + u32::from(name == "february" && day == 29))
                .contains(&day)
                .then_some(before + day);
        }
        before += length;
    }
    None
}

/// The day of the year of a date, for [`first_by_birthday`].
pub fn day_of_year(month: u32, day: u32) -> Option<u32> {
    const LENGTHS: [u32; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let before: u32 = LENGTHS
        .get(..(month.checked_sub(1)? as usize))?
        .iter()
        .sum();
    (1..=*LENGTHS.get(month as usize - 1)?)
        .contains(&day)
        .then_some(before + day)
}

/// Before the haunt, "the explorer who has the next birthday goes first". `birthdays` are
/// each seat's, as days of the year, and `today` is the day of the year it is. A birthday
/// today is the next one. Those without a birthday come last. The others follow in seat
/// order.
pub fn first_by_birthday(birthdays: &[Option<u32>], today: u32) -> usize {
    const YEAR: u32 = 365;
    let until = |day: u32| (day + YEAR - today) % YEAR;
    birthdays
        .iter()
        .enumerate()
        .filter_map(|(seat, day)| Some((until((*day)?), seat)))
        .min()
        .map_or(0, |(_, seat)| seat)
}

/// One turn of a round after the haunt has begun.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Turn {
    /// A hero's or any other explorer's turn.
    Explorer(usize),
    /// The traitor's own turn as an explorer.
    Traitor(usize),
    /// Every monster the traitor controls, one after another.
    Monsters,
}

/// The turns of one round of the haunt (page 16), given which seats are alive.
///
/// With a traitor: each hero from the traitor's left, then the traitor, then the monsters
/// ("the traitor gets two turns"). Without one, as in a hidden traitor haunt, everyone
/// goes in order from `first`, then the monsters if there are any.
///
/// A dead traitor has no turn of their own, but their monsters still do if
/// `monsters` says some are about.
pub fn haunt_round(
    alive: &[bool],
    traitor: Option<usize>,
    first: usize,
    monsters: bool,
) -> Vec<Turn> {
    let count = alive.len();
    let living = |seat: usize| alive.get(seat).copied().unwrap_or(false);
    let mut turns = Vec::new();
    match traitor {
        Some(traitor) => {
            let start = (traitor + 1) % count.max(1);
            for step in 0..count {
                let seat = (start + step) % count;
                if seat != traitor && living(seat) {
                    turns.push(Turn::Explorer(seat));
                }
            }
            if living(traitor) {
                turns.push(Turn::Traitor(traitor));
            }
        }
        None => {
            for step in 0..count {
                let seat = (first + step) % count;
                if living(seat) {
                    turns.push(Turn::Explorer(seat));
                }
            }
        }
    }
    if monsters {
        turns.push(Turn::Monsters);
    }
    turns
}

/// What an explorer's turn has used up so far.
#[derive(Debug, Clone, Default)]
pub struct Used {
    /// "Once during your turn, you can attack" (after the haunt only).
    pub attacked: bool,
    /// A card was drawn, which ends the moving, though not the other actions.
    pub drew_card: bool,
    /// Rooms entered, so that "you can always move at least 1 space" can be told.
    pub moved: u32,
    pub attempts: Attempts,
    pub items: ItemLedger,
}

impl Used {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether moving is over for this turn: "whenever a game effect makes you draw a card
    /// for any reason, you must stop moving for the rest of your turn".
    pub fn must_stop(&self) -> bool {
        self.drew_card
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn birthdays_are_read_as_the_data_prints_them() {
        assert_eq!(birthday("January 1st"), Some(1));
        assert_eq!(birthday("February 14th"), Some(45));
        assert_eq!(birthday("March 4th"), Some(63));
        assert_eq!(birthday("december 31"), Some(365));
        assert_eq!(birthday("Smarch 3rd"), None);
        assert_eq!(birthday("June 31st"), None);
        assert_eq!(birthday(""), None);
    }

    #[test]
    fn every_birthday_in_the_data_is_understood() -> Result<(), Box<dyn std::error::Error>> {
        let data: data::GameData = include_str!("../../../data.toml").parse()?;
        for character in &data.characters {
            let text = character.birthday.as_deref().ok_or("no birthday")?;
            assert!(birthday(text).is_some(), "{} has {text:?}", character.id);
        }
        Ok(())
    }

    #[test]
    fn the_next_birthday_goes_first() {
        let march = birthday("March 4th");
        let july = birthday("July 4th");
        let january = birthday("January 9th");
        let seats = [march, july, january];
        let today = day_of_year(6, 1).unwrap_or(0);
        // From June 1st: July is next, then January, then March.
        assert_eq!(first_by_birthday(&seats, today), 1);
        // From December 1st, January 9th is next.
        let december = day_of_year(12, 1).unwrap_or(0);
        assert_eq!(first_by_birthday(&seats, december), 2);
    }

    #[test]
    fn days_of_the_year_are_counted_from_the_first_of_january() {
        assert_eq!(day_of_year(1, 1), Some(1));
        assert_eq!(day_of_year(2, 28), Some(59));
        assert_eq!(day_of_year(3, 1), Some(60));
        assert_eq!(day_of_year(12, 31), Some(365));
    }

    #[test]
    fn dates_that_do_not_exist_have_no_day() {
        assert_eq!(day_of_year(0, 1), None);
        assert_eq!(day_of_year(13, 1), None);
        assert_eq!(day_of_year(2, 29), None);
        assert_eq!(day_of_year(2, 30), None);
        assert_eq!(day_of_year(4, 31), None);
        assert_eq!(day_of_year(1, 0), None);
        assert_eq!(day_of_year(1, 32), None);
    }

    #[test]
    fn the_ends_of_the_year_are_read_as_birthdays() {
        assert_eq!(birthday("January 1st"), Some(1));
        assert_eq!(birthday("December 31st"), Some(365));
        assert_eq!(birthday("December 31st"), day_of_year(12, 31));
        // A leap day counts as the day after the end of February.
        assert_eq!(birthday("February 29th"), Some(60));
        assert_eq!(birthday("February 30th"), None);
        assert_eq!(birthday("April 31st"), None);
    }

    #[test]
    fn the_next_birthday_wraps_over_the_new_year() {
        let new_years_eve = birthday("December 31st");
        let new_years_day = birthday("January 1st");
        let midsummer = birthday("June 24th");
        let seats = [midsummer, new_years_day, new_years_eve];
        // On December 31st, that day's birthday is next, then January 1st.
        assert_eq!(first_by_birthday(&seats, 365), 2);
        // The day after, on January 1st, it is the January birthday.
        assert_eq!(first_by_birthday(&seats, 1), 1);
        // On December 30th, the 31st is the next.
        assert_eq!(first_by_birthday(&seats, 364), 2);
        // The day after New Year's Day, the next is midsummer.
        assert_eq!(first_by_birthday(&seats, 2), 0);
    }

    #[test]
    fn a_lone_birthday_is_first_whatever_the_day() {
        let seats = [None, birthday("March 4th"), None];
        for today in [1, 63, 64, 200, 365] {
            assert_eq!(first_by_birthday(&seats, today), 1, "on day {today}");
        }
    }

    #[test]
    fn two_birthdays_on_the_same_day_go_to_the_earlier_seat() {
        let seats = [
            birthday("May 1st"),
            birthday("March 4th"),
            birthday("March 4th"),
        ];
        let today = day_of_year(1, 1).unwrap_or(1);
        assert_eq!(first_by_birthday(&seats, today), 1);
    }

    #[test]
    fn a_birthday_today_is_the_next_one() {
        let seats = [birthday("May 5th"), birthday("May 6th")];
        let today = day_of_year(5, 5).unwrap_or(0);
        assert_eq!(first_by_birthday(&seats, today), 0);
    }

    #[test]
    fn without_birthdays_the_first_seat_goes_first() {
        assert_eq!(first_by_birthday(&[None, None], 10), 0);
        assert_eq!(first_by_birthday(&[], 10), 0);
    }

    #[test]
    fn the_heroes_go_from_the_traitors_left_then_the_traitor_then_the_monsters() {
        let alive = [true, true, true, true];
        let round = haunt_round(&alive, Some(1), 0, true);
        assert_eq!(
            round,
            vec![
                Turn::Explorer(2),
                Turn::Explorer(3),
                Turn::Explorer(0),
                Turn::Traitor(1),
                Turn::Monsters,
            ]
        );
    }

    #[test]
    fn the_dead_are_passed_over_but_the_monsters_still_go() {
        let alive = [true, false, true];
        let round = haunt_round(&alive, Some(1), 0, true);
        assert_eq!(
            round,
            vec![Turn::Explorer(2), Turn::Explorer(0), Turn::Monsters]
        );
        // Without monsters, a dead traitor's round is just the heroes.
        let round = haunt_round(&alive, Some(1), 0, false);
        assert_eq!(round, vec![Turn::Explorer(2), Turn::Explorer(0)]);
    }

    #[test]
    fn without_a_traitor_everyone_goes_in_order_from_the_first() {
        let alive = [true, true, true];
        let round = haunt_round(&alive, None, 2, false);
        assert_eq!(
            round,
            vec![Turn::Explorer(2), Turn::Explorer(0), Turn::Explorer(1)]
        );
    }

    #[test]
    fn drawing_a_card_stops_the_moving() {
        let mut used = Used::new();
        assert!(!used.must_stop());
        used.drew_card = true;
        assert!(used.must_stop());
    }
}
