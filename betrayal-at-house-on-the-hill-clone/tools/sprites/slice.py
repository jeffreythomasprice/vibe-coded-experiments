#!/usr/bin/env python3
"""Cut a generated sheet into one transparent, palette-locked PNG per thing."""
import argparse
import json
import pathlib
import sys

import numpy as np
from PIL import Image
from scipy import ndimage

PALETTES = {
    # Darkest to lightest. Generated greys map onto these by brightness.
    "gb": ["0f380f", "306230", "8bac0f", "9bbc0f"],
    # The standard NES colors, then dark muted ones it lacks, without which greys and
    # olives snap to teal or brown.
    "nes": [
            "7c7c7c", "0000fc", "0000bc", "4428bc", "940084", "a80020", "a81000", "881400", "503000",
            "007800", "006800", "005800", "004058", "000000", "bcbcbc", "0078f8", "0058f8", "6844fc",
            "d800cc", "e40058", "f83800", "e45c10", "ac7c00", "00b800", "00a800", "00a844", "008888",
            "f8f8f8", "3cbcfc", "6888fc", "9878f8", "f878f8", "f85898", "f87858", "fca044", "f8b800",
            "b8f818", "58d854", "58f898", "00e8d8", "787878", "fcfcfc", "a4e4fc", "b8b8f8", "d8b8f8",
            "f8b8f8", "f8a4c0", "f0d0b0", "fce0a8", "f8d878", "d8f878", "b8f8b8", "b8f8d8", "00fcfc",
            "282828", "484848", "686868", "383828", "585838", "483830", "685048", "284028", "303048",
            "601820",
    ],
}


def rgb(palette):
    return np.array([[int(c[i:i + 2], 16) for i in (0, 2, 4)] for c in palette], float)


def foreground(img, tolerance):
    """Mask out the background, whose color is read from the sheet's border."""
    border = np.concatenate([img[:4].reshape(-1, 3), img[-4:].reshape(-1, 3),
                             img[:, :4].reshape(-1, 3), img[:, -4:].reshape(-1, 3)])
    bg = np.median(border, axis=0)
    spread = np.percentile(np.linalg.norm(border - bg, axis=1), 95)
    if spread > tolerance:
        print(f"  warning: background is uneven (spread {spread:.0f}); inspect the output")
    # Edge pixels blended with the background keep a magenta tint; drop those too.
    # This also means sprites cannot contain magenta or purple.
    r, g, b = img[..., 0], img[..., 1], img[..., 2]
    tinted = (r - g > 50) & (b - g > 50)
    return (np.linalg.norm(img - bg, axis=2) > tolerance) & ~tinted


def erase_grid(mask, rows, cols):
    """Remove divider lines the model drew between cells despite being told not to."""
    erased = False
    for axis, cells in ((0, rows), (1, cols)):
        length = mask.shape[axis]
        full = mask.mean(axis=1 - axis) > 0.7
        for k in range(cells + 1):
            centre, reach = round(k * length / cells), round(0.06 * length / cells)
            for i in range(max(0, centre - reach), min(length, centre + reach + 1)):
                if full[i]:
                    band = slice(max(0, i - 2), i + 3)
                    mask[(band, slice(None)) if axis == 0 else (slice(None), band)] = False
                    erased = True
    return erased


def oklab(colors):
    """Convert sRGB (0-255) to Oklab, where distance tracks how different colors look."""
    c = colors / 255
    c = np.where(c > 0.04045, ((c + 0.055) / 1.055) ** 2.4, c / 12.92)
    lms = np.cbrt(c @ np.array([[0.4122214708, 0.2119034982, 0.0883024619],
                                [0.5363325363, 0.6806995451, 0.2817188376],
                                [0.0514459929, 0.1073969566, 0.6299787005]]))
    return lms @ np.array([[0.2104542553, 1.9779984951, 0.0259040371],
                           [0.7936177850, -2.4285922050, 0.7827717662],
                           [-0.0040720468, 0.4505937099, -0.8086757660]])


