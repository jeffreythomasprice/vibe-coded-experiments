//! The real deck in `data.toml` is the one transcribed from the scans: every printed card
//! is there under its printed name and kind, its chart has the printed thresholds, and the
//! printed tags agree with the flags.

use std::collections::BTreeSet;
use std::error::Error;
use std::path::Path;

use data::{Card, CardKind, GameData};
use serde_json::Value;

/// The three transcriptions, with the kind of the cards in each.
const FILES: [(&str, CardKind, usize); 3] = [
    ("cards-event.toml", CardKind::Event, 45),
    ("cards-item.toml", CardKind::Item, 22),
    ("cards-omen.toml", CardKind::Omen, 13),
];

/// Printed ids that the data spells differently, because a thing of that name exists.
const RENAMED: [(&str, &str); 3] = [
    ("skull", "skull_card"),
    ("music_box", "music_box_card"),
    ("spirit_board", "spirit_board_card"),
];

struct Printed {
    id: String,
    name: String,
    tag: Option<String>,
    /// Empty for a card that prints none.
    flavor: String,
    /// The lowest total of each row of the printed chart.
    thresholds: BTreeSet<u64>,
}

/// The lowest total a printed range ("4+", "1-3", "0") covers.
fn lowest(range: &str) -> Option<u64> {
    let first = range.split(['+', '-']).next()?;
    first.trim().parse().ok()
}

fn printed(file: &str) -> Result<Vec<Printed>, Box<dyn Error>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/scans/ocr");
    let text = std::fs::read_to_string(path.join(file))?;
    let value: toml::Table = text.parse()?;
    let cards = value
        .get("card")
        .and_then(toml::Value::as_array)
        .ok_or("no cards")?;
    let mut out = Vec::new();
    for card in cards {
        let field = |key: &str| card.get(key).and_then(toml::Value::as_str);
        let thresholds = card
            .get("outcomes")
            .and_then(toml::Value::as_array)
            .map(|rows| {
                rows.iter()
                    .filter_map(|row| row.get("roll").and_then(toml::Value::as_str))
                    .filter_map(lowest)
                    .collect()
            })
            .unwrap_or_default();
        out.push(Printed {
            id: field("id").ok_or("a card without an id")?.to_owned(),
            name: field("name").ok_or("a card without a name")?.to_owned(),
            tag: field("tag").map(str::to_lowercase),
            flavor: field("flavor").unwrap_or("").trim().to_owned(),
            thresholds,
        });
    }
    Ok(out)
}

/// Every `at_least` anywhere in a card, however deeply a chart is nested.
fn all_thresholds(value: &Value, out: &mut BTreeSet<u64>) {
    match value {
        Value::Object(map) => {
            for (key, value) in map {
                if key == "at_least"
                    && let Some(number) = value.as_u64()
                {
                    out.insert(number);
                }
                all_thresholds(value, out);
            }
        }
        Value::Array(items) => items.iter().for_each(|item| all_thresholds(item, out)),
        _ => {}
    }
}

fn data() -> Result<GameData, Box<dyn Error>> {
    Ok(include_str!("../../../data.toml").parse()?)
}

#[test]
fn every_printed_card_is_in_the_data_by_name_and_kind() -> Result<(), Box<dyn Error>> {
    let data = data()?;
    let mut total = 0;
    for (file, kind, count) in FILES {
        let cards = printed(file)?;
        assert_eq!(cards.len(), count, "{file}");
        for card in cards {
            let id = RENAMED
                .iter()
                .find(|(from, _)| *from == card.id)
                .map_or(card.id.as_str(), |(_, to)| *to);
            let found = data.card(id).ok_or_else(|| format!("{id} is missing"))?;
            assert_eq!(found.kind(), kind, "{id}");
            assert_eq!(found.name(), card.name, "{id}");
            total += 1;
        }
    }
    assert_eq!(total, 80);
    // And nothing else is in the decks.
    assert_eq!(data.cards.len(), 80);
    Ok(())
}

