# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## State of the project

A haunted-house game in the style of Betrayal at House on the Hill, written in Rust as a wgpu + winit browser app (built with Trunk). So far the app builds the map: three boards (basement, ground floor, second floor) that the original game's rooms (`data.toml`, from the scans in `assets/scans/ocr/rooms.toml`) are placed on from a deck, with doors lining up. The doors of a room are fixed to the sides printed on it. The game starts with fixed rooms, not random ones: the entrance hall, foyer and grand staircase in a column on the ground floor (everyone starts in the entrance hall, whose south door is the front door and leads nowhere), the upper landing and the basement landing. The basement landing is cut off until the stairs from the basement are placed, or someone falls or slides down the coal chute or rides the mystic elevator. Play has two phases. First the players are picked from a grid of the cast's portraits (at least one). Then they take turns in a random order, shown by the portraits along the top, the active one first. Each character has four stats (Might, Speed, Sanity, Knowledge), with printed tracks (rolling from a quality is still supported); Speed is how many rooms they can enter in a turn, and a check of any of them rolls that many dice (faces 0, 1, 2). Their animated sprites walk between rooms, using stairs and the front door to change boards: clicking a placed room they can reach sends the active character to a random cell in it. Clicking an empty position that opens off a reachable room discovers a room there (`map/reveal.rs`): they walk into the room beside it first, and only then is a room drawn (no room is known, so the highlight shows no doors). Rooms are drawn until one fits the position; if none ever will, the position is boarded up for good (shown with the blocked door sprites, never offered again) and the turn ends. Otherwise the drawn room is shown on the position with its doors; `Q`/`E` turn it, but only the ways it fits, and the position cannot be changed. Clicking the position walks them to the doorway, where the room is put down (one more speed), and they step in; its card is shown only once they are inside. A turn also ends when speed runs out, or with Space/Enter or the End turn button (not while a room is being discovered). Hovering shows the distance and speed left, and hovering a portrait shows that character's stat tracks. A newly placed room draws a card from the event or item deck (which one is the room's `card`; a room with no `card` draws none, and does not end the moving); the card is shown with its chart, dice are rolled for it, and the turn ends when it is put away. An omen draws nothing yet: `Map::draw_omen` in `map/flow.rs` only logs, and is where omens will go. A room's printed rules (`rules` in the data) are fixtures that come with it: they fire when a room is entered (`enter`), left (`exit`), crossed (`cross`, leaving by another side than the one entered by) or when a turn ends in it (`end_turn`), or by a button (`use`); `limit` lets each character have one go, and `requires` makes one depend on another room being in the house. A walk that leaves a room with such a rule stops at its edge for it (`map/walk.rs`), and `stop_moving` ends it there. Falling (the collapsed room's `fall`) draws a room for the basement at random, but the player picks where it goes, turning it with `Q`/`E` (no Esc), and with none left to draw they pick a room in play; the laundry chute's move to the basement likewise has them pick a basement room (`Target::NewRoom` and `Target::Room` in `cards`, `Map::prepare_pick` in `map/flow.rs`). The mystic elevator's `move_room` lets the player pick where it goes (no Esc: once rolled it has to move, and with no place to go the card says so and skips it), and it takes whoever is in it along. While a place is picked the dice and what they came to stay on screen by the prompt. A card that reaches several characters lists what came of it for each, deaths are announced, and the view glides (`CameraController::glide_to`, `GLIDE_SPEED` in `map.rs`) to the next active character or to anyone a card moved, once the card is put away. Cards can reach other players, move people, leave fixtures in rooms or conditions on characters, and kill: the dead leave the board and the turn order, with a cross over their portrait. Clicking a portrait (or its stat panel) holds the panel open, where the active character can use or drop items; `Esc` closes what is on top. Characters left standing wander about their room, favouring things. the wheel or `-`/`=` zoom, right-drag, WASD or the arrows pan, and clicking the minimap jumps (holding and dragging on it keeps moving the view). Each character has a color (the `color` in the data, shared with exactly one other character, their `pair`; the original game never had both in one game, so the selection screen only warns when both are picked, and the two then get lighter and darker shades of it, from `colors.rs`), used for their mark on the minimap, their portrait's edge (thicker and brighter for the active character and the one hovered), the selection screen's portrait outlines (brighter and thicker when picked) and the outline that shows through anything hiding them (there is no outline otherwise); clicking a portrait centers on them. A Rust tool (`tools/sprites`) generates the art.

**`TODO.md` is for humans only. Do not read it, and above all never write to it.** This includes indirect access, such as searches or diffs that would show its contents or bulk edits that would touch it.

This directory is one project inside a larger git repository (`vibe-coded-experiments`), so scope git commands and searches to it.

## Rust conventions

