# Sprite generation

Turns `things` in `data.toml` into transparent PNGs and `textures` into seamless
tiles: generate with Gemini, process with code, review, redo the failures.

## House style

NES colors, 64 pixels per tile, flat front-facing view (NES Legend of Zelda, no
isometric angles). These are the defaults, so no flags are needed.
`tools/sprites/style_ref.png` is the style reference, used automatically for grids.

## Build everything

```bash
cargo run --release -p sprites -- plan                # what would be generated
cargo run --release -p sprites -- run                 # generate what is missing, then process
cargo run --release -p sprites -- redo ID ID          # new images for failures
cargo run --release -p sprites -- redo ID --single    # one image per item; most reliable
cargo run --release -p sprites -- process             # recut from raw images, no model calls
```

Results are in `assets/sprites/things/`, `assets/sprites/textures/` and `assets/sprites/review/`. Raw
images are in `assets/sprites/raw/`; keep them, since they cannot be regenerated. In a
full run of 77 calls (about $5), one call failed and several sheets needed redoing.

To add a thing or texture, add it to `data.toml` and use `run`. To redraw one
that already exists, use `redo`.

The steps below are what `run` does, for working on a few items by hand.

## Setup

Generating needs `image-gen` on `PATH`, with a Gemini API key in its config. It uses
the model set in `[image.gemini]` (`gemini-3.1-flash-image` when this was written).
The tool finds the project from where it was built; `--root DIR` points it elsewhere.

## Data fields

`placement`, `size` and `footprint` are explained in the comment above the first
thing in `data.toml`. `size` is in tiles. A tile is 64 pixels by default.

## 1. Generate a sheet

```bash
cargo run --release -p sprites -- generate chair mirror cobwebs meat_hooks crows \
    spectral_dancers candelabra water_stain porcelain_doll \
    --out assets/sprites/raw/square1
```

- `--style` defaults to `nes`. `gb` (4 shades) still works.
- All ids on a sheet must have the same `size`.
- `--cols` defaults to 3. The ids must fill every cell of the grid.
- `--ref sheet.png` uses a different reference; `--no-ref` uses none. Single items
  never get the default reference.
- `--dry-run` prints the prompt without calling the model.

Each run writes `<out>.png` and `<out>.json` (ids, grid and prompt). Keep both:
the same image cannot be generated again. An existing image is never overwritten.
`process` cuts sheets in name order, and `run` and `redo` number theirs (`0001-1x1`),
so a hand-named sheet sorts after all of them and wins over later redos.

Grids that worked:

| size | ids | --cols |
|---|---|---|
| 1x1 | 9 | 3 |
| 1x2 | 3 | 3 |
| 2x1 | 3 | 1 |
| 2x1 | 6 | 2 |
| 2x2 | 4 | 2 |

A 3x1 or 3x2 thing is generated alone. Grids larger than 3x3 are untested.

## 2. Cut it up

```bash
cargo run --release -p sprites -- slice assets/sprites/raw/square1.png --out assets/sprites/things
```

Several sheets can be given; a later sheet overwrites an earlier one for the same
id, which is how redone items replace failures. `--tile` changes the resolution
from the same sheets, at no cost.

The cutter removes the background, erases stray grid lines, assigns each shape to
its cell, shrinks it and locks it to the palette. Sprites are centered and rest on
the bottom edge. It exits with an error if an item is missing.

## 3. Review

```bash
cargo run --release -p sprites -- review assets/sprites/things --out assets/sprites/review.png
```

The cutter cannot tell whether a picture is right, so look at every sprite. Also
glance at the raw sheet for duplicated or invented objects.

## 4. Redo failures

Run `generate` with just the failed ids, then pass the new sheet last to
`slice`. If the same mistake repeats, add a line to
`tools/sprites/art_notes.toml`. A note replaces the game description in the
prompt, so `data.toml` stays unchanged.

## Characters

The cast is `characters` in `data.toml`. Each gets a 96 pixel portrait
(`assets/sprites/portraits/`) and 16 board frames (`assets/sprites/mobs/`,
`<id>_<facing>_<idle|walk>_<a|b>.png`), from two model calls.

```bash
cargo run --release -p sprites -- character ID [ID…] --dry-run   # print the prompts
cargo run --release -p sprites -- character ID [ID…]             # generate what is missing
cargo run --release -p sprites -- redo ID                        # new portrait and frames
cargo run --release -p sprites -- redo ID --sheet                # new frames only
```

- What the prompts use: `name` (portrait only), `age`, `height`, `weight` and `appearance`. Age,
  height and weight are given as "age 23 (6'4\" tall, 288 lbs.)" with an instruction to show them
  in the face and build; `hobbies` and `birthday` are not used. Write `appearance` for the face,
  hair, clothes, one held item and colors, and leave out age and build, which come from the
  other fields. No pink, purple, magenta or violet (a data test enforces it). Characters with
  `height`/`weight` missing are drawn as average.
- Sprites of a sheet share one scale, and each character is scaled to fill their cell, so
  height and weight change the build but not the sprite's size on screen.
