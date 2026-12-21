#!/usr/bin/env python3
"""Build every sprite and texture in data.toml.

  build.py plan              show the calls a run would make
  build.py run               generate whatever is missing, then process everything
  build.py redo ID [ID ...]  generate fresh images for these ids, then process
  build.py process           recut from the raw images (no model calls)

Run with .venv/bin/python. Raw images are never overwritten.
"""
import argparse
import concurrent.futures
import json
import pathlib
import shutil
import subprocess
import sys
import tomllib

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parents[1]
SPRITES = ROOT / "assets" / "sprites"
RAW, TEXTURE_RAW = SPRITES / "raw", SPRITES / "raw" / "textures"

# (cols, rows) grids for each sprite size, largest first. Every cell gets an item.
GRIDS = {
    (1, 1): [(3, 3), (3, 2), (2, 2), (2, 1), (1, 1)],
    (1, 2): [(3, 1), (2, 1), (1, 1)],
    (2, 1): [(2, 3), (2, 2), (1, 2), (1, 1)],
    (2, 2): [(2, 2), (2, 1), (1, 1)],
    (3, 1): [(1, 1)],
}


def split(count, grids):
    """Fewest sheets that hold exactly `count` items, avoiding lone items on ties."""
    best = {0: []}
    for n in range(1, count + 1):
        options = [best[n - c * r] + [(c, r)] for c, r in grids if c * r <= n]
        best[n] = min(options, key=lambda o: (len(o), sum(c * r == 1 for c, r in o)))
    return sorted(best[count], key=lambda g: -g[0] * g[1])


def plan(things):
    """Group things by size, keeping alike placements together on a sheet."""
    sheets = []
    for size in sorted({tuple(t["size"]) for t in things}):
        group = sorted((t for t in things if tuple(t["size"]) == size), key=lambda t: t["placement"])
        for cols, rows in split(len(group), GRIDS[size]):
            take, group = group[:cols * rows], group[cols * rows:]
            sheets.append((size, cols, [t["id"] for t in take]))
    return sheets


def covered():
    """Ids that already have a generated sheet."""
    return {i for f in RAW.glob("*.json") for i in json.loads(f.read_text())["ids"]}


def call(script, *args):
    """Run a generator script, retrying once. Returns an error message or None."""
    for _ in range(2):
        r = subprocess.run([sys.executable, str(HERE / script), *map(str, args)],
                           capture_output=True, text=True)
        if not r.returncode:
            return None
    return r.stderr.strip()[-600:]


def generate(things, textures, jobs, single=False):
    used = [int(f.stem.split("-")[0]) for f in RAW.glob("*.json")]
    work = []
    sheets = [(tuple(t["size"]), 1, [t["id"]]) for t in things] if single else plan(things)
    for n, (size, cols, ids) in enumerate(sheets, max(used, default=0) + 1):
        out = RAW / f"{n:04d}-{size[0]}x{size[1]}"
        work.append((" ".join(ids), "generate.py", [*ids, "--cols", cols, "--out", out]))
    work += [(t["id"], "texture.py", [t["id"], "--raw", TEXTURE_RAW]) for t in textures]
    print(f"{len(work)} model calls")
    failed = []
    with concurrent.futures.ThreadPoolExecutor(jobs) as pool:
        futures = {pool.submit(call, script, *args): label for label, script, args in work}
        for done, f in enumerate(concurrent.futures.as_completed(futures), 1):
            error = f.result()
            print(f"[{done}/{len(work)}] {'FAILED' if error else 'ok'}: {futures[f]}", flush=True)
            if error:
                print(error)
                failed.append(futures[f])
    return failed


def review(folder, name, per_page=36):
    """Write contact sheets of at most per_page sprites, in alphabetical order."""
    for old in (SPRITES / "review").glob(f"{name}-*.png"):
        old.unlink()
    files = sorted(folder.glob("*.png"))
    for page, start in enumerate(range(0, len(files), per_page), 1):
        part = SPRITES / "review" / ".page"
        shutil.rmtree(part, ignore_errors=True)
        part.mkdir(parents=True)
        for f in files[start:start + per_page]:
            shutil.copy(f, part)
        call("review.py", part, "--out", SPRITES / "review" / f"{name}-{page:02d}.png")
        shutil.rmtree(part)


def process(data):
    sheets = sorted(RAW.glob("*.png"))  # numbered, so newer redos win
    if sheets:
        subprocess.run([sys.executable, str(HERE / "slice.py"), *map(str, sheets),
                        "--out", str(SPRITES / "things")])
    ids = [t["id"] for t in data["textures"] if (TEXTURE_RAW / f"{t['id']}.png").exists()]
    if ids:
        subprocess.run([sys.executable, str(HERE / "texture.py"), *ids, "--raw", str(TEXTURE_RAW),
                        "--out", str(SPRITES / "textures")], check=True, stdout=subprocess.DEVNULL)
    review(SPRITES / "things", "things")
    review(SPRITES / "textures" / "previews", "textures", per_page=12)
    for kind, folder in (("things", SPRITES / "things"), ("textures", SPRITES / "textures")):
        missing = [t["id"] for t in data[kind] if not (folder / f"{t['id']}.png").exists()]
        print(f"{kind}: {len(data[kind]) - len(missing)}/{len(data[kind])} built", *missing)


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    p.add_argument("command", choices=["plan", "run", "redo", "process"])
    p.add_argument("ids", nargs="*")
    p.add_argument("--jobs", type=int, default=4, help="model calls at once")
    p.add_argument("--single", action="store_true", help="redo: one image per item")
    a = p.parse_args()
    data = tomllib.loads((ROOT / "data.toml").read_text())
    things, textures = data["things"], data["textures"]

    if a.command == "plan":
        for size, cols, ids in plan([t for t in things if t["id"] not in covered()]):
            print(f"{size[0]}x{size[1]} cols={cols}: {' '.join(ids)}")
        need = [t["id"] for t in textures if not (TEXTURE_RAW / f"{t['id']}.png").exists()]
        print(f"textures: {len(need)}")
        return

    TEXTURE_RAW.mkdir(parents=True, exist_ok=True)
    if a.command == "run":
        generate([t for t in things if t["id"] not in covered()],
                 [t for t in textures if not (TEXTURE_RAW / f"{t['id']}.png").exists()], a.jobs)
    elif a.command == "redo":
        unknown = set(a.ids) - {t["id"] for t in things + textures}
        if unknown or not a.ids:
            sys.exit(f"give known ids; unknown: {sorted(unknown)}")
        redo_textures = [t for t in textures if t["id"] in a.ids]
        for t in redo_textures:  # keep the rejected image
            old = TEXTURE_RAW / f"{t['id']}.png"
            if old.exists():
                n = len(list((TEXTURE_RAW / "rejected").glob(f"{t['id']}-*.png")))
                (TEXTURE_RAW / "rejected").mkdir(exist_ok=True)
                old.rename(TEXTURE_RAW / "rejected" / f"{t['id']}-{n}.png")
        generate([t for t in things if t["id"] in a.ids], redo_textures, a.jobs, a.single)
    process(data)


if __name__ == "__main__":
    main()
