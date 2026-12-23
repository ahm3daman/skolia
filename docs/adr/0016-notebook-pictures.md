# ADR-0016: Boxes dragged into the notebook are stored as pictures with their source

Status: accepted (2026-12-23, the owner's decision at Phase 4 kickoff and the approved F4.7 plan)

## Context
F4.7: "equations dragged in keep a link to their page." The notebook is never written into the
PDF (ADR-0013). Turning an equation into LaTeX is F5.7.

## Decision
A box drawn with the area tool is dragged, or sent, to the notebook. The engine renders its page
at 3x as the file has it (highlights and saved ink included), the box is cropped to a PNG, and the database keeps it (table `clips`,
migration 0011) under the document's key with its notebook page and place, and the source page
and box in PDF user space. It follows the file on renames and saves as notes and ink do
(ADR-0012). Its "p. N" link jumps back to the box.

## Consequences
- The picture does not change if the page does.
- The source is kept, so F5.7 can read the same box again.
- Pictures can be moved and removed, not resized.