- Handle errors where it is appropriate to; elsewhere return the same error or wrap it. Prefer this over `unwrap` or `expect`.
- Use explicit error types where possible (`thiserror` or similar).
- Prefer structured logging with the `log` or `tracing` crates.

## Tooling

All tooling is written in Rust, including new and one-off project helpers. Do not add Python or shell scripts. Python one-offs for local scratch work are fine, but only Rust tools are committed to the repo.

- A tool is a workspace crate under `tools/<name>` (add it to `members` in the root `Cargo.toml`), with its dependencies declared in `[workspace.dependencies]`.
- Share code through lib crates under `crates/` rather than copying it. `atlas` is the manifest format and `data` is the typed `data.toml`. Logic that the game and a tool, or two tools, both need goes in such a crate.
- The Rust conventions above apply to tools too: `thiserror` error types, errors returned or wrapped rather than unwrapped, and `tracing` for logging, set up with a `tracing-subscriber` `EnvFilter` writing to stderr (see `tools/atlas-pack/src/main.rs`).

## Schemas

Every hand-written data file has a JSON Schema in `schemas/` (draft-07), which is the one source of truth for its shape. `data.toml`, `assets/atlas.toml` and the sprite tool's `art_notes.toml` and `recolor.toml` get their Rust types generated from it by `build.rs` (`schema_gen::generate`, using typify). Change the schema, not the Rust; `description`s become doc comments. Helpers and checks a schema cannot express go in hand-written `impl`s beside the `include!`.

- Numeric `minimum`/`maximum` are stripped before code generation, and typify does not check array lengths of a `Vec`. `crates/data/tests/schemas.rs` validates every data file against its schema; add new files to its list.
- The `#:schema` line at the top of each TOML file gives editors (Taplo, Even Better TOML) validation and completion.
- Machine-written files (sheet and bundle manifests) keep hand-written serde types.

## Workspace

- `crates/game`: shared library. `gfx/` is the 2D graphics system, `demo.rs` what is on screen and which phase, `select.rs` the character selection screen, `colors.rs` character colors and shades, `map.rs` the map screen's state and input, `map/flow.rs` cards, items, death and turns, `map/reveal.rs` discovering a room (walk, draw, turn, step in), `map_view.rs` its drawing, `card_view.rs` and `panel_view.rs` the layout of the card and the stat panel, `ui/` the shared pieces (buttons, boxes, text, dice), `layout.rs` where the boards sit, `minimap.rs` the minimap's geometry, `room_view.rs` how a room is drawn, `map/rules.rs` rooms' printed rules, `map/walk.rs` walking past rooms that have rules for those leaving, `app.rs` winit events and `loader.rs` bundle downloads (the last two are wasm only, as is `gfx/renderer.rs`).
- `crates/camera`: the zoom and pan camera, with limits. Pure logic.
- `crates/house`: the boards, the deck and discard pile, and the placement rules. Rooms with a `start` in the data are put down where it says when the house is made, and are not in the deck. Nothing else is drawn ahead: `draw_for` draws until a room fits a given position (discarding the rest, reshuffling the pile) or says `NeverFits`, and `board_up` then walls the position off. A room needs a door meeting a neighbor's, and a door facing a wall is blocked. `StairLink`s (a room's `stairs` in the data) join rooms: both get the stair thing once both are placed (a room is made again to add it, and `place` returns those that were), and `nav.rs` finds paths across them a cell at a time; a one-way link (the coal chute) lands on the other room's cell nearest its middle. `draw_anywhere` and `place_in` (falling: a room is drawn for a board, and the player puts it down at a place from `spots_in`, turned to one of `fitting_turns`), `spots_for` and `move_room` (the elevator) put or move a room without a door to enter by. Pure logic.
- `crates/mobs`: players and monsters, their cells, walking, idle wandering (`wander.rs`), facing and animation pose. Pure logic.
- `crates/atlas`: the atlas manifest format, shared by the packer and the game.
- `crates/data`: types and loader for `data.toml`, used by the sprite tool and the game. The types are generated (see Schemas).
- `crates/stats`: a character's stat tracks, rolled from the data. Pure logic.
- `crates/cards`: the event and item decks, inventories, and `Resolution`, which carries a card out a step at a time, asking for decisions. What it cannot do itself (moving people, fixtures, doors) comes back as commands. Pure logic.
- `crates/schema-gen`: turns a JSON Schema into Rust types, from a `build.rs`.
- `crates/rooms`: generates a room (a `ROOM_SIZE` square grid, doors, things) from the game data. Pure logic; every walkable cell must stay reachable. A layout style is a `data::Layout` variant plus a module in `src/style/`.
- `crates/web`: browser entry point, `index.html` and the log filter (`LOG_FILTER` in `src/main.rs`; add new workspace crates to it).
- `tools/atlas-pack`: the offline texture packer.
- `tools/room-preview`: prints generated rooms as text (`cargo run -p room-preview -- [ROOM_ID…] --count 3`).
- `tools/scan-crop`: finds and cuts pieces out of the scanned PDFs in `assets/scans/raw/`; `assets/scans/ocr/` holds the hand transcriptions (TOML) and their cropped images. Not yet part of `data.toml`. Its `book` and `ocr` commands turn a rulebook scan (spreads, some upside down) into a clean one-page-per-page PDF in `assets/scans/clean/` and tesseract drafts for the markdown in `assets/scans/ocr/`; the method is in `SCANS.md`.
- `tools/sprites`: the art pipeline (see below).