#[test]
fn charts_have_the_printed_thresholds() -> Result<(), Box<dyn Error>> {
    let data = data()?;
    let mut checked = 0;
    for (file, ..) in FILES {
        for card in printed(file)? {
            if card.thresholds.is_empty() {
                continue;
            }
            let id = RENAMED
                .iter()
                .find(|(from, _)| *from == card.id)
                .map_or(card.id.as_str(), |(_, to)| *to);
            let found = data.card(id).ok_or_else(|| format!("{id} is missing"))?;
            let json = serde_json::to_value(found)?;
            let mut have = BTreeSet::new();
            all_thresholds(&json, &mut have);
            // A chart on a token the card leaves in a room is the token's.
            for token in &data.tokens {
                let text = json.to_string();
                let kind = token.id.trim_end_matches("_token");
                // Placed by id, or made by a link of that kind.
                if text.contains(&format!("\"{}\"", token.id))
                    || text.contains(&format!("\"kind\":\"{kind}\""))
                {
                    all_thresholds(&serde_json::to_value(token)?, &mut have);
                }
            }
            // A printed row that is the bottom of a chart is 0 in the data too.
            // (Effects like "each trait" give only the roll that passes; below it is the rest.)
            let missing: Vec<_> = card
                .thresholds
                .difference(&have)
                .filter(|&&row| row != 0)
                .collect();
            assert!(
                missing.is_empty(),
                "{id} prints rows from {:?} but the data has {have:?}",
                card.thresholds
            );
            checked += 1;
        }
    }
    assert!(checked >= 40, "only {checked} charts were compared");
    Ok(())
}

#[test]
fn a_simple_chart_has_exactly_the_printed_rows() -> Result<(), Box<dyn Error>> {
    let data = data()?;
    let mut exact = 0;
    for (file, ..) in FILES {
        for card in printed(file)? {
            let id = RENAMED
                .iter()
                .find(|(from, _)| *from == card.id)
                .map_or(card.id.as_str(), |(_, to)| *to);
            let Some(Card::Event {
                outcomes, check, ..
            }) = data.card(id)
            else {
                continue;
            };
            if card.thresholds.is_empty() || check.is_empty() || outcomes.is_empty() {
                continue;
            }
            let have: BTreeSet<u64> = outcomes.iter().map(|row| u64::from(row.at_least)).collect();
            let mut all = BTreeSet::new();
            all_thresholds(&serde_json::to_value(data.card(id))?, &mut all);
            // Only cards whose chart is the only one on them.
            if all == have && card.thresholds.len() == have.len() {
                assert_eq!(card.thresholds, have, "{id}");
                exact += 1;
            }
        }
    }
    assert!(exact > 15, "only {exact} charts were compared exactly");
    Ok(())
}

#[test]
fn printed_tags_agree_with_the_flags() -> Result<(), Box<dyn Error>> {
    let data = data()?;
    let mut tagged = 0;
    for (file, ..) in FILES {
        for card in printed(file)? {
            let id = RENAMED
                .iter()
                .find(|(from, _)| *from == card.id)
                .map_or(card.id.as_str(), |(_, to)| *to);
            let json = serde_json::to_value(data.card(id).ok_or("missing")?)?;
            let weapon = json.get("weapon").is_some_and(|value| !value.is_null());
            let companion = json.get("companion").and_then(Value::as_bool) == Some(true);
            match card.tag.as_deref() {
                Some("weapon") => {
                    assert!(weapon, "{id} is printed as a weapon");
                    tagged += 1;
                }
                Some("companion") => {
                    assert!(companion, "{id} is printed as a companion");
                    tagged += 1;
                }
                _ => {
                    assert!(
                        !weapon || id == "ring", /* attacks with Sanity, untagged */
                        "{id} is not printed as a weapon"
                    );
                    assert!(!companion, "{id} is not printed as a companion");
                }
            }
        }
    }
    assert_eq!(tagged, 8);
    Ok(())
}

#[test]
fn every_card_has_its_printed_flavor() -> Result<(), Box<dyn Error>> {
    let data = data()?;
    let mut checked = 0;
    for (file, ..) in FILES {
        for card in printed(file)? {
            let id = RENAMED
                .iter()
                .find(|(from, _)| *from == card.id)
                .map_or(card.id.as_str(), |(_, to)| *to);
            let json = serde_json::to_value(data.card(id).ok_or("missing")?)?;
            let have = json.get("flavor").and_then(Value::as_str).unwrap_or("");
            assert_eq!(have, card.flavor, "{id}");
            checked += usize::from(!have.is_empty());
        }
    }
    assert_eq!(checked, 78);
    Ok(())
}
