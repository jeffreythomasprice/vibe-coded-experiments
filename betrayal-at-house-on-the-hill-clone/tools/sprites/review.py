#!/usr/bin/env python3
"""Make a labelled, enlarged contact sheet of every sprite in a folder."""
import argparse
import pathlib

from PIL import Image, ImageDraw


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder", type=pathlib.Path)
    p.add_argument("--out", type=pathlib.Path, required=True)
    p.add_argument("--zoom", type=int, default=2)
    p.add_argument("--cols", type=int, default=6)
    a = p.parse_args()

    files = sorted(a.folder.glob("*.png"))
    images = [Image.open(f).convert("RGBA") for f in files]
    images = [i.resize((i.width * a.zoom, i.height * a.zoom), Image.NEAREST) for i in images]
    cw = max(max(i.width for i in images), 140) + 16
    ch = max(i.height for i in images) + 28
    rows = -(-len(files) // a.cols)
    sheet = Image.new("RGBA", (cw * a.cols, ch * rows), (96, 88, 80, 255))
    draw = ImageDraw.Draw(sheet)
    for n, (f, im) in enumerate(zip(files, images)):
        x, y = n % a.cols * cw, n // a.cols * ch
        sheet.alpha_composite(im, (x + (cw - im.width) // 2, y + ch - 24 - im.height))
        draw.text((x + 8, y + ch - 18), f.stem, fill="white", font_size=13)
    a.out.parent.mkdir(parents=True, exist_ok=True)
    sheet.save(a.out)
    print(a.out)


if __name__ == "__main__":
    main()
