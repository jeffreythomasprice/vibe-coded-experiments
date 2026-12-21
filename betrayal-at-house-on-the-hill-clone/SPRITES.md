# Sprite generation

Turns `things` in `data.toml` into transparent PNGs and `textures` into seamless
tiles: generate with Gemini, process with code, review, redo the failures.

## House style

NES colors, 64 pixels per tile, flat front-facing view (NES Legend of Zelda, no
isometric angles). These are the defaults, so no flags are needed.
`tools/sprites/style_ref.png` is the style reference, used automatically for grids.

## Build everything

```bash
.venv/bin/python tools/sprites/build.py plan                # what would be generated
.venv/bin/python tools/sprites/build.py run                 # generate what is missing, then process
.venv/bin/python tools/sprites/build.py redo ID ID          # new images for failures
.venv/bin/python tools/sprites/build.py redo ID --single    # one image per item; most reliable
.venv/bin/python tools/sprites/build.py process             # recut from raw images, no model calls
```

Results are in `assets/sprites/things/`, `assets/sprites/textures/` and `assets/sprites/review/`. Raw
images are in `assets/sprites/raw/`; keep them, since they cannot be regenerated. In a
full run of 77 calls (about $5), one call failed and several sheets needed redoing.

To add a thing or texture, add it to `data.toml` and use `run`. To redraw one
that already exists, use `redo`.

The steps below are what `build.py` does, for working on a few items by hand.

## Setup (once)

```bash
python3 -m venv .venv
.venv/bin/pip install -r tools/sprites/requirements.txt
```

`generate.py` needs Python 3.11+ and `image-gen` on `PATH`, with a Gemini API key
in its config. It uses the model set in `[image.gemini]`
(`gemini-3.1-flash-image` when this was written).

## Data fields

`placement`, `size` and `footprint` are explained in the comment above the first
thing in `data.toml`. `size` is in tiles. A tile is 64 pixels by default.

## 1. Generate a sheet

```bash
python3 tools/sprites/generate.py chair mirror cobwebs meat_hooks crows \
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
the same image cannot be generated again.

Grids that worked:

| size | ids | --cols |
|---|---|---|
| 1x1 | 9 | 3 |
| 1x2 | 3 | 3 |
| 2x1 | 3 | 1 |
| 2x1 | 6 | 2 |
| 2x2 | 4 | 2 |

A 3x1 thing is generated alone. Grids larger than 3x3 are untested.

## 2. Cut it up

```bash
.venv/bin/python tools/sprites/slice.py assets/sprites/raw/square1.png --out assets/sprites/things
```

Several sheets can be given; a later sheet overwrites an earlier one for the same
id, which is how redone items replace failures. `--tile` changes the resolution
from the same sheets, at no cost.

The cutter removes the background, erases stray grid lines, assigns each shape to
its cell, shrinks it and locks it to the palette. Sprites are centered and rest on
the bottom edge. It exits with an error if an item is missing.

## 3. Review

```bash
.venv/bin/python tools/sprites/review.py assets/sprites/things --out assets/sprites/review.png
```

The cutter cannot tell whether a picture is right, so look at every sprite. Also
glance at the raw sheet for duplicated or invented objects.

## 4. Redo failures

Run `generate.py` with just the failed ids, then pass the new sheet last to
`slice.py`. If the same mistake repeats, add a line to
`tools/sprites/art_notes.toml`. A note replaces the game description in the
prompt, so `data.toml` stays unchanged.

## Textures

```bash
# generate (calls the model)
python3 tools/sprites/texture.py marble_checker sooty_brick --raw assets/sprites/raw/textures
# make seamless tiles (no model calls, repeatable)
.venv/bin/python tools/sprites/texture.py marble_checker sooty_brick \
    --raw assets/sprites/raw/textures --out assets/sprites/textures
```

Each texture is one image and one tile. The script crops to the best repeating
stretch and blends the seam: both directions for floors, sideways only for walls.
Check `assets/sprites/textures/previews/`. Cropping can squash a pattern slightly.

If a texture's shapes are good but a color is wrong, swap palette colors in
`tools/sprites/recolor.toml` instead of generating again. It applies to textures only.

## Things the model did wrong in testing

| Problem | What handles it |
|---|---|
| Added a second row on one-row sheets of tall items | Redo with `--single` |
| Drew bricks behind wall items, floor under floor items | Prompt says to draw only the object |
| Rejected 21:9 although it is listed | Ratio removed from the script |
| Drew furniture at isometric angles | Prompt demands a flat front view |
| Thin lines vanished (cobwebs) | Art note asks for thick strands |
| Wrote item names under sprites | Prompt says the item list is not captions |
| Drew grid lines anyway | Cutter erases them |
| Drew scenery from the description (a doorway with the cobwebs) | Art note |
| Drew a panel behind a wall stain | Art note |
| Added or duplicated items | Fill every cell; check the raw sheet |
| Made a full sheet when asked for one item | Single items get different wording |
| Copied the reference sheet's items for a single redo | Leave out `--ref` for single items |
| Rejected the image size | Script snaps to Gemini's supported ratios |
| Background not exactly magenta | Cutter reads it from the sheet's border |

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
