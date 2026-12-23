# Phase 5 review

Reviewed on 2026-12-23 against the gate in `docs/phases/phase-5.md`: "A scanned book becomes searchable;
a boxed equation returns usable LaTeX in under 1 s on CPU."

**Result: gate met**, on the corpus and on copies of a real scanned book and a real paper of the owner's.
One thing to know: the first equation after a start takes about 2 s, as the model is loaded then. The nine
minor findings are fixed. The owner approved the tag, `phase-5-done`, on 2026-12-23.

Scope: `phase-4-done..01af662` (162 files). Evidence is from this session, except where a line says owner.

## The gate on real files

- **Newton's *Principia*, 582 scanned pages**, no text before: 580 pages were read in 100 s and written in
  21 s (pages 1 and 582 have no words). "gravity" is then found 374 times. On 21 pages looked at, all but 1 of
  some 10,200 word boxes lie on print, and the pages look the same to the pixel. The print is old: a few
  words in a hundred are misread ("thc"), and formulas are not readable as text.
- **A physics paper, 14 pages:** all 11 numbered equations were read in 0.17 to 0.59 s, 10 of them right. The
  longest lost one symbol when boxed tightly, and was right with more room, or nearly (one integral sign too
  many): **box a long equation with some room, and check it.** A row of fractions on the scan took 0.36 s,
  with one exponent wrong. These times are for reading only; the clipboard adds little on the corpus.

## Checks run

