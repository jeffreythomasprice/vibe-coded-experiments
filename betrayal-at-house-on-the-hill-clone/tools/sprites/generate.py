#!/usr/bin/env python3
"""Generate one grid sheet of things from data.toml with image-gen.

Writes <out>.png and <out>.json (the manifest slice.py reads).
"""
import argparse
import json
import math
import pathlib
import subprocess
import sys
import tomllib

ROOT = pathlib.Path(__file__).resolve().parents[2]
NOTES = pathlib.Path(__file__).with_name("art_notes.toml")
STYLE_REF = pathlib.Path(__file__).with_name("style_ref.png")
# How chunky the model is asked to draw, per tile. Output resolution is set in slice.py.
ART_PIXELS = 32
VIEW = """View: the flat top-down view of the NES Legend of Zelda. Each object is seen straight on from
the front and slightly from above, so its top and front face show. Its front edge is horizontal,
parallel to the bottom of the image, and upright lines are vertical. Never draw an isometric,
diagonal or three-quarter turned angle, and never show a left or right side face.
Long objects run straight left to right."""

RATIOS = [(1, 1), (2, 3), (3, 2), (3, 4), (4, 3), (4, 5), (5, 4), (9, 16), (16, 9)]

STYLES = {
    "gb": "Original Game Boy look: exactly four shades of grey (black, dark grey, "
          "light grey, white), no other colors.",
    "nes": "NES look: a few flat, saturated 8-bit colors per item. Never use pink, "
           "magenta or purple in any item.",
}

PLACEMENT = {
    "floor": "is free-standing: draw only the object, with no floor, ground or shadow under it",
    "floor_decal": "lies flat on the floor, seen from directly above with no perspective",
    "wall": "hangs on a wall, seen from the front: draw only the object, with no wall or bricks behind it",
    "wall_decal": "flat mark on a wall, seen from the front",
    "ceiling": "hangs from above, with its chain or cord",
}


def build_prompt(things, cols, rows, style, has_ref):
    w, h = things[0]["size"]
    notes = tomllib.loads(NOTES.read_text())
    cells = "\n".join(
        f"- row {i // cols + 1}, column {i % cols + 1}: a {t['name'].lower()}. "
        f"{notes.get(t['id'], t['description'])} It {PLACEMENT[t['placement']]}."
        for i, t in enumerate(things)
    )
    ref = ("Match the pixel size, outline and palette of the reference image, "
           "but draw only the items listed here.\n" if has_ref else "")
    subject = "A sprite sheet" if len(things) > 1 else "One single game sprite"
    layout = (f"Layout: {cols} columns by {rows} rows of equal cells, one item centered in each cell,\n"
              "with a wide empty margin so that items never touch each other or cross cells."
              if len(things) > 1 else
              "Layout: exactly one object, large and centered, with a wide empty margin.")
    return f"""{subject} for a retro haunted-house video game, drawn as flat digital pixel art.

{layout}
The whole background is one perfectly flat pure magenta (#FF00FF) digital fill:
no gradient, texture, lighting, floor, wall, cast shadow, grid lines, borders, text or numbers.

Art: each item is a sprite {ART_PIXELS * w} by {ART_PIXELS * h} game pixels, drawn with large square
chunky pixels, a bold dark outline, simple readable shapes, very little detail, no anti-aliasing.
{VIEW}
{STYLES[style]}
{ref}
Draw exactly {len(things)} items, one per cell, never the same item twice.
What to draw in each cell. These lines are instructions, not captions:
the image must contain no writing of any kind and no lines between cells.
{cells}"""


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("ids", nargs="+", help="thing ids, in reading order")
    p.add_argument("--style", choices=STYLES, default="nes")
    p.add_argument("--cols", type=int, default=3)
    p.add_argument("--out", type=pathlib.Path, required=True, help="path without extension")
    p.add_argument("--ref", type=pathlib.Path, help="style reference image (default: style_ref.png on grids)")
    p.add_argument("--no-ref", action="store_true", help="generate without a style reference")
    p.add_argument("--dry-run", action="store_true", help="print the prompt only")
    a = p.parse_args()

    data = tomllib.loads((ROOT / "data.toml").read_text())
    by_id = {t["id"]: t for t in data["things"]}
    unknown = [i for i in a.ids if i not in by_id]
    if unknown:
        sys.exit(f"unknown thing ids: {unknown}")
    things = [by_id[i] for i in a.ids]
    if len({tuple(t["size"]) for t in things}) > 1:
        sys.exit("all items on a sheet must have the same size")

    cols = min(a.cols, len(things))
    # A single item with a sheet as reference makes the model redraw the whole sheet.
    if a.ref is None and not a.no_ref and len(things) > 1 and a.style == "nes" and STYLE_REF.exists():
        a.ref = STYLE_REF
    if len(things) % cols:
        sys.exit("fill every cell: the model tends to invent items for empty ones")
    rows = len(things) // cols
    prompt = build_prompt(things, cols, rows, a.style, a.ref is not None)
    if a.dry_run:
        print(prompt)
        return

    w, h = things[0]["size"]
    aspect = (cols * w) / (rows * h)
    # Gemini rejects sizes that do not reduce exactly to one of its ratios.
    rw, rh = min(RATIOS, key=lambda r: abs(math.log(r[0] / r[1] / aspect)))
    k = 1024 // max(rw, rh)
    width, height = rw * k, rh * k
    a.out.parent.mkdir(parents=True, exist_ok=True)
    png = a.out.with_suffix(".png")
    cmd = ["image-gen", "generate", prompt, "--provider", "gemini", "--rewrite", "never",
           "--copies", "1", "-W", str(width), "-H", str(height), "-o", str(png), "--json"]
    if a.ref:
        cmd += ["--ref-image", str(a.ref)]
    result = subprocess.run(cmd, capture_output=True, text=True)
    if result.returncode or not png.exists():
        sys.exit(f"image-gen failed:\n{result.stdout}\n{result.stderr[-2000:]}")

    a.out.with_suffix(".json").write_text(json.dumps({
        "style": a.style, "cols": cols, "rows": rows, "size": [w, h], "ids": a.ids,
        "ref": str(a.ref) if a.ref else None, "prompt": prompt,
    }, indent=2))
    print(png)


if __name__ == "__main__":
    main()
