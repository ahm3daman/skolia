# ADR-0013: Notebook strokes are ink rows on pages numbered from 2^31

Status: accepted (2026-12-23, the F4.3 plan approved by the owner)

## Context
The notebook needs the same brushes and eraser as page ink, strokes stored per PDF and following
the file as ADR-0012 sets out, and none of them may be written into the PDF.

## Options considered
- **A second table and a second ink state**: separate by construction; con, carry, copy, loading
  and brush handling all written twice.
- **The same `ink` table and state, with notebook page `n` as page `2^31 + n`**: everything that
  handles ink handles the notebook; con, each place that writes to the PDF must leave these out.

## Decision
The second. `ink::NOTEBOOK` is the first notebook page. Ink on these pages is never part of a save
batch, is not in the names hidden from page renders, and is deleted outright when erased. A
notebook page is A5 (420 x 595 points) and its strokes are in its own points. The paper style is
one per document, in the `notebook` table (migration 0008). `notes::Store::carry` copies or moves
both, and keeps a copy's notebook although no file ever holds it.

## Consequences
- A Skolia build from before F4.3, run on the same database, would try to save notebook strokes
  to a page the PDF does not have, and report that ink was not saved.
- A document with over 2^31 pages would collide with the notebook; no PDF has that.