def quantize(img, style):
    """Return a palette index for every pixel."""
    pal = rgb(PALETTES[style])
    if style == "gb":
        luma = img @ [0.299, 0.587, 0.114]
        return np.clip((luma / 256 * 4).astype(int), 0, 3)
    # One row at a time keeps memory small.
    lab = oklab(pal)
    return np.array([((oklab(row)[:, None] - lab) ** 2).sum(-1).argmin(-1) for row in img])


def shrink(index, mask, width, height, style):
    """Downscale by taking each block's most common color, which keeps edges hard."""
    pal = rgb(PALETTES[style]).astype(np.uint8)
    out = np.zeros((height, width, 4), np.uint8)
    ys = np.linspace(0, mask.shape[0], height + 1).astype(int)
    xs = np.linspace(0, mask.shape[1], width + 1).astype(int)
    for y in range(height):
        for x in range(width):
            block = (slice(ys[y], max(ys[y + 1], ys[y] + 1)), slice(xs[x], max(xs[x + 1], xs[x] + 1)))
            m = mask[block]
            if m.mean() < 0.4:
                continue
            out[y, x, :3] = pal[np.bincount(index[block][m]).argmax()]
            out[y, x, 3] = 255
    return out


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("sheets", nargs="+", type=pathlib.Path, help="sheet .png files with .json beside them")
    p.add_argument("--out", type=pathlib.Path, required=True)
    p.add_argument("--tolerance", type=float, default=80, help="color distance treated as background")
    p.add_argument("--tile", type=int, default=64, help="pixels per tile")
    a = p.parse_args()
    failed = False

    for sheet in a.sheets:
        meta = json.loads(sheet.with_suffix(".json").read_text())
        print(sheet)
        img = np.array(Image.open(sheet).convert("RGB"), float)
        mask = foreground(img, a.tolerance)
        if erase_grid(mask, meta["rows"], meta["cols"]):
            print("  note: erased grid lines")
        labels, count = ndimage.label(mask, structure=np.ones((3, 3)))
        cell_h, cell_w = img.shape[0] / meta["rows"], img.shape[1] / meta["cols"]

        # Give each blob to the cell holding its center, so multi-part items
        # (a flock of crows) stay together and small drift does not matter.
        cells = {}
        boxes = ndimage.find_objects(labels)
        for n, box in enumerate(boxes, 1):
            h, w = box[0].stop - box[0].start, box[1].stop - box[1].start
            if (labels[box] == n).sum() < 20:
                continue  # speckle
            if h > cell_h * 1.15 or w > cell_w * 1.15:
                print("  warning: a blob spans several cells (items touching or grid lines drawn)")
                failed = True
            cy, cx = (box[0].start + box[0].stop) / 2, (box[1].start + box[1].stop) / 2
            cell = int(cy // cell_h) * meta["cols"] + int(cx // cell_w)
            cells.setdefault(cell, []).append(n)

        index = quantize(img, meta["style"])
        tw, th = (a.tile * v for v in meta["size"])
        a.out.mkdir(parents=True, exist_ok=True)
        for i, thing in enumerate(meta["ids"]):
            if i not in cells:
                print(f"  MISSING: {thing}")
                failed = True
                continue
            own = np.isin(labels, cells[i])
            ys, xs = np.nonzero(own)
            crop = (slice(ys.min(), ys.max() + 1), slice(xs.min(), xs.max() + 1))
            ch, cw = own[crop].shape
            # Fit inside the sprite canvas, keeping the aspect ratio.
            scale = min(tw / cw, th / ch)
            w, h = max(1, round(cw * scale)), max(1, round(ch * scale))
            small = shrink(index[crop], own[crop], w, h, meta["style"])
            canvas = Image.new("RGBA", (tw, th))
            # Centered left to right and resting on the bottom edge.
            canvas.paste(Image.fromarray(small), ((tw - w) // 2, th - h))
            canvas.save(a.out / f"{thing}.png")
        extra = set(cells) - set(range(len(meta["ids"])))
        if extra:
            print(f"  warning: something was drawn in unused cells {sorted(extra)}")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
