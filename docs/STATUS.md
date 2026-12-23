# Status

- Current phase: 3 — Pen (reviewed, gate passed: `docs/reviews/phase-3.md`)
- Next task: kick off Phase 4 with `phase-kickoff` (`docs/phases/phase-4.md`), once the owner agrees to the tag `phase-3-done`
- Blocked on: nothing
- Last updated: 2026-12-23

## Recent log (newest first, one line under 200 characters each; older detail in STATUS-history.md)
- 2026-12-23: Phase 3 review: gate passed on a real 529-page book in Acrobat and Poppler; five minor bugs found, none fixed yet. The owner's pen checks stand.
- 2026-12-23: Owner confirmed handwriting saved by F3.3 looks right in Acrobat.
- 2026-12-23: F3.3 done: ink saved as PDF Ink and raw strokes in SQLite (ADR-0010); Poppler checked, owner's Acrobat check of handwriting still to do.
- 2026-12-22: F3.2 done: pen draws, mouse selects, a pen button set to X erases while held. Owner confirmed it with the pen.
- 2026-12-22: F3.1 brushes done, ink in memory only (ADR-0011). Owner confirmed lag, pressure feel and marker look in the release build.
- 2026-12-22: Pen button test: no barrel flag, so F3.2 cannot read it; pen recording saved in `crates/ink/tests/data/` for replay.
- 2026-12-22: Owner accepted ADR-0009; thinning pen samples (0.1 pt limit) cuts ink size about 60% on a made-up stroke, for F3.3.
- 2026-12-22: Pressure ink and a marker that keeps text black proven in Acrobat and Poppler (ADR-0009, proposed); corpus has another program's ink.
- 2026-12-22: Phase 3 kicked off: plan approved, code graph and git hooks set up, oversized files split before features.
- 2026-12-22: Fixed the four review bugs: vanishing "not saved", uneditable sticky notes, tiny-window crash; no new text box on a turned page.
- 2026-12-22: Phase 2 review: gate passed on a real 529-page book in Acrobat and Poppler; four bugs found, none blocking. Owner confirmed text boxes, selecting and colours by hand.
- 2026-12-22: F2.6 done: area highlight (button, drag, colour), saved as a Highlight (ADR-0008); all phase 2 features built. Owner confirmed the feel by hand.
- 2026-12-22: F2.5 done: underline, strike, square and ink can be written (no buttons yet); all seven types checked in Acrobat and Poppler (ADR-0007).
- 2026-12-22: Owner confirmed comments on text work; added a small icon to tell them from plain highlights, then made it see-through.
- 2026-12-22: Comments now sit on the selected text (faint tint, box beside it), not a movable icon; F2.4 criterion changed. Look not yet checked by hand.
- 2026-12-22: Text boxes: drag to draw one, drag a corner to resize both ways, see-through preview. Feel not yet checked by hand.
- 2026-12-22: F2.4 sticky comments and text boxes: place, edit, drag, remove; text boxes are Arial outlines (ADR-0006). Drag feel and Acrobat not yet checked.
- 2026-12-22: Right-click a highlight to remove it (any reader's), saved the same safe way; no undo, no Delete key.
- 2026-12-22: F2.3 highlights: keys 1-9 and named swatches, saved into the PDF at once (ADR-0005); position follows the new key. No removing a highlight yet.
- 2026-12-22: Dragging a selection at or past an edge of the view now scrolls the page.
- 2026-12-22: Fixed page flicker while resizing the sidebar, and the selection bar blinking while scrolling.
- 2026-12-22: Selection fixed on web-printed PDFs: formulas stored after the text are read in place.
- 2026-12-22: F2.2 selection bar: copy and search work; colours, comment, LaTeX disabled (owner agreed). Math italics fixed.
- 2026-12-22: F2.1 text selection (drag, + handle, Shift-click, double-click word); engine returns page characters.
- 2026-12-22: Phase 2 kicked off: plan approved, ADR-0004 (engine owns Pdfium calls), tests/corpus built, oversized files split before features.
- 2026-12-22: Scrolling made smooth (direct touchpad input, display GPU); phase 1 passed. Model: Sonnet only.
- 2026-12-21: Workflow updated from Phase 0/1 lessons (docs/WORKFLOW.md); check.ps1 now really fails on errors and runs all tests.
- 2026-12-21: Phase 1 review written; all nine features met; checked against a 529-page book.
- 2026-12-21: Pinch zoom added and zoom/resize flicker fixed (owner confirmed).
- 2026-12-21: F1.9 rotate a page, F1.8 page modes, F1.7 reopen position and Ctrl+P, F1.6 history, F1.5 outline and thumbnails.
- 2026-12-20: F1.4 search, F1.3 zoom.
- 2026-12-19: F1.2 rendering and cache, F1.1 workspace; phase 0 done (ADR-0002 pen, ADR-0003 Pdfium annotations).

## Open before Phase 4
- A stroke still under the pen when another file appears is lost; four more minor ink bugs in `docs/reviews/phase-3.md`.
- Two identical files share their ink; drawing in one takes it from the other. F4.1's notes would do the same.
- `ink-and-pen.md` still asks for Windows pointer messages, the barrel flag and tilt; the owner decides the new wording.
- On a touchscreen a finger counts as the pen and draws (this laptop has none; `crates/app/src/pen.rs`).
- A right-click menu whose page is scrolled out of view stays open unseen; one pen stroke near it can be lost or select text.
- A save that draws a page (e.g. a new highlight) gives another program's ink that has no appearance one of Pdfium's (`docs/spikes/s3-ink-appearance.md`).
- No new text box on a page turned in the view; upright ones need the file to remember each box's direction.
- Minor findings and rule gaps from the phase 2 review: `docs/reviews/phase-2.md`.
- Search does not match a word hyphenated across two lines (Pdfium's find).
- A selected page whose text cannot be read is left out of a highlight without a word.
- Removing a highlight leaves Acrobat's formatted copy of its note (`/RC`) and replies in the file; needs our own FFI.
- `THIRD_PARTY_LICENSES.md` is missing; `cargo-about` is not installed.
- Sticky note icons sit 20 pt off in Acrobat and Poppler on turned pages (the app no longer makes them).
- No phase plans a button for underline or strike-out; their lines do not follow sideways text.
- Editing a comment made in Acrobat leaves its formatted copy (`/RC`), which Acrobat may still show.
- Moving another program's callout text box leaves its pointer line (`/CL`) where it was.
- Review follow-ups: search delays page drawing, unbounded hits, a failed open drops the current document.
