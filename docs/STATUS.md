# Status

- Current phase: 2 — Annotations
- Next task: owner approves the tag `phase-2-done` (review passed: `docs/reviews/phase-2.md`), then `phase-kickoff` for phase 3
- Blocked on: nothing
- Last updated: 2026-12-22

## Recent log (newest first, one line under 200 characters each; older detail in STATUS-history.md)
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

## Open before Phase 3
- A later save that works hides an earlier "not saved" message, so a lost highlight goes unmentioned.
- Another program's sticky note with no appearance and not 20 x 20 pt cannot be edited, moved or removed.
- Crash if the page area is under 32 pt wide or high while text is being selected.
- A text box made on a page turned in the view comes out sideways.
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
