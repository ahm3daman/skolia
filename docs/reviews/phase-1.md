# Phase 1 review

Reviewed on 2026-12-21 against the gate in `docs/phases/phase-1.md`: "A 500-page paper opens in
under 1 s, scrolls smoothly at 60 fps on your laptop, and reopens where you left it."

Scope: `phase-0-done..HEAD`, eleven feature commits (F1.1 to F1.9, plus pinch zoom and a flicker
fix) and one fix made during this review. All evidence below was produced in this session.

## Checks run

- `cargo fmt --all --check`: clean.
- `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- `cargo test --workspace -- --include-ignored`: 48 passed, 0 failed (app 26, engine 18, notes 4).
  This includes every Pdfium-dependent test, with `vendor/pdfium/bin/pdfium.dll` present.
- `scripts/check.ps1`: exit 0.

## rust-reviewer pass

Two passes over `git diff phase-0-done..HEAD -- crates`. The first covered engine, geometry, app,
library, notes, main and the viewer. The second covered the files the first skipped: sidebar,
quick open, history, dark and cache. **No blockers.** There were no panics on file or input paths,
no `unwrap`/`expect` outside tests, no UI-thread blocking, no Pdfium use outside `engine`, and no
network.

**Fixed during this review:**
- **WAL mode was off.** `.claude/rules/storage.md` requires it. Confirmed on the real database
  (`journal_mode` read `delete`). Fixed in `1c563f9`, with a test that asserts `wal`.

**Checked and rejected:**
- **"The tile cache can thrash at high zoom"** (evicting visible tiles, then re-requesting them).
  This misses `MAX_RENDER_WIDTH_PX = 4096`. A capped Letter page is about 87 MB, and the visible
  range plus one screen ahead is two or three pages, so it stays under the 512 MB cap.
- **"A Ctrl+P switch waits for a running search."** The reviewer withdrew this itself: quick open
  cancels the search before opening.

**Listed as follow-ups, not fixed:** see the last section.

## Done-when evidence, feature by feature

| Id | Done when | Evidence |
|---|---|---|
| F1.1 | Workspace with the ARCHITECTURE.md crates; `cargo run -p app -- file.pdf` opens a window; check script passes | `scripts/check.ps1` exit 0. The window opened with a file many times this session (debug and release). |
| F1.2 | Only visible pages render; tiles cached; 500-page PDF scrolls at 60 fps; memory bounded | Tests `evicts_the_least_recently_used_page_once_over_the_cap` and `a_stand_in_is_the_same_page_at_the_closest_width`. **Scroll** (owner's trackpad on a 500-page text PDF, release build, frames logged in the app): 1,028 scrolling frames. App work per frame was 0.9 ms median and 8.1 ms max. Gaps between frames were p95 21 ms. All 15 gaps over 33 ms fell at the start of a new gesture, none mid-scroll. The owner reported it looked smooth. **Memory** (release, 500 pages, maximized at 221%): private memory was 404 MB at rest, 1,062 MB after about 70 pages, and 950 MB after about 70 more. It plateaued rather than grew. The 512 MB cap covers only the tile cache, so the whole process runs at about 1 GB. |
| F1.3 | Ctrl +/-, Ctrl 0, fit width, fit page; zoom keeps the point under the cursor | Live this review: Ctrl+0 went to 133% (actual size), Ctrl+- to 107%, Fit page to 59%, Fit width to 221% maximized. Pinch zoom around the pointer was confirmed by the owner on the trackpad. Tests `anchor_round_trips_through_a_zoom_change` and `anchored_offset_keeps_the_anchor_point_under_a_fixed_cursor`. |
| F1.4 | Ctrl F finds all hits with highlights and next/prev, off the UI thread | Tests `search_finds_text_and_reports_its_page_and_rect`, `go_next_wraps_around_to_the_first_hit`, `go_previous_wraps_around_to_the_last_hit`, and `search_hit_rect_on_a_rotated_page_is_where_the_text_is_displayed`. Live: 4 hits across 2 pages with wraparound (the F1.4 check), and again during the F1.6 check (3 hits, highlighted). |
| F1.5 | Bookmarks tree and thumbnails; clicking jumps; current section highlighted | Tests `outline_reports_titles_pages_and_nesting`, `a_document_with_no_bookmarks_reports_an_empty_outline`, and `a_cyclic_bookmark_graph_does_not_hang_or_overflow`. Live: an outline leaf, a `/GoTo`-action bookmark and a thumbnail each jumped correctly, and the highlight followed the shown page. |
| F1.6 | Every jump recorded; Alt Left/Right; floating "Back to page N" after a link jump | Tests `back_then_forward_returns_to_where_it_was`, `a_new_jump_drops_the_forward_stack`, `a_jump_that_does_not_move_is_not_recorded`, and `a_rendered_page_reports_its_internal_links_once_each`. Live: a link jump showed the button, and the button, Alt+Right and Alt+Left all worked. A thumbnail jump showed no button. A typed search added one history entry. |
| F1.7 | Files reopen at last page and zoom; Ctrl P fuzzy-finds previously opened files | Tests `a_position_survives_reopening_the_database`, `a_save_queued_just_before_exit_is_written`, `zoom_survives_being_stored`, and the quick-open matching tests. Live: reopened at page four and 94% through Ctrl+P. This review: the 500-page file reopened at the saved page (page index 33 in `positions`), and maximizing kept it in place. |
| F1.8 | Modes switch live without stalls; images keep sensible colours in dark | Tests `a_dark_render_flips_the_page_but_not_its_pictures` (including rotated and cropped pages) and `a_full_page_scan_is_darkened_and_keeps_its_hue`. The dark pass costs about 80 ms extra on a 4096x4096 tile (release). Live: all four modes and the thumbnails switched, and a picture kept its colours in Dark. |
| F1.9 | Rotate one page in the view, others untouched, remembered per document | Tests `a_bitmap_turns_clockwise`, `a_rect_turns_with_its_page`, `turning_one_page_leaves_the_others_as_they_were`, `a_restored_page_is_centred_when_a_turned_page_widens_the_content`, `page_rotations_are_kept_per_document_and_zero_forgets`, and `a_link_on_a_cropped_rotated_page_is_where_it_is_displayed`. Live: rotated a page, and the rotation survived a restart. The link on the turned page still worked. |

### Gate

- **Opens in under 1 s:** 14 ms for open plus first render on a synthetic 500-page file
  (`opens_and_renders_the_first_page_of_a_500_page_document_under_a_second`, release). 85 to 90 ms
  on a 2.4 MB, 500-page text PDF (three runs, temporary test, since removed). **Not yet measured on
  a real paper.**
- **Scrolls smoothly at 60 fps:** see F1.2. The figures were measured inside the app, not on the
  display, on a synthetic text PDF, together with the owner's visual check. The display is 144 Hz.
  The app is not capped at 60.
- **Reopens where you left it:** see F1.7.

### Real-book check (added after the review)

The owner's copy of a 529-page general relativity book (56 MB, 26 outline entries), timed on a
copy in release builds: open 405 ms, open plus first page 579 ms (one run; the file may have been
in the OS cache). Sampling 67 pages at 1600 px: median 32 ms and p95 35 ms per page (dark: 49 and
52 ms), with page 1 the slowest at 162 ms. A search for "metric" found 1,089 hits in 852 ms. No
links were found in the first 30 pages, so link jumps were not tried on it. **The owner's scroll
of this book is still to be recorded.**

## What was skipped, and why

- **Before the real-book check above,** every gate figure came from generated PDFs.
- **`tests/corpus/` does not exist.** The phase notes asked for a long paper, a scanned book,
  rotated pages, an encrypted file and a broken xref early on. Graceful failure on broken or
  encrypted PDFs was checked by reading the code (both reviewer passes), not by running such
  files. Rotated and cropped pages are covered by hand-built fixtures.
- **Display-side frame timing.** There is no on-screen frame counter, so the smoothness figure is
  measured inside the app.
- **`THIRD_PARTY_LICENSES.md`** is missing, and `cargo-about` is not installed. CLAUDE.md requires
  the file in release zips. No release has shipped yet.

## Changes beyond the phase plan

- **Pinch and Ctrl+wheel zoom around the pointer** (`967099b`), at the owner's request. It also
  fixed the zoom anchor, which was off by the toolbar's height.
- **No blank flash while zooming or resizing** (`21d92ee`): a cached tile at another width is
  stretched into place until the sharp one renders.
- **WAL mode** (`1c563f9`), found in this review.

## Follow-ups (not gate failures)

1. **A search holds up page rendering.** A whole-document search of the 500-page file took about
   620 ms, and a render queued behind it waited the same 620 ms. The UI stays responsive, so F1.4's
   "off the UI thread" holds, and plain scrolling is unaffected. But pages scrolled to during a
   search stay blurry or blank until it ends. Fix: search in batches and serve queued renders
   between them.
2. **Search results are unbounded.** The query "e" gave 184,500 hits on 500 pages. Cap them at
   about 10,000 and show "10,000+".
3. **A failed open replaces the document being read.** Picking a corrupt or locked file in Ctrl+P
   closes the good one. Keep the current document and show the error instead. Also replace the raw
   `IoError(...)` text with a plain message (seen by the owner).
4. **Closing the find bar mid-search** leaves partial hits that look complete when it reopens.
5. **Position saves** go out on every changed frame while scrolling. They are cheap with WAL, but
   should be debounced to about 500 ms.
6. **`page_links` is quadratic** in links per page and runs on every tile render. Cap it, or cache
   per page.
7. **Dark mode** allocates a full-size mask per render, and walks every page object.
8. Small items: `ui/viewer.rs` is about 700 lines (guideline ~400); the history stack is unbounded;
   `recent()` has no `LIMIT`; and the page mode is not remembered between runs.

## Result

**Passed (2026-12-22).** All nine done-when lines are met with evidence, and the gate is met on the
owner's 529-page book.

The owner's first scroll of that book was not good enough (less smooth than a browser), although
the in-app pause figures above had looked fine. Two causes were addressed: touchpad movement was
eased in as if from a mouse wheel, and drawing on the discrete GPU made frames arrive in bursts.
With both changed, 95% of frames during a scroll came 5 to 9 ms apart (144 Hz screen), against 15%
before, and the owner reported it "much better". The two changes were not measured separately.
