//! `assets/atlas.toml`, with types generated from `schemas/atlas.schema.json`.

mod generated {
    include!(concat!(env!("OUT_DIR"), "/atlas.rs"));
}
pub use generated::*;

impl Builtin {
    pub fn name(self) -> &'static str {
        match self {
            Self::White => "white",
            Self::Missing => "missing",
        }
    }
}
