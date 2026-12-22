# Phase 2 review

Reviewed on 2026-12-22 against the gate in `docs/phases/phase-2.md`: "Highlights, comments and text
boxes made here open correctly in Acrobat or SumatraPDF, and survive a save/close/reopen."

**Result: passed.** All six done-when lines are met. Four bugs were confirmed, none breaking the
gate, and all four were fixed the same day (see "Fixed after the review"). The owner approved the tag
`phase-2-done`.

Scope: `phase-1-done..HEAD` (20 commits, 72 files). Evidence is from this session, except where a
line says the owner confirmed it by hand.

## Checks run

- `scripts/check.ps1`: exit 0. fmt and clippy clean; 144 tests passed, 0 failed, 0 ignored (annot 41,
  app 62, engine 35, notes 6).
- **Real document:** a copy of the owner's 529-page book (56 MB), in a temp folder.
  - Through the engine: 30 saves of every annotation type on five pages, 211 to 413 ms each (median
    316 ms, release). After reopening, the text of those pages and 108 outline entries were unchanged,
    23 sampled other pages rendered identically, and the `.bak` had matched the original.
  - Through the app (release build): two highlights by key, a comment, a text box (drawn, then
    dragged) and an area highlight. After closing and reopening, all were there, at the same page.
- **Acrobat Reader and Poppler:** both show the app-made page and an engine-made page with all seven
  types. Acrobat lists all 44 annotations of the engine-made book and all 32 of the turned-pages sample.

## Done-when evidence

| Id | Evidence |
|---|---|
| F2.1 | Live on the book: drag, + handle, double-click word. Shift-click: a temporary window test extended the selection and a plain click cleared it; my synthetic Shift-click had no effect in the live app. The owner confirmed selecting by hand. |
| F2.2 | Live: the bar shows colours, Comment, Copy, LaTeX (disabled, Phase 5) and Search. Copy and Search were not pressed live; tests `selected_text_runs_across_pages_and_says_which_are_missing`, `a_search_query_is_one_short_line`. |
| F2.3 | Live: keys 1 and 2, reopened at the same page after six saves. Tests: `roundtrip.rs` (rotated, cropped, encrypted, broken, failed save, backup, file held by another program), `a_new_key_takes_over_the_position_and_rotations`. Renaming a colour: owner by hand only. |
| F2.4 | Live: comment and text box made, box moved. Tests: `roundtrip/notes.rs`, and `text_boxes_are_drawn_and_dragged_and_comments_stay_on_their_words` (edit, resize, delete). The owner confirmed both by hand. |
| F2.5 | Tests: `roundtrip/shapes.rs`, `every_type_goes_on_every_page`. All seven types in Acrobat and Poppler (above). |
| F2.6 | Live: an equation boxed and coloured with key 3. Tests: `roundtrip/area.rs` (scan, turned pages), `an_area_of_a_scan_is_dragged_out_and_coloured`. The owner confirmed the feel. |

The wording of F2.2 to F2.5 changed during the phase; F2.4's change is recorded as the owner's.

## Found in this review

`rust-reviewer` read every changed Rust file, in two passes: no blockers. Confirmed by running them:

1. **A "not saved" message can vanish.** Any later save that works clears it, even one for other words,
   so a highlight that was never written goes unmentioned (`app/src/annotations.rs`, `finished`).
2. **Some sticky notes from other programs cannot be edited, moved or removed.** If a note has no
   appearance and is not 20 x 20 pt, the app says "that annotation is no longer there": drawing the
   page resizes it, and the save compares with the old size (`engine/src/annots.rs`, `listed`).
3. **Crash when the page area is under 32 pt** wide or high while text is being selected
   (`app/src/ui/select.rs`, `edge_step`). Hard to reach by hand.
4. **A text box made on a page turned in the view** is written along the file's own page, so it reads
   sideways on screen.

### Fixed after the review

Each has a test that failed before its fix; `scripts/check.ps1` then passed with 149 tests. These were
not run again by hand in the app.

1. Messages now add up and stay until dismissed, even after a retry that works.
2. The page is drawn before a sticky note is compared.
3. The two clamps no longer panic on an area turned inside out.
4. No text box is made on a turned page: the tool says to turn it back (owner's choice). Upright boxes
   on turned pages are left for later.

By reading only, all minor or rare:

- If both the rename and the reload fail in a save, the document is closed but the message says only
  "not saved" (`engine/src/save.rs`).
- Two copies of the app saving one file share a temp name.
- Annotating one of two identical files takes the other's reading position.
- Opening two files in quick succession can drop a comment being typed.
- Closing drops a highlight still waiting for page text.
- A removed highlight can flash back while zooming.

## Rules

Kept: Pdfium only in `engine`, `unsafe` only in `ffi/` with SAFETY comments, no `unwrap` outside
tests, WAL and transactions, tests on temp copies, no network code, no "My Shelf" in the code. Not kept:

- Hard-coded colours in `ui/overlays.rs` and `ui/sidebar.rs` (theme tokens come in Phase 6).
- Buttons call logic directly and keys are literals, although labels come from `keymap`.
- Eight files are a little over 400 lines, two of them tests (largest `ui/layout.rs`, 469).
- No PNG snapshots; the tests check pixels instead.
- `pdf-engine.md` says annotations are stored in PDF user space, but `annot` takes coordinates as
  displayed and `engine` converts them. The wording needs the owner's decision.

## Open items from STATUS

All still open. Seen again: the sticky note offset (Poppler). By reading: the unreadable page left out
of a highlight, `/RC` copies and replies, search holding up page drawing. No phase plans underline or
strike-out buttons, and `THIRD_PARTY_LICENSES.md` and `cargo-about` are still missing. Not re-tested:
hyphenated search, unbounded hits, a failed open dropping the document, and callout lines (`/CL`).

## Skipped

- SumatraPDF (not installed) and browsers. Editing our annotations in Acrobat was not repeated.
- Password-protected files: the app has no password prompt. Digitally signed files: a save breaks the
  signature (ADR-0005).
- Scrolling speed with annotations on the page was not measured.
