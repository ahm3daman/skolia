# Phase 0 review

Reviewed against the gate in `docs/phases/phase-0.md`: "Both spikes have a written finding in
docs/spikes/ and a go / change-plan/stop decision recorded as an ADR."

## Checks run

No root `Cargo.toml`/workspace exists yet (Phase 1 creates it), so checks ran per spike crate
instead of `cargo ... --workspace`.

- **S1 (`spikes/s1-pen-pressure`)**: `cargo fmt --check` passed. `cargo clippy --all-targets -- -D
  warnings` initially **failed** on two lints (an `f32`→`f32` no-op cast, a nested `if` that
  should have been a match guard) — fixed during this review (`let pressure = force.map(|f| f as
  f32)` → `let pressure = *force`; the `PointerMoved` handler's inner `if self.mouse_drawing`
  folded into a match guard). Clippy now passes. `cargo test` has 0 tests (spike, not required).
  A 3-second unattended smoke run (`S1_AUTO_CLOSE_SECS=3 cargo run`) still exits 0 after the fix.
- **S2 (`spikes/s2-pdfium-roundtrip`)**: `cargo fmt --check` and clippy passed with no changes
  needed. `cargo test` has 0 tests (spike, not required).
- Neither crate has `#[ignore]`-marked tests to run separately.

## rust-reviewer pass

Ran over the Phase 0 diff (`git diff 5f9661d..HEAD -- spikes/` plus this review's uncommitted
fixes). Found no blockers, but four items that affected the accuracy of a recorded finding —
**all four fixed during this review**, not just noted:

1. **S2's central finding mis-attributed its cause, twice.** The original test rendered the page
   (after first iterating/printing its annotations) and *then* resaved it, so a `/AP` count rising
   from 1 to 3 couldn't be pinned on rendering, the annotation iteration, or the save. A first fix
   added one isolated no-render case; checking that fix's own soundness (not just its output) found
   it still conflated annotation access with rendering, so a second, three-way isolation was added:
   fresh load+save (1), fresh load+iterate+save with no render (1), and load+iterate+render+save
   (3). Only adding the render step moves the count. **Corrected finding: rendering triggers the
   generation; loading, saving, and reading annotation properties do not.**
   `docs/spikes/s2-pdfium-roundtrip.md` and ADR-0003 are both updated.
2. **S2's FreeText pixel check sampled one point and missed the ink.** The original single-pixel
   sample at the FreeText rect's center happened to land on blank space, giving a false "FreeText
   doesn't generate at render time" conclusion. Fixed by scanning a grid across the rect instead:
   it does generate at render time, the same as Highlight. The doc's "save-time only" framing for
   FreeText was wrong; corrected.
