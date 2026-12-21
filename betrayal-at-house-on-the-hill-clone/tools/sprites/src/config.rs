//! The tool's hand-written settings files, with types generated from `schemas/`.

mod art_notes {
    include!(concat!(env!("OUT_DIR"), "/art_notes.rs"));
}

mod recolor {
    include!(concat!(env!("OUT_DIR"), "/recolor.rs"));
}

pub use art_notes::ArtNotes;
pub use recolor::Recolor;
