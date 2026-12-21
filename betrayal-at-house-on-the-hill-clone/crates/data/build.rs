use std::path::Path;

fn main() -> Result<(), schema_gen::SchemaGenError> {
    schema_gen::generate(Path::new("../../schemas/data.schema.json"), "data")
}
