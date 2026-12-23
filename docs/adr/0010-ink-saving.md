# ADR-0010: Ink goes to SQLite on pen-up and into the PDF after a pause

Status: accepted (2026-12-22, part of the approved phase 3 plan)

## Context
Ink must not be lost, must show in other readers, and keeps its raw points and pressure for
re-editing. One save of a 529-page book takes 211-413 ms, too long for every stroke, and each save
changes the content hash that SQLite knows the file by.

## Options considered
- **Write the PDF on every pen-up**: pro, one copy of the truth; con, a 0.2-0.4 s save per stroke.
- **Write the PDF only on close**: pro, fewest saves; con, a crash leaves other readers without it.
- **SQLite at once, PDF after a pause**: pro, nothing lost and few saves; con, two copies to keep
  in step.

## Decision
- Each stroke is a row in `ink` on pen-up, also while a save runs. After 2 s without a change, and on close or opening
  another file, what the file lacks is written: one Ink annotation a stroke (drawn as ADR-0009
  says), named `/NM`. Erased strokes are taken out by name; no other annotation is touched.
- The app keeps painting its own ink and has the engine hide those annotations while rendering a
  page, so ink does not flicker or show twice when a save lands.
- Before the new file is renamed over the old one, its key is noted in `moves`, so a crash before
  the rows are moved is made good at the next open.

## Consequences
- `notes` now depends on `ink` for the stroke types.
- A file another program has changed has a new key: its ink stays visible but cannot be edited,
  and strokes not yet written to it stay in the database only.
- A failed save is reported, and tried again only with the next change, on close or at the next
  open.
- Thumbnails and page tiles share a cache, so a thumbnail standing in for a page can show a marker
  twice until the page's own tile arrives.
- About 2.4 kB of file a stroke; 600 strokes on a small file save in 177 ms.