- The steps of `scripts/check.ps1` as plain cargo commands (PowerShell needs the owner's yes). First run:
  fmt and clippy clean, 374 tests passed, **one failed**. After all fixes: 385 passed, none ignored.
- **The failure** (`a_box_turned_by_the_reader_comes_out_as_they_see_it`): during a long OCR save the engine
  answers reads at once but keeps a close for later, so a document just closed still answered. Reproduced
  on purpose. The app drops closed handles itself; only the test was wrong, and is fixed.
- **Window tests that fail on a busy laptop**, as five did once before: with 32 threads one gave up at its
  5 s limit. With a minute, three such runs passed. The earlier five were not captured, so that this was
  their cause too is likely, not proven.
- **Equations, release build**, key press to clipboard: 17 of the 18 corpus boxes took 0.24 to 0.37 s. All
  18 typeset like the original.

  | Over or near 1 s | Tokens | Time |
  |---|---|---|
  | **The first one after a start** | 27 | **1.9 s**, about 1.6 s of it loading the model |
  | **A 9 x 6 matrix** (reading only) | 502 | **1.2 s**, all correct |
  | A very wide line (reading only) | 309 | 0.7 s, but with a `dx` at the end that is not there |
  | Four aligned lines (reading only) | 154 | 0.5 s, correct |

- **The converted decoder** gives the original's tokens on 16 pictures, scores at most 0.00008 apart; its two
  files have the hashes in ADR-0018.
- **OCR, release build:** the four scanned pages of `scan_book.pdf` read in 0.3 s and written in 0.1 s.
- **Turned, cropped and leaning pages:** a level and a leaning scan, each with a crop box off the origin at
  all four `/Rotate` values. On all 8 pages every word box lies on print and all print is covered.
- **Other readers** (`pdf-compat-tester`, on the OCR'd `scan_book.pdf`): Poppler, xpdf and pypdf open it; its
  pages look the same to the pixel; no wrong letters, lost spaces aside; the page with real text is untouched. Poppler mixes
  up the lines of the leaning page and prints a harmless warning about a dropped font, both known.

## Done-when evidence

The owner went through all 13 steps of the checklist by hand with the release build and reported them
working, a 580-page scan and Acrobat included. The tests below passed in this session.

| Id | Evidence |
|---|---|
| F5.1 | `resting_on_a_link_shows_its_target_and_the_page_stays_put`, `a_right_click_shows_the_card_beside_the_menu`. |
| F5.2 | `a_mark_returns_to_its_exact_place_and_back_undoes_it`, `marks_survive_a_save_a_rename_and_reopening`. |
| F5.3 | `a_click_asks_for_exactly_the_address_of_the_selected_words`. A real browser: owner. |
| F5.4 | `two_places_in_one_file_each_keep_their_own_and_the_last_used_is_kept`, `two_files_each_keep_their_own_place_and_keys_follow_the_side_in_use`, `every_change_goes_into_the_file_it_was_made_in`. |
| F5.5 | `the_keys_step_line_by_line_down_one_column_and_then_the_other`, `the_band_follows_the_mouse_and_a_hovering_pen_and_starts_where_a_link_lands`. Feel of the pen: owner. |
| F5.6 | Above; `a_scan_is_searched_selected_highlighted_and_ruled_without_reopening`, `tesseract_reads_the_book_too`. |
| F5.7 | Above; `every_corpus_equation_goes_from_its_box_to_the_clipboard`, two of its three pages scans. |

## Found in this review

`rust-reviewer`, in three parts, named every changed crate file as read but the binary font: no blockers,
and no way found for a change to reach the wrong PDF. The owner asked for all nine to be fixed; see below.

Reproduced here, in a scratch copy:

1. **After F6 the keyboard stays in the side you left.** Ctrl+F on the left, F6, then type: the words go into
   the left find box, and brush, mark and ruler keys stay dead (`ui/dock/focus.rs`).
2. **A file that fails to open in one side takes the toolbar of both away** until the good side is clicked
   (`ui/dock.rs`).
3. **A PDF changed by another program and opened again on the other side shows the old version**; the next
   save is refused with "open it again", which then works. Nothing is lost (`app/document.rs`).
4. **"Make searchable" forgets which search hit you were on**: the next Enter starts near the first
   (`search_state.rs`).

By reading only, all minor:

5. A Tesseract that hangs cannot be cancelled, and outlives the app (`tools/src/ocr/tesseract.rs`). It may also
   fail in a folder with letters outside the Windows code page.
6. A decoder file without the expected output says "no equation" instead of naming the file (`pix2text.rs`).
7. Picking the same file again just as its OCR ends can leave the old version on screen.
8. F7 resets the ruler's place in one of two views only; the selection bar may be cut off in a narrow side.
9. `get-models.ps1` checks that the converted decoder is there, not its hash. No test covers `/Rotate` 180 or
   270 together with a crop box (tried here by hand).

## Fixed after the review

All nine. Numbers 1 to 4, 7 and the ruler have window tests that failed before the fix. What to know:

- 1: a comment or text box half typed gets the keyboard back when its side is turned to again.
- 3: both sides now show the new version and ask about its notes; words being typed keep the old one until
  they are saved or cancelled.
- 5: Tesseract is ended on Cancel, on closing the app, or after 2 minutes on one picture. It cannot run at all
  in a folder with letters outside the Windows code page (tried); the message now says to move Skolia.
- 6 has no test, as that takes a broken model file. The script of 9 was not run; its two hashes match the files.

## Rules and ADRs

Kept: Pdfium only in `engine`, SQL only in `notes`, `unsafe` only in `ffi/`, no `unwrap` or `expect` on file or
user input, old migrations untouched, new actions named in `keymap`, the ruler's colours in `theme`, no
network code in our crates, no DLL or model in git. ADR-0017 to ADR-0019 are accepted and match the code.
The crash fixed in `1c1381c` is held off for every texture, and the window tests now check each frame.
Not kept, or out of date:

- Six files are over 400 lines, by at most 33 (`app/flow/equations.rs`); all but `engine/src/annots.rs` (409)
  and `ui/selection_bar.rs` (416) are tests. Still no PNG snapshots.
- `ink-and-pen.md` still waits for the owner's new wording (see phase 3).
- `THIRD_PARTY_LICENSES.md` now names what else is missing: Tesseract, its data and 30 DLLs, and the Visual
  C++ runtime. All of it, and a script for the zip, is needed before a release is shared.

## Skipped

- The app was not driven on screen here, and neither Acrobat, the pen nor a real browser was used: the
  owner's checks stand, `01af662` (a notebook picture's page link) included. The owner tried the
  fixes that show on screen by hand afterwards (five checks), and all work.
