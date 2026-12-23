# Phase 4 review

Reviewed on 2026-12-23 against the gate in `docs/phases/phase-4.md`: "Moving or renaming a PDF keeps
its notes; the notebook works as panel, tab and side by side."

**Result: the gate is met; the tag waits on the owner.** Four bugs were reproduced and fixed the same
day (see "Fixed after the review"). One part of F4.7, a second monitor, has never been tried.

Scope: `phase-3-done..77feeba` (91 files). Evidence is from this session, except where a line says the
owner confirmed it by hand: on 23 December they reported F4.5, F4.6 and F4.7 tried and right.

## Checks run

- `scripts/check.ps1`: exit 0, 260 tests passed, none failed or ignored.
- **Real document:** a copy of the owner's 529-page book (54 MB) in a temp folder, driven through the
  whole window without a screen, release build. A side note on page 101, a turned page, a notebook
  stroke, a picture sent to the notebook, and ink on a page, which saves the PDF. The file was then
  renamed and moved to another folder: everything came back, and nothing was asked.
- **Times on the book:** hashing 50 ms; first page 0.55 s; ink in the file 0.74 s after the stroke
  (the pause before a save ran on the test's faster clock); a frame with the notebook open 0.1 ms (median), 0.4 ms (99th percentile), without
  the GPU's share.
- **An older database:** a copy of the owner's own (version 4, 9 files) opened with its files listed.
- **Library:** 500 made-up files with 5,000 notes listed in 65 ms and searched in about 12 ms.

## Done-when evidence

| Id | Evidence |
|---|---|
| F4.1 | The book, above. Tests: `everything_stays_with_a_file_that_is_renamed_or_moved`, `our_save_moves_everything_to_the_new_content`, `identical_copies_share_until_one_is_changed_then_each_keeps_its_own`, `an_older_database_loses_nothing`. |
| F4.2 | Test: `a_note_on_selected_words_jumps_back_to_them_also_turned_and_reopened`. |
| F4.3 | Test: `handwriting_comes_back_with_every_sample_and_never_reaches_the_pdf`. |
| F4.4 | Tests: `a_set_of_formulas_is_typeset_in_the_colour_asked_for`, `formulas_are_painted_among_the_words_and_bad_ones_show_their_source`. |
| F4.5 | Test: `colour_tag_and_page_filter_the_notes_and_each_file_keeps_its_filter`. Owner by hand. |
| F4.6 | Tests: `a_document_is_filed_found_again_and_opened_at_a_note`, `search_finds_titles_file_names_and_notes_ignoring_case`. Owner by hand. |
| F4.7 | Tests: `the_panel_widens_past_half_takes_a_tab_and_splits_evenly`, `a_box_is_dragged_into_the_notebook_keeps_its_link_and_stays`. On the book, the picture's link went from page 1 back to its place on page 101. Own window: owner by hand. **Second monitor: not tried.** |

## Found in this review

`rust-reviewer`, in two parts, named every changed crate file as read: no blockers.

Reproduced here, in a scratch copy:

1. **Ink brought to a changed file is never written into it** (`notes/src/identity.rs`, `answer`). If
   the new version lacks our ink, "Bring them" shows it in Skolia, but Acrobat never will, even after
   later saves. The test only appends to the file, so it cannot see this.
2. **"Bring them" throws away a comment or text box being typed** (`app/src/ui/bring_notes.rs`).
   Ctrl+P and the library check for this; here the check is missing.
3. **Save errors do not show while the notebook tab is in front** (`app/src/ui/viewer.rs`), so
   handwriting the database refuses can go unnoticed until it is lost.
4. **After Ctrl+Tab twice, the brush keys stop working**: egui also moves the keyboard focus.

### Fixed after the review

At the owner's request. Each of the four has a test that failed before its fix; `scripts/check.ps1`
then passed with 265 tests. Not tried by hand in the app.

1. Brought page ink is written into the changed file again (ADR-0012). The reviewer of this fix found
   that a shorter new version would then stop all ink saving; ink for a missing page is now left in the
   database only.
2. "Bring them" waits while something typed is unsaved.
3. The error row also shows over the notebook tab and in the notebook's own window (that last one has
   no test).
4. Ctrl+Tab, with or without Shift, no longer moves the keyboard focus, in either window.

By reading only, all minor:

5. The link assertion in `app/src/app/flow/panes.rs` cannot fail (checked on the book instead).
6. Esc does not put the brush down in the notebook's own window, and no test reaches that window's code.
7. One damaged note, picture or library row hides the whole list; ink already skips such rows.
8. All of a document's pictures are decoded before its first page shows, with no limit on their total.
   Formula pictures have no total limit either.
9. Suspected: a stroke made just as an identical copy opens could go to the copy; an unreachable network
   path stalls the library; the notebook's window may freeze while the main one is minimised.

## Rules and ADRs

Kept: Pdfium only in `engine`, SQL only in `notes`, `unsafe` only in `ffi/`, no `unwrap` or `expect` on
file or user input, applied migrations untouched, no network code in our crates, no new hard-coded
colours in widgets. ADR-0012 to ADR-0016 are accepted. Not kept, or out of date:

- "Bring them", "Leave them", the notes panel's "×" and "Add note", and the "None" colour are not named
  actions in `keymap`.
- Six files are a little over 400 lines (largest `ui/layout.rs`, 497). Still no PNG snapshots.
- `ink-and-pen.md` still waits for the owner's new wording (see phase 3).
- `THIRD_PARTY_LICENSES.md` covers only RaTeX and the KaTeX fonts; needed before a release is shared.

## Skipped

- The app was not driven by hand here, and the pen was not used: the owner's checks stand.
- Acrobat and Poppler: this phase adds nothing to the PDF.
- Memory with many pictures or formulas (finding 8) was not measured.
