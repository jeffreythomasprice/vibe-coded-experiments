# Scans: how the rules and pieces were transcribed

The game's content comes from scans of the original game, kept in `assets/scans/raw/`
(personal use only). Two kinds of scan, two workflows. All tooling is `tools/scan-crop`;
`assets/scans/raw/notes.md` has notes on what each scan contains.

## Pieces (rooms, characters, cards)

`rooms.pdf`, `characters.pdf` and `cards-*.pdf` show one piece per picture, several to a page.
They are transcribed by eye into `assets/scans/ocr/<name>.toml` (the file's header explains the
fields), each entry with a `crop` box on its page.

```bash
cargo run -p scan-crop -- detect assets/scans/raw/rooms.pdf   # boxes found on each page + overlay in build/scans
cargo run -p scan-crop -- crop [rooms ...]                    # cut each entry out to assets/scans/ocr/images/
```

## Rulebooks and booklets

`book-core.pdf` is the core rulebook, scanned on a flatbed one spread at a time. Expect the same
of the other books (*Traitor's Tome*, *Secrets of Survival*); check these assumptions first by
looking at a few pages (`pdftoppm -r 40 -png raw.pdf build/t`):

- PDF page 1 is the front cover and the last page the back cover, each a single piece.
- Every page in between is one book page **plus a strip of the facing page** beyond the fold.
- The page lies flush in the top left corner of the glass; the rest of the glass is white
  (or cool grey in shadow). Every second scan has the book upside down.
- Each PDF page is one embedded JPEG (`pdfimages -list` shows it), 300 dpi.

### Stage 1: clean pages

```bash
cargo run --release -p scan-crop -- book assets/scans/raw/book-core.pdf [--flip N,M] [--skip N,M] [--quality 90]
```

Writes `assets/scans/clean/<name>.pdf` (one upright, cropped page per page, all one size) and,
in `build/scans/<name>/`, `page-NN.png`, `overlay-NN.png` (the raw scan with the crop box) and
`contact.png` (all pages at a glance). `page-NN.png` is numbered by clean page (as `ocr` does),
`overlay-NN.png` by scan.

How it works (`tools/scan-crop/src/book.rs`):

1. **Measure every scan.** *Paper* is anything dark or warm-toned (the glass is white or a cool
   grey, so a plain brightness threshold fails in the shadow beside the book). The bottom edge is
   the last row that is mostly paper. For covers the right edge is found the same way. For other
   pages the right edge is the **fold**, found as the column darker than the columns 12–40 px to
   *both* sides (a dark picture's edge is darker on one side only; text only darkens some rows).
2. **One size for the whole book:** the median of the measurements, so one bad scan cannot make
   its page a different size. Scans that stray more than 24 px are reported: look at their overlay.
3. **Cut** the box from the corner, padding with white if a scan is short.
4. **Turn:** tesseract's orientation detection (`--psm 0`) on the cut page decides whether it is
   upside down. Low confidence (covers) means "leave as is". `--flip` turns the ones it gets wrong (by scan number). Tesseract is often unsure on pages that
   are mostly picture, short or sparse: check every page in `contact.png`, there can be many to flip.
   `--skip` leaves out scans that are repeats (*Secrets of Survival* has pages 28-29 scanned twice).
5. **Write** the PDF with `lopdf` (one JPEG per page, 72/300 pt per pixel).

**Always look at `contact.png`**, then overlays of the covers, a few pages, and any reported ones.
The covers are trimmed to the inner pages' width (a few pixels of cover edge are lost).

### Stage 2: text

```bash
cargo run --release -p scan-crop -- ocr assets/scans/clean/book-core.pdf [--page 3,4]
```

Writes a tesseract draft per page and one `build/scans/<name>/draft.txt`. Tesseract is good at plain
text but gets the order of columns, sidebars and diagrams wrong, so the draft is only a start:
read each `page-NN.png` beside its draft and write `assets/scans/ocr/<name>.md`, by eye. Conventions
(also in the file's header):

- A page marker (an HTML comment `page N`) before each page; the front cover is page 1. Where the
  printed number differs, add it: `page 4 (printed Haunt 1)`.
- Headings follow the book's. Text in reading order: left column, then right; a sidebar where it sits.
- Boxed sidebars and examples are `>` blockquotes. Charts are markdown tables.
- Pictures are `[diagram: ...]` with their labels kept. Symbols are `[icon]`.
- Keep the book's wording, including its typos (add *(sic)* if it would confuse). Keep bold and italics.
- Two things drafts get wrong: words in diagrams picked up as noise, and the order of glossary
  sub-entries across columns.

### Checklist for the next book

1. Rasterise a few pages and check the assumptions above; adjust `book.rs` if the layout differs
   (e.g. a different edge of the glass, or no facing strip).
2. Run `book`, check `contact.png` and the overlays, fix with `--flip` if needed.
3. Commit the clean PDF in `assets/scans/clean/`.
4. Run `ocr`, then transcribe page by page into `assets/scans/ocr/<name>.md`.
5. Add a section to `assets/scans/raw/notes.md`.
