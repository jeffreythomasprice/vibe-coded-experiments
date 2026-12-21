//! Generates Rust types from the JSON Schemas in `schemas/`, for use in build scripts.

use std::path::{Path, PathBuf};

use serde_json::Value;
use typify::{TypeSpace, TypeSpaceSettings};

#[derive(Debug, thiserror::Error)]
pub enum SchemaGenError {
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("bad schema {}: {source}", path.display())]
    Json {
        path: PathBuf,
        source: serde_json::Error,
    },
    #[error("cannot generate types from {}: {source}", path.display())]
    Typify {
        path: PathBuf,
        source: Box<typify::Error>,
    },
    #[error("generated code from {} does not parse: {source}", path.display())]
    Syntax { path: PathBuf, source: syn::Error },
    #[error("OUT_DIR is not set; this must run from a build script")]
    NoOutDir,
}

/// Removes numeric bounds, which typify would turn into `NonZero` types. They are for
/// editors and the schema test to check, not part of the Rust types.
fn strip_bounds(schema: &mut Value) {
    match schema {
        Value::Object(object) => {
            for key in ["minimum", "maximum"] {
                // Only the keyword, never a property that happens to have this name.
                if object.get(key).is_some_and(Value::is_number) {
                    object.remove(key);
                }
            }
            object.values_mut().for_each(strip_bounds);
        }
        Value::Array(items) => items.iter_mut().for_each(strip_bounds),
        _ => {}
    }
}

/// Writes `$OUT_DIR/<out_name>.rs` with the types of `schema`, and tells cargo to run the
/// build script again when the schema changes.
pub fn generate(schema: &Path, out_name: &str) -> Result<(), SchemaGenError> {
    println!("cargo:rerun-if-changed={}", schema.display());
    let path = schema.to_owned();
    let io_error = |path: &Path| {
        let path = path.to_owned();
        move |source| SchemaGenError::Io { path, source }
    };

    let typify_error = |path: &Path| {
        let path = path.to_owned();
        move |source| SchemaGenError::Typify {
            path,
            source: Box::new(source),
        }
    };

    let text = std::fs::read_to_string(schema).map_err(io_error(schema))?;
    let json_error = |source| SchemaGenError::Json {
        path: path.clone(),
        source,
    };
    let mut json: Value = serde_json::from_str(&text).map_err(json_error)?;
    strip_bounds(&mut json);
    let root: schemars::schema::RootSchema = serde_json::from_value(json).map_err(json_error)?;

    let mut types = TypeSpace::new(&TypeSpaceSettings::default());
    types.add_root_schema(root).map_err(typify_error(&path))?;
    let file = syn::parse2(types.to_stream().map_err(typify_error(&path))?)
        .map_err(|source| SchemaGenError::Syntax { path, source })?;

    let out_dir = std::env::var_os("OUT_DIR").ok_or(SchemaGenError::NoOutDir)?;
    let out = Path::new(&out_dir).join(format!("{out_name}.rs"));
    std::fs::write(&out, prettyplease::unparse(&file)).map_err(io_error(&out))
}
