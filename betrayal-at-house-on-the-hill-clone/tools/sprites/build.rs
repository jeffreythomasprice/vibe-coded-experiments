use std::path::Path;

fn main() -> Result<(), schema_gen::SchemaGenError> {
    schema_gen::generate(
        Path::new("../../schemas/art_notes.schema.json"),
        "art_notes",
    )?;
    schema_gen::generate(Path::new("../../schemas/recolor.schema.json"), "recolor")
}
