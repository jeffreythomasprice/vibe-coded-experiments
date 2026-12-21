# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## State of the project

A haunted-house game in the style of Betrayal at House on the Hill, written in Rust as a wgpu + winit browser app (built with Trunk). So far the app only shows a graphics demo (a loading screen, then a room of random sprites; `R` reshuffles). There is also game content (`data.toml`) and a Rust tool (`tools/sprites`) that generates its art. `TODO.md` holds the current goals.

This directory is one project inside a larger git repository (`vibe-coded-experiments`), so scope git commands and searches to it.

## Rust conventions

- Handle errors where it is appropriate to; elsewhere return the same error or wrap it. Prefer this over `unwrap` or `expect`.
- Use explicit error types where possible (`thiserror` or similar).
- Prefer structured logging with the `log` or `tracing` crates.

## Tooling

All tooling is written in Rust, including new and one-off project helpers. Do not add Python or shell scripts.

- A tool is a workspace crate under `tools/<name>` (add it to `members` in the root `Cargo.toml`), with its dependencies declared in `[workspace.dependencies]`.
- Share code through lib crates under `crates/` rather than copying it. `atlas` is the manifest format and `data` is the typed `data.toml`. Logic that the game and a tool, or two tools, both need goes in such a crate.
- The Rust conventions above apply to tools too: `thiserror` error types, errors returned or wrapped rather than unwrapped, and `tracing` for logging, set up with a `tracing-subscriber` `EnvFilter` writing to stderr (see `tools/atlas-pack/src/main.rs`).

## Workspace

- `crates/game`: shared library. `gfx/` is the 2D graphics system, `demo.rs` what is on screen, `app.rs` winit events and `loader.rs` bundle downloads (the last two are wasm only, as is `gfx/renderer.rs`).
- `crates/atlas`: the atlas manifest format, shared by the packer and the game.
- `crates/data`: types and loader for `data.toml`, used by the sprite tool and meant for the game.
- `crates/web`: browser entry point, `index.html` and the log filter (`LOG_FILTER` in `src/main.rs`; add new workspace crates to it).
- `tools/atlas-pack`: the offline texture packer.
- `tools/sprites`: the art pipeline (see below).

```bash
trunk serve --open        # run at http://localhost:8000
trunk build --release     # output in dist/
cargo clippy --workspace --target wasm32-unknown-unknown -- -D warnings
cargo clippy -p sprites -p atlas-pack -p data --all-targets -- -D warnings   # tools, on the host
cargo fmt --all
cargo test --workspace
```

Parts of `game` only compile for wasm, so a plain host `cargo check` does not cover them. The demo page takes `?delay=ms` (hold back the main bundle) and `?webgl` (skip WebGPU).

Trunk watches only the directories listed in `Trunk.toml`. Add new source directories there. Deleting a file does not trigger a rebuild until something else changes.

## Graphics and atlases

`assets/atlas.toml` lists the bundles. A Trunk `pre_build` hook packs them into `build/atlas/` (gitignored), which is served as `atlas/`. Nothing packed is committed.

- `boot` loads first and holds what the loading screen needs: `white`, the `missing` placeholder and the font. `main` holds everything in `things/` and `textures/`, under `things/<id>` and `textures/<id>`.
- Sprites are referred to by `SpriteId`, from `SpriteTable::resolve(name)`. It can be resolved before its bundle arrives and draws as `missing` until then.
- Each frame builds a `DrawList` (sprites with any scale or rotation, rectangles, lines, text). World units are pixels, y down, 64 per tile. Colors are sRGB with straight alpha, and no sRGB conversion happens anywhere.
- To add a font, add it to a bundle's `fonts` with the `px` that matches its pixel grid (the packer warns otherwise). `Early GameBoy` has no ``#$%&+/=@\^_`{}``.
- A new bundle also needs loading in `app.rs`.

## Sprite pipeline

`SPRITES.md` is the full reference (house style, generation flags, grid layouts, known model failures). Read it before changing anything in `tools/sprites/`.

```bash
cargo run --release -p sprites -- plan            # show what would be generated
cargo run --release -p sprites -- process         # recut from raw images; free
cargo run --release -p sprites -- run             # generate missing art, then process
cargo run --release -p sprites -- redo ID [ID…]   # new images for bad ones (--single is most reliable)
```

- `run` and `redo` call Gemini through `image-gen` (must be on `PATH`) and cost money. `process` and `plan` do not.
- Files in `assets/sprites/raw/` cannot be regenerated. Never delete or overwrite them.
- Everything in `things/`, `textures/` and `review/` is derived from `raw/`, so fix it through the tool, `art_notes.toml` (prompt overrides) or `recolor.toml` (texture palette swaps), not by editing PNGs.
- Unit tests cover the code, not the art. The cutter cannot tell whether a picture is right, so look at the contact sheets in `assets/sprites/review/`.

The flow is `data.toml` → `sheet.rs` (things, several per sheet, with a `.json` manifest) or `texture.rs` (one image per texture) → `assets/sprites/raw/` → `slice.rs` / `texture.rs` → final PNGs, all in `tools/sprites/src/`. `pipeline.rs` drives it. Images are only written when their pixels change. It decides that a thing is already generated if its id appears in any raw manifest, and sheets are numbered so later redos override earlier ones.

## Game data (`data.toml`)

The single source of content, read by the art pipeline and intended for the game.

- `rooms`: `areas` lists which parts of the house a room may appear in (`grounds`, `ground_floor`, `second_floor`, `basement`); `signature` is the id of its defining thing.
- `things`: `size` is the sprite in tiles (64 px each) and `footprint` is the space it reserves on its `placement` surface. They differ because of the angled top-down view. Only `floor` things block movement. The comment above the first thing defines each `placement`.
- `textures`: default floor and wall styles, not placeable objects. A room can use a texture of the right surface that shares at least one tag with it.

`tags` are how rooms are matched with things and textures.
