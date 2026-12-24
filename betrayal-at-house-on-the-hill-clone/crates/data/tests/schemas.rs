//! Every hand-written data file matches its schema. This covers the ranges and lengths,
//! which deserializing into the generated types does not check.

use std::error::Error;
use std::path::Path;

const FILES: [(&str, &str); 4] = [
    ("data.toml", "schemas/data.schema.json"),
    ("assets/atlas.toml", "schemas/atlas.schema.json"),
    (
        "tools/sprites/art_notes.toml",
        "schemas/art_notes.schema.json",
    ),
    ("tools/sprites/recolor.toml", "schemas/recolor.schema.json"),
];

#[test]
fn the_data_files_match_their_schemas() -> Result<(), Box<dyn Error>> {
    let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    for (file, schema) in FILES {
        let schema: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(root.join(schema))?)?;
        let instance: serde_json::Value =
            toml::from_str(&std::fs::read_to_string(root.join(file))?)?;
        let validator = jsonschema::validator_for(&schema)?;
        let errors: Vec<String> = validator
            .iter_errors(&instance)
            .map(|error| format!("{}: {error}", error.instance_path()))
            .collect();
        assert!(errors.is_empty(), "{file}:\n{}", errors.join("\n"));
    }
    Ok(())
}

#[test]
fn the_scenarios_match_their_schema() -> Result<(), Box<dyn Error>> {
    let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let schema: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(
        root.join("schemas/scenario.schema.json"),
    )?)?;
    let validator = jsonschema::validator_for(&schema)?;
    for entry in std::fs::read_dir(root.join("scenarios"))? {
        let path = entry?.path();
        let instance = toml_value(&std::fs::read_to_string(&path)?)?;
        let errors: Vec<String> = validator
            .iter_errors(&instance)
            .map(|error| format!("{}: {error}", error.instance_path()))
            .collect();
        assert!(
            errors.is_empty(),
            "{}:\n{}",
            path.display(),
            errors.join("\n")
        );
    }
    Ok(())
}

/// A validator for one of the data schema's definitions.
fn definition(name: &str) -> Result<jsonschema::Validator, Box<dyn Error>> {
    let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let schema: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(
        root.join("schemas/data.schema.json"),
    )?)?;
    let wrapped = serde_json::json!({
        "$ref": format!("#/definitions/{name}"),
        "definitions": schema["definitions"],
    });
    Ok(jsonschema::validator_for(&wrapped)?)
}

fn toml_value(text: &str) -> Result<serde_json::Value, Box<dyn Error>> {
    Ok(toml::from_str(text)?)
}

const A_HAUNT: &str = r#"
number = 12
name = "The Test"
hidden_traitor = { exchange_tokens = true }
setup = [
  { do = "spawn", monster = "ghoul", at = { kind = "random", area = "basement" }, count = { kind = "by_players", table = { "3" = 2, "5" = 4 } } },
  { do = "place_token", token = "bone", at = { kind = "each_room_with", symbol = "omen" } },
  { do = "end_haunt", winner = "traitor", reason = "it was fated" },
]
[[monsters]]
id = "ghoul"
name = "Ghoul"
stats = [{ stat = "might", value = { kind = "track", per = 1, plus = 2 } }]
defeat = { kind = "hp", hp = { kind = "half_players", round_up = true } }
immune_to = [{ kind = "stat", stat = "sanity" }, { kind = "item", item = "axe" }]
[[counters]]
id = "bones"
[track]
end = 9
advance = "traitor_turn"
events = [{ at = 3, steps = [{ do = "change_counter", counter = "bones", by = { kind = "fixed", value = 1 } }] }]
[goals.heroes]
kind = "any_of"
goals = [{ kind = "escape", via = "foyer" }, { kind = "track_end" }]
[goals.traitor]
kind = "kill_all"
target = "heroes"
"#;

#[test]
fn a_written_haunt_matches_its_schema() -> Result<(), Box<dyn Error>> {
    let validator = definition("HauntDef")?;
    let errors: Vec<String> = validator
        .iter_errors(&toml_value(A_HAUNT)?)
        .map(|error| format!("{}: {error}", error.instance_path()))
        .collect();
    assert!(errors.is_empty(), "{}", errors.join("\n"));
    Ok(())
}

#[test]
fn haunts_with_mistakes_do_not_match_the_schema() -> Result<(), Box<dyn Error>> {
    let validator = definition("HauntDef")?;
    for (what, text) in [
        ("no number", "name = \"x\""),
        ("a number past 50", "number = 51"),
        ("an unknown field", "number = 1\nsurprise = true"),
        (
            "an unknown step",
            "number = 1\nsetup = [{ do = \"dance\" }]",
        ),
        (
            "a step missing what it needs",
            "number = 1\nsetup = [{ do = \"spawn\" }]",
        ),
        (
            "an unknown goal",
            "number = 1\n[goals.heroes]\nkind = \"win_somehow\"",
        ),
        (
            "an unknown amount",
            "number = 1\ncounters = [{ id = \"c\", start = { kind = \"lots\" } }]",
        ),
        (
            "a bad winner",
            "number = 1\nsetup = [{ do = \"end_haunt\", winner = \"monsters\", reason = \"x\" }]",
        ),
        (
            "a bad group",
            "number = 1\nsetup = [{ do = \"drop_items\", who = \"nobody\" }]",
        ),
        (
            "a monster without a name",
            "number = 1\nmonsters = [{ id = \"x\" }]",
        ),
    ] {
        let instance = toml_value(text)?;
        assert!(!validator.is_valid(&instance), "{what} should not validate");
    }
    Ok(())
}