```bash
trunk serve --open        # run at http://localhost:8000
trunk build --release     # output in dist/
cargo clippy --workspace --target wasm32-unknown-unknown -- -D warnings
cargo clippy -p sprites -p scan-crop -p atlas-pack -p data -p rooms -p room-preview -p schema-gen -p camera -p house -p mobs -p stats -p cards --all-targets -- -D warnings   # tools, on the host
cargo fmt --all
cargo test --workspace
```

Parts of `game` only compile for wasm, so a plain host `cargo check` does not cover them. The demo page takes `?delay=ms` (hold back the main bundle) and `?webgl` (skip WebGPU).

Trunk watches only the directories listed in `Trunk.toml`. Add new source directories there. Deleting a file does not trigger a rebuild until something else changes.

## Graphics and atlases

`assets/atlas.toml` lists the bundles. A Trunk `pre_build` hook packs them into `build/atlas/` (gitignored), which is served as `atlas/`. Nothing packed is committed.

- `boot` loads first and holds what the loading screen needs: `white`, the `missing` placeholder and the font. `main` holds everything in `things/`, `textures/`, `mobs/`, `portraits/` and `icons/`, such as `things/<id>` and `icons/<id>`.
- Sprites are referred to by `SpriteId`, from `SpriteTable::resolve(name)`. It can be resolved before its bundle arrives and draws as `missing` until then.
- Each frame builds a `DrawList` (sprites with any scale or rotation, rectangles, lines, text). World units are pixels, y down, 64 per tile. Colors are sRGB with straight alpha, and no sRGB conversion happens anywhere.
- To add a font, add it to a bundle's `fonts` with the `px` that matches its pixel grid (the packer warns otherwise). A font's `fallback` supplies the characters it lacks (`Early GameBoy` has no ``#$%&+/=@\^_`{}``; Intel One Mono fills them), at the size given or else matched on cap height. Its `replace` takes characters the primary has but draws as icons.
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

The single source of content, read by the art pipeline and the game. Its shape is `schemas/data.schema.json`.

- `characters`: who a player can be. `color` and `pair` are the two characters sharing a color, normally only one of whom plays (checked on load; the selection screen warns if both are picked). `appearance` is what their portrait and sprites are drawn from (see `SPRITES.md`); the frame names are `data::Pose`. `stats` gives each stat track either printed as `{ track, start }` (all the data does) or as a quality, `good`, `average` or `poor`, to roll from `stats`. A comment in `data.toml` says how printed tracks are shaped.
- `stats`: the length of a stat track, and the ranges its ends are drawn from for each quality.
- `rooms`: `areas` lists which parts of the house a room may appear in (`ground_floor`, `second_floor`, `basement`); `signature` is the id of its defining thing. `doors` lists the sides (`north` is the top as first drawn) and `card` is optional (`event`, `item` or `omen`). `start = [x, y]` puts the room down when the game starts, `front_door` is a side of the one at `[0, 0]` that leads nowhere, `stairs = { thing, to, one_way }` is a walkable staircase thing to another room, `text` is what is printed on the room and `rules` what it does (fixtures, see above). `layout` picks the style (`open`, `grid`, `hallway`, `maze`) and its parameters. Optional `floor`/`wall` lists override the tag match.
- `things`: `size` is the sprite in tiles (64 px each) and `footprint` is the space it reserves on its `placement` surface. They differ because of the angled top-down view. Only `floor` things block movement. The comment above the first thing defines each `placement`.
- `textures`: floor and wall styles, not placeable objects. A room can use a texture of the right surface that shares at least one tag with it. `fill` textures (chasm, water) are named by a layout.
- `icons`: one-tile symbols for the interface (the stat overlay's skull and arrow). Their ids must differ from thing ids.
- `cards`: the `event` and `item` decks. A card's `check` rolls a stat's value in dice (`roll` a fixed number), and `outcomes` are read from the highest `at_least` down, ending at 0. `effects` are the vocabulary of what cards can do; add to the `Effect` definition in the schema and to `resolve.rs` and `describe.rs`. Every card's `icon` is the prompt for its picture, `icons/<id>`, so card ids must differ from thing and icon ids. Whatever a card leaves in a room shows that picture there, explained on hover.

`tags` are how rooms are matched with things and textures.