- The portrait is generated first and sent as the reference for the sheet, so redo the
  sheet after redoing a portrait.
- A sheet is 4 columns (idle A, idle B, walk A, walk B) by 3 rows (down, up, right). Left
  is right mirrored.
- Some frames are made from the first idle frame, not taken from the model, which cannot
  keep them steady. The second idle frame lowers everything above the legs by 2 pixels. The
  walk frames facing down and up raise one foot, then the other: in front of the clothes
  facing down, behind the hem facing up. Only the side walk is drawn.
- All frames of a sheet are shrunk by one scale, so they do not jitter in size. Only the
  newest sheet of a character is cut.
- Characters are locked to the NES palette plus skin, hair and dim tones (`Style::Cast`).
- A pale frame drawn around a portrait is trimmed off.
- Check `assets/sprites/review/characters-<id>.png`, and the raw sheet for extra figures. Also
  look at skin: the palette snap sometimes turns it bright orange, in one view or in all (the
  fix is `redo ID --sheet`, or `redo ID` if the portrait has it). A "background is uneven"
  warning appeared on about half the sheets and did no harm.
- The `id` is used in file names and does not have to match `name`.

## Monsters

Every haunt monster with an `appearance` in `data.toml` gets 16 board frames
(`mobs/monster_<id>_…`) from one model call, and no portrait. `art` on a monster files it
under another id so that several share a look, and `sways` marks the legless ones.

- `character monster_<id>` and `redo monster_<id> --sheet` work as for characters.
- A monster's sheet has four rows (down, up, left, right), since the model insists on a square
  grid; the left row is replaced by the mirrored right. Asked for three rows, it drew four
  anyway for some creatures and the cut went through them.
- For the swaying ones, every walk frame is made from the standing one by leaning its top.
- A token with `shown = "figure"` and an `appearance` gets frames as a monster does, under its
  id without `_token` (`victim_token` is `monster_victim`).
- Haunt tokens and items with an `icon` are drawn with the other icons. Their ids must differ
  from thing ids, since both come from the same raw sheets.

## Textures

```bash
# generate into assets/sprites/raw/textures (calls the model)
cargo run --release -p sprites -- texture marble_checker sooty_brick
# make seamless tiles (no model calls, repeatable)
cargo run --release -p sprites -- texture marble_checker sooty_brick --out assets/sprites/textures
```

Each texture is one image and one tile. The tool crops to the best repeating
stretch and blends the seam: both directions for floors and fills, sideways only for walls.
Check `assets/sprites/textures/previews/`. Cropping can squash a pattern slightly.

If a texture's shapes are good but a color is wrong, swap palette colors in
`tools/sprites/recolor.toml` instead of generating again. It applies to textures only.

## Things the model did wrong in testing

| Problem | What handles it |
|---|---|
| Added a second row on one-row sheets of tall items | Redo with `--single` |
| Drew bricks behind wall items, floor under floor items | Prompt says to draw only the object |
| Rejected 21:9 although it is listed | Ratio removed from the tool |
| Drew furniture at isometric angles | Prompt demands a flat front view |
| Thin lines vanished (cobwebs) | Art note asks for thick strands |
| Wrote item names under sprites | Prompt says the item list is not captions |
| Drew grid lines anyway | Cutter erases them |
| Drew scenery from the description (a doorway with the cobwebs) | Art note |
| Drew a panel behind a wall stain | Art note |
| Added or duplicated items | Fill every cell; check the raw sheet |
| Made a full sheet when asked for one item | Single items get different wording |
| Copied the reference sheet's items for a single redo | Leave out `--ref` for single items |
| Rejected the image size | Tool snaps to Gemini's supported ratios |
| Background not exactly magenta | Cutter reads it from the sheet's border |
| Drew 6 narrow figures in a row of 4 | Character sheets are square, so cells are tall |
| Drew a white border on a portrait | Processing trims it |

## Known limits

- Magenta and purple are removed along with the background.
- The output is imitation pixel art, shrunk by code. Fine lines can break up, and
  some surfaces look speckled.
- The palette is the NES colors plus 10 dark muted ones (without them, greys and
  olives turn teal). It is NES-like, not authentic.
- Items are each scaled to fill their canvas, so relative scale between sprites is
  not true to life.
- Translucent things come out solid.
- Textures with a distinctive detail (lettering, a tuft of straw) repeat visibly
  every tile.
- Gemini batch mode (half price) is not used.

## Icons

Interface symbols are `icons` in `data.toml`, and every card has one of its own, drawn
from the card's `icon` text under the card's id. All are one tile each, written to
`assets/sprites/icons/`. `run`, `plan` and `redo` handle them like things, but on sheets of
their own, with their own prompt and no style reference. Their raw sheets are numbered with
the things' in `assets/sprites/raw/`.

On the first sheet the model drew 8 figures instead of 2, so use `redo ID --single` if a
sheet is wrong. The `arrow` is drawn white so that the game can tint it.