#[test]
fn every_step_and_goal_has_a_schema_that_accepts_it() -> Result<(), Box<dyn Error>> {
    let step = definition("SetupStep")?;
    let goal = definition("Goal")?;
    for text in [
        "do = \"place_token\"\ntoken = \"t\"\nat = { kind = \"revealer_room\" }",
        "do = \"remove_token\"\ntoken = \"t\"\nat = { kind = \"traitor_room\" }",
        "do = \"spawn\"\nmonster = \"m\"",
        "do = \"move_explorers\"\nwho = \"heroes\"\nto = { kind = \"room\", room = \"foyer\" }",
        "do = \"set_counter\"\ncounter = \"c\"\nvalue = { kind = \"counter\", counter = \"d\" }",
        "do = \"change_counter\"\ncounter = \"c\"\nby = { kind = \"heroes_alive\" }",
        "do = \"set_track\"\nvalue = 3",
        "do = \"trait_change\"\nwho = \"active\"\nstat = \"might\"\ndelta = -1",
        "do = \"drop_items\"\nwho = \"everyone\"",
        "do = \"search_and_place_tile\"\nroom = \"chapel\"",
        "do = \"give_item\"\nwho = \"revealer\"\nitem = \"axe\"",
        "do = \"set_role\"\nwho = \"heroes\"\nrole = \"traitor\"",
        "do = \"become_monster\"\nwho = \"heroes\"\nmonster = \"m\"",
        "do = \"reveal_text\"\nto = \"traitor\"\ntext = \"hi\"",
        "do = \"reveal_traitor\"",
        "do = \"end_haunt\"\nwinner = \"heroes\"\nreason = \"r\"",
    ] {
        let instance = toml_value(text)?;
        assert!(step.is_valid(&instance), "{text}");
    }
    for text in [
        "kind = \"kill_all\"\ntarget = \"monsters\"\nmonster = \"m\"",
        "kind = \"escape\"\nvia = \"foyer\"",
        "kind = \"bring_item_to_room\"\nitem = \"axe\"\nroom = \"foyer\"",
        "kind = \"counter_at_least\"\ncounter = \"c\"\ntarget = { kind = \"half_players\" }",
        "kind = \"survive_turns\"\nn = 4",
        "kind = \"track_end\"",
        "kind = \"destroy_item\"\nitem = \"axe\"",
        "kind = \"all_of\"\ngoals = [{ kind = \"track_end\" }]",
        "kind = \"any_of\"\ngoals = []",
    ] {
        let instance = toml_value(text)?;
        assert!(goal.is_valid(&instance), "{text}");
    }
    Ok(())
}

fn data_with(def: &str) -> Result<data::GameData, Box<dyn Error>> {
    let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let mut text = std::fs::read_to_string(root.join("data.toml"))?;
    // Without the haunts that are written, which end the file.
    if let Some(written) = text.find("\n[[haunt_defs]]") {
        text.truncate(written);
    }
    text.push_str("\n[[haunt_defs]]\n");
    text.push_str(def);
    Ok(text.parse()?)
}

#[test]
fn a_written_haunt_is_checked_against_the_game_data() -> Result<(), Box<dyn Error>> {
    // Haunt 12 exists in the data, and what this one names is all there.
    let good =
        "number = 12\ncounters = [{ id = \"c\" }]\nmonsters = [{ id = \"m\", name = \"M\" }]\n";
    let data = data_with(good)?;
    assert!(data.haunt_def(12).is_some());
    assert!(data.haunt_def(13).is_none());
    for (what, text) in [
        ("a haunt that is not in the book", "number = 99"),
        (
            "a step naming a counter that is not there",
            "number = 12\nsetup = [{ do = \"set_counter\", counter = \"nope\", value = { kind = \"fixed\", value = 1 } }]",
        ),
        (
            "a spawn of a monster that is not there",
            "number = 12\nsetup = [{ do = \"spawn\", monster = \"nope\" }]",
        ),
        (
            "a room that is not one",
            "number = 12\nsetup = [{ do = \"move_explorers\", who = \"heroes\", to = { kind = \"room\", room = \"nowhere\" } }]",
        ),
        (
            "an item that is not an item",
            "number = 12\nsetup = [{ do = \"give_item\", who = \"heroes\", item = \"nope\" }]",
        ),
        (
            "a goal on a track the haunt does not have",
            "number = 12\ngoals = { traitor = { kind = \"track_end\" } }",
        ),
        (
            "a track that goes away from its end",
            "number = 12\ntrack = { start = 5, end = 1, step = 1 }",
        ),
        (
            "a table for no player count",
            "number = 12\ncounters = [{ id = \"c\", start = { kind = \"by_players\", table = { \"x\" = 1 } } }]",
        ),
        (
            "a counter twice",
            "number = 12\ncounters = [{ id = \"c\" }, { id = \"c\" }]",
        ),
    ] {
        assert!(data_with(text).is_err(), "{what} should be refused");
    }
    // And a haunt written twice.
    let twice = format!("{good}\n[[haunt_defs]]\nnumber = 12\n");
    assert!(data_with(&twice).is_err());
    Ok(())
}
