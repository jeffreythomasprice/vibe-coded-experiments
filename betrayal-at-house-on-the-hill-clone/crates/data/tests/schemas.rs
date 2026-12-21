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
