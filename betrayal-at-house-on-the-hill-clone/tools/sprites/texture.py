#!/usr/bin/env python3
"""Generate floor and wall textures and turn them into seamless tiles.

generate: texture.py ID ... --raw DIR        (calls the model; needs image-gen)
tile:     texture.py ID ... --raw DIR --out DIR   (no model calls; needs the venv)
"""
import argparse
import pathlib
import subprocess
import sys
import tomllib

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parents[1]

SURFACE = {
    "floor": "a floor seen from directly above",
    "wall": "a wall seen straight on, flat, with no floor, ceiling or corners",
}


def build_prompt(t):
    notes = tomllib.loads((HERE / "art_notes.toml").read_text())
    return f"""A repeating background tile for a retro haunted-house video game, drawn as flat digital
pixel art in an NES look: a few flat, muted 8-bit colors, large square chunky pixels, no anti-aliasing.
It shows {SURFACE[t['surface']]}: {t['name'].lower()}. {notes.get(t['id'], t['description'])}
The material fills the whole square image edge to edge, as an evenly repeating pattern at one
consistent scale, about four repeats across. Even lighting, low contrast so that objects drawn on
top stay readable. No border, frame, vignette, objects, characters, text, or pink or purple colors."""


def generate(t, raw):
    png = raw / f"{t['id']}.png"
    cmd = ["image-gen", "generate", build_prompt(t), "--provider", "gemini", "--rewrite", "never",
           "--copies", "1", "-W", "1024", "-H", "1024", "-o", str(png), "--json"]
    result = subprocess.run(cmd, capture_output=True, text=True)
    if result.returncode or not png.exists():
        sys.exit(f"{t['id']}: image-gen failed:\n{result.stdout}\n{result.stderr[-2000:]}")
    print(png)


def wrap_columns(img):
    """Make the left and right edges join.

    Find the stretch of the image that best repeats, crop to one period, then blend the
    start of the crop with what followed its end along the least visible path.
    """
    import numpy as np

    width = img.shape[1]
    k = width // 16  # overlap
    sample = img[::4]
    best = None
    for period in range(width // 2, width - k + 1, 2):
        for x in range(0, width - period - k + 1, 4):
            err = ((sample[:, x:x + k] - sample[:, x + period:x + period + k]) ** 2).mean()
            score = err * (1 + 0.2 * (1 - period / width))  # prefer keeping more of the image
            if best is None or score < best[0]:
                best = score, x, period
    _, x, period = best
    out = img[:, x:x + period].copy()
    start, after = img[:, x:x + k], img[:, x + period:x + period + k]

    cost = ((start - after) ** 2).sum(-1)
    total = cost.copy()
    for row in range(1, len(total)):
        padded = np.pad(total[row - 1], 1, constant_values=np.inf)
        total[row] += np.minimum(np.minimum(padded[:-2], padded[1:-1]), padded[2:])
    seam = int(total[-1].argmin())
    for row in range(len(total) - 1, -1, -1):
        out[row, :seam] = after[row, :seam]
        if row:
            low = max(0, seam - 1)
            seam = low + int(total[row - 1, low:seam + 2].argmin())
    return out


def tile(t, raw, out, size):
    import numpy as np
    from PIL import Image

    import slice as cutter

    img = np.array(Image.open(raw / f"{t['id']}.png").convert("RGB"), float)
    img = wrap_columns(img)
    if t["surface"] == "floor":  # walls only repeat sideways
        img = wrap_columns(img.swapaxes(0, 1)).swapaxes(0, 1)
    index = cutter.quantize(img, "nes")
    small = cutter.shrink(index, np.ones(index.shape, bool), size, size, "nes")
    swaps = tomllib.loads((HERE / "recolor.toml").read_text()).get(t["id"], {})
    before = small[..., :3].copy()
    for old, new in swaps.items():
        match = (before == list(bytes.fromhex(old))).all(-1)
        small[match, :3] = list(bytes.fromhex(new))
    out.mkdir(parents=True, exist_ok=True)
    Image.fromarray(small).convert("RGB").save(out / f"{t['id']}.png")

    # Preview the repeats: 3x3 for floors, a single row of 3 for walls.
    rows = 3 if t["surface"] == "floor" else 1
    sheet = Image.new("RGB", (size * 3, size * rows))
    for y in range(rows):
        for x in range(3):
            sheet.paste(Image.fromarray(small).convert("RGB"), (x * size, y * size))
    previews = out / "previews"
    previews.mkdir(exist_ok=True)
    sheet.resize((sheet.width * 3, sheet.height * 3), Image.NEAREST).save(previews / f"{t['id']}.png")
    print(out / f"{t['id']}.png")


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    p.add_argument("ids", nargs="+")
    p.add_argument("--raw", type=pathlib.Path, required=True, help="folder for generated images")
    p.add_argument("--out", type=pathlib.Path, help="cut tiles from --raw into this folder")
    p.add_argument("--tile", type=int, default=64)
    a = p.parse_args()

    by_id = {t["id"]: t for t in tomllib.loads((ROOT / "data.toml").read_text())["textures"]}
    unknown = [i for i in a.ids if i not in by_id]
    if unknown:
        sys.exit(f"unknown texture ids: {unknown}")
    for i in a.ids:
        if a.out:
            tile(by_id[i], a.raw, a.out, a.tile)
        else:
            a.raw.mkdir(parents=True, exist_ok=True)
            generate(by_id[i], a.raw)


if __name__ == "__main__":
    main()
