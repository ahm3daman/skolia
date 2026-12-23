# Phase 3 review

Reviewed on 2026-12-23 against the gate in `docs/phases/phase-3.md`: "Strokes follow pressure with no
visible lag, the barrel button erases, and ink shows in other readers."

**Result: passed.** All three done-when lines are met. Five minor bugs were found by reading, none
breaking the gate; four were fixed the same day (see "Fixed after the review"). The tag `phase-3-done`
waits for the owner.

Scope: `phase-2-done..HEAD` (76 files). Evidence is from this session, except where a line says the
owner confirmed it by hand: they chose to let their pen checks of 22 and 23 December stand.

## Checks run

- `scripts/check.ps1`: failed at first, then exit 0 with 203 tests passed. The failure was in the tests:
  two timing tests hold the one shared engine for about 7 s, and a search test gave up after 5 s (3 of 6
  runs). Those waits are now 60 s. The app is unchanged.
- **Real document:** a copy of the owner's 529-page book, in a temp folder.
  - Through the crates: the HS64 recording (40 strokes, 17,117 samples) and a marker line on five pages,
    379 to 543 ms a save. Reopened: all 205 strokes back from SQLite equal in every sample, pressure, time
    and brush; 23 sampled other pages identical in pixels and text.
  - Through the app (release build, by mouse): that ink reopened at the same page; two marker lines, a pen
    line and an eraser sweep. After closing, the file and the database held the same strokes.
- **Acrobat and Poppler:** both show the app's page alike: line widths follow the recorded pressure, text
  under the marker stays black, the erased strokes are gone.
- **Opening a heavily written book** (not timed before): shaping all strokes on the UI thread takes 8 ms
  for 3,070 strokes, 38 ms for 15,350 and 145 ms for 61,400 (200 full pages). The last also needs about
  230 MB for its triangles, by calculation.

## Done-when evidence

| Id | Evidence |
|---|---|
| F3.1 | Live: type, colour, size and opacity set in the panel; the marker let the text through. Replay in release: a sample costs 13 µs (median) and 0.26 ms at worst, the line ends at the pen and strays at most 0.43 pt. Lag on screen, pressure feel: owner by hand. |
| F3.2 | Tests: `the_pen_draws_without_a_brush_and_never_selects`, `the_pens_button_erases_until_it_is_let_go`, `the_button_is_let_go_when_the_window_loses_the_keys_and_typing_never_takes_it`. With the real pen: owner by hand. The "barrel button" is a pen button set to X, as the plan records. |
| F3.3 | The book, Acrobat and Poppler, above. Tests: `ink_lands_where_it_was_drawn_on_turned_cropped_and_scanned_pages`, `another_programs_ink_is_left_as_it_was`, `ink_drawn_just_before_a_crash_is_back_and_then_written`, `ink_follows_its_file_even_if_the_database_is_not_told_of_the_new_key`. |

## Found in this review

`rust-reviewer` read all 52 changed crate files it was given: no blockers. All minor, by reading only; I
checked the first in the code myself.

1. **A stroke still under the pen when another file appears is lost** (`app/src/app/document.rs`,
   `show_document`). Strokes finished while that file opens are kept in the database, but reach the old
   PDF only when it is next opened; ADR-0010 says opening another file writes them.
2. **Ink can be lost without a word** if the file's key could not be read at open
   (`app/src/app/ink_saving.rs`): it stays on screen but is neither kept nor saved. Rare.
3. **Two identical files share their ink rows.** Drawing in one moves the rows to its new key, and the
   other's ink can no longer be edited (`notes/src/lib.rs`, `rekey`).
4. **A damaged database can hang the app or hide a document's ink**: a huge coordinate is not refused, and
   one bad row fails the whole document (`notes/src/ink.rs`).
5. A second save started during the first replaces its record in memory (`ink_state/saving.rs`). No harm
   found on the paths traced.

### Fixed after the review

At the owner's request. Each has a test that failed before its fix; `scripts/check.ps1` then passed
with 207 tests. Not run again by hand in the app.

1. No ink is drawn or erased while another file is opening, so none can miss the old PDF.
2. The app now says the drawing is not saved.
4. A stroke with damaged values, or a sample off any page, is left out alone.
5. Saves under way are kept in order, each settled by its own reply.

Not fixed: 3. Telling identical copies apart changes how documents are identified, which F4.1 builds on.

## Rules and ADRs

Kept: Pdfium only in `engine`, `unsafe` only in `ffi/` with SAFETY comments, no `unwrap` outside tests,
numbered migration, tests on temp copies, no network code. ADR-0009 and ADR-0011 match the code; ADR-0010
does but for finding 1. Not kept, or out of date:

- `ink-and-pen.md` asks for Windows pointer messages, the barrel flag and tilt. The app uses egui's touch
  events and the key X, and keeps no tilt, as the plan decided. The wording needs the owner's decision.
- Sample times are the frame's, not the pen's (marked in the code).
- Raw ink is stored as displayed, not in PDF user space: the same open question as in phase 2.
- The brush keys and X are written twice, in `keymap` and as literals (`brush_panel.rs`, `pen.rs`).
- Seven files are a little over 400 lines (largest `ui/layout.rs`, 469). Still no PNG snapshots.

## Skipped

- Pen-to-screen time was not measured, and the pen was not used in this session (owner's checks stand).
- SumatraPDF and browsers. Moving or recolouring our ink in Acrobat, which may redraw it with one width.
- Notion sync: read-only unless the owner asks. `THIRD_PARTY_LICENSES.md` is still missing.
