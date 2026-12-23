# Architecture

One Cargo workspace; each crate has one job. Dependencies point downwards only.

```
app        egui window, panes, docking, palette           (depends on all below)
theme      tokens, four layouts x light/dark, fonts
keymap     action ids, default keys, user remaps
notes      SQLite: library, notes, notebook, marks, positions
ink        pen input (Windows pointer), brushes, stroke model, smoothing
annot      annotation model, read/write standard PDF annotations, atomic save
tools      OCR, equation-to-LaTeX, reference preview, search helpers (worker jobs)
engine     Pdfium owner thread: open, render tiles, text boxes, search
```

## Rules
- `engine` is the only crate that touches Pdfium; all calls go over one channel to one thread.
- `annot` depends on `engine` types only through plain data (page index, rects in PDF user space).
  `annot` builds the QuadPoints (and `/AP` bytes where Pdfium cannot, ADR-0005 to ADR-0007, ADR-0009);
  `engine` issues the Pdfium calls to write and save them (ADR-0004), raw ones in `engine/src/ffi/`.
- `tools` reads pages through `engine` (`scan`) and hands back words or LaTeX; writing words is a save like any
  other (`Change::AddText`, `engine/src/text_layer.rs`), so `tools` never touches a file (ADR-0017).
- `notes` never reads PDF bytes; documents are identified by content hash.
- `app` contains no PDF or SQL logic; it sends actions and draws state.
- Long jobs (render, OCR, inference, search) are requests with ids and cancel flags; results return by channel.

## Data
- In the PDF: standard annotations (highlight, underline, strike, text note, free text, ink, square).
- In SQLite (`%APPDATA%/Skolia/skolia.db`): library folders and tags, side notes, notebook pages (vector strokes and typed blocks), raw ink with pressure, marks, bookmarks, reading positions, hotkey and theme settings.
- Document key: SHA-256 of first and last MB plus size; the path is just the last-seen location.

## Threads
UI thread: layout and paint only. Engine thread: Pdfium. Worker pool: OCR, inference, indexing, thumbnails. Ink input is handled on the UI thread's event loop and handed to the stroke model without locks held across frames.

## Phases to crates
Phase 1: engine, app, keymap (minimal table), notes (minimal: reading positions only, for F1.7). Phase 2: annot. Phase 3: ink. Phase 4: notes (library, side notes, notebook, marks). Phase 5: tools. Phase 6: theme.
