# ADR-0014: Maths in notes is typeset by RaTeX into pictures

Status: accepted (2026-12-23, spike S5 and the approved Phase 4 plan)

## Context
F4.4: `$...$` shows as maths inside typed notes, offline, and the source stays editable. Note
bodies are whatever the reader typed, and egui lays out only text.

## Options considered
- **KaTeX or MathJax in a web view**: complete; con, a browser engine inside a small native app.
- **A LaTeX installation**: con, not there on most machines, and slow.
- **RaTeX** (pure Rust, MIT, KaTeX's fonts built in): con, version 0.1.

## Decision
RaTeX, the `ratex-*` crates pinned at `=0.1.16` (findings in `docs/spikes/s5-latex.md`), used
only by `app/maths.rs`. A worker thread typesets each formula to a transparent PNG in the text
colour at the screen's pixel size; a change of zoom or theme makes new ones. `ui/note_body.rs`
holds each picture's place in the text with no-break spaces and paints it on the words' baseline.

A `$` opens maths only if no space follows it, and the closing one has no space before and no
digit after, on the same line (Pandoc's rule), so prices stay words. `\$` is a dollar; `$$` is
left as typed. A formula over 2000 bytes, or a picture over 2048 pixels, is refused; a bad one
shows its source and the reason.

## Consequences
- The program carries KaTeX's fonts (OFL, `THIRD_PARTY_LICENSES.md`) and grows by a few MB.
- A newer RaTeX is taken on purpose: change the pins and run the tests.
- Display maths and the notebook's typed blocks are not covered.