3. **S2's pixel-sample tuples were mislabeled BGRA when the values are RGBA, and the first fix's
   own explanation was wrong too.** The code read `as_raw_bytes()` and labeled the tuples
   `(B,G,R,A)`; the values don't decode sensibly as BGRA (a pure-blue ink stroke read as BGRA would
   be red). A first fix switched to `as_rgba_bytes()`, reasoning "the bitmap is BGRA and this
   converts it" — but `as_raw_bytes()` and `as_rgba_bytes()` turned out to print byte-identical
   output, which a true BGRA→RGBA conversion could not produce. Checking against `pdfium-render`'s
   own source (not just against output that looked plausible) found the real cause:
   `page.render()`'s default `PdfRenderConfig` sets `FPDF_REVERSE_BYTE_ORDER`, so Pdfium's renderer
   itself already writes RGBA-ordered bytes, and `as_rgba_bytes()` correctly leaves them unchanged
   when it detects that flag was set — `bitmap.format()` reporting `BGRA` describes the buffer's
   declared layout, not what was actually written into it under that flag. `as_rgba_bytes()` is
   still the right call (it's correct regardless of which render flags produced the bitmap),
   but the doc now explains why, instead of a plausible-sounding guess.
4. **S1's latency finding overstated what was measured.** "p50 3.3 ms / p95 6.7 ms, well within
   the 16 ms budget" reads as full-pipeline compliance. The measurement is event-received to
   end-of-`update()` only — it excludes digitizer-to-queue time, egui tessellation, and the wgpu
   submit/present/scan-out that happen after. Reworded in the doc, the recommendation, and
   ADR-0002 to call it a lower bound with comfortable headroom, not proof the full pipeline meets
   budget; flagged for re-measurement once a real render pipeline exists (Phase 3).

Nits noted, **not fixed** (spike code is throwaway and exempt from the project's normal rules; not
carried into `crates/`, called out here so Phase 3 doesn't repeat them):
- S1: `WM_POINTERUP` likely clears `INCONTACT` before the final point is read, so a stroke's last
  point may never get pushed — not independently verified against the CSV this session.
- S1: only the latest coalesced `WM_POINTER` sample is read per message, not the full history —
  already recorded in the S1 doc (`history_count` > 1 on 86% of samples).
- S1: no handling for `WM_POINTERCAPTURECHANGED` — a capture loss mid-stroke would leave
  `pen_active` stuck true and glue the next stroke to the old one.
- S1: `ScreenToClient`'s result is ignored; only `PEN_FLAG_BARREL` is read, not eraser/inverted.
- S2: the `/AP` byte-occurrence count would also match a key like `/APxxx` — harmless here only
  because this file has no compressed object streams to hide a false match in.
- Several `unwrap()`/`panic!()` calls in both spikes (listed in the rust-reviewer's report) that
  must not be copied into `crates/ink` or `crates/annot`, per the project's no-panics-on-user-input
  rule.
- `Rc<RefCell<Shared>>` leaked into the subclass proc's `dwRefData` for the process lifetime —
  reviewed for soundness (no live borrow across a re-entrant call, UI-thread-only) and found sound
  for a throwaway spike, but not a pattern to reuse as-is in `crates/ink`.

## Done-when evidence, feature by feature

- **S1** ("A test window draws strokes whose width follows Huion pressure; latency feels
  immediate; barrel button detected. Also repeat the test with a plain mouse and a trackpad"):
  pressure and mouse/trackpad fallback are evidenced by the real hardware session this session ran
  (`docs/spikes/s1-pen-pressure.md`). **"Barrel button detected" was not met as written** — the
  Huion driver intercepts the two pen buttons for its own Ctrl+Z/Ctrl+Y shortcuts before any
  pointer message carries them, confirmed by the user. Accepted as a caveat in ADR-0002, not
  silently waived — the owner approved the "go, with caveats" framing before it was recorded.
- **S2** ("Add a highlight with pdfium-render, save, and see it in Acrobat/SumatraPDF and a
  browser"): a highlight (plus Ink and FreeText) was added, saved, and reopened; Acrobat and
  SumatraPDF were **skipped** (neither installed on this machine) with the owner's agreement to
  substitute the session's built-in browser PDF viewer, which is what was actually used.
- **Phase gate**: met. Both spikes have a written finding in `docs/spikes/` and a go decision
  recorded as an ADR (ADR-0002, ADR-0003).

## What was skipped, and why

- Workspace-wide `cargo fmt --check`/`clippy --workspace`/`cargo test --workspace`: no root
  workspace exists until Phase 1, so these ran per spike crate instead.
- Acrobat and SumatraPDF checks for S2: not installed on this machine; substituted with the
  built-in browser's PDF viewer by prior agreement with the owner.
- The nits listed above: don't affect a recorded finding's correctness, and the spike rules
  explicitly allow throwaway code to be ugly; listed so they aren't silently repeated in Phase 3.
- `/InkList`'s real-world consequence (does a reshaping editor actually need it) and S1's
  `WM_POINTERUP` point-loss nit: neither independently re-verified this session; both are narrow
  enough to pick up when `crates/ink`/`crates/annot` are actually built.
- Re-running S1's real hardware session: not done. The clippy fix was verified with a 3-second
  unattended smoke run, which — since the spike truncates both CSVs on every launch — overwrote
  the real 43,320-row hardware dataset the owner recorded earlier this session. That data is now
  gone from disk (it was gitignored, never committed); every derived number from it (pressure
  range, latency, tilt/barrel/trackpad findings) survives in the already-committed
  `docs/spikes/s1-pen-pressure.md`, so nothing in that doc needed re-measuring, but a fresh
  drawing session would be needed if the raw rows themselves ever matter again.

## Result

**Pass.** Phase 0's gate is met. Tagged `phase-0-done` (local only, not pushed) on the owner's go-ahead.
