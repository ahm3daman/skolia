# Status

- Current phase: 1 — Core viewer
- Next task: F1.4 Search
- Blocked on: nothing
- Last updated: 2026-12-20

## Recent log (newest first, one line each)
- 2026-12-20: F1.3 done — zoom toolbar (fit width/page, zoom in/out, live %) plus Ctrl +/-/0; one shared scale per document (centered if a page is narrower), cursor-anchored zoom on both axes. rust-reviewer caught a real blocker (no horizontal scroll, so a page wider than the viewport was unreachable) and a GPU-texture-limit risk at high zoom, both fixed; actual-size scale corrected too. Mouse-wheel input stopped reaching the app partway through manual verification in this environment (confirmed on the unmodified F1.2 build too, so not a regression) — the horizontal-scroll fix rests on tests plus the same API F1.2's working vertical scroll already used.
- 2026-12-19: F1.2 done — visible-pages-only rendering with a capped LRU tile cache; 500-page open+first-render ~15-18ms (budget 1s). rust-reviewer caught a resize/DPI texture bug and a dead-engine-thread retry loop, both fixed; its page-rotation claim was backwards (Pdfium already handles /Rotate), caught by writing the test it asked for.
- 2026-12-19: F1.1 done — workspace with all 8 crates, app shell opens a window (confirmed by screenshot), `scripts/check.ps1` passes.
- 2026-12-19: Phase 1 kicked off; plan approved. F1.7 brings in a minimal `notes` crate early (reading positions only); F1.9 rotation is view-only, saved rotation deferred to Phase 2; SQLite path fixed to `%APPDATA%/Skolia/skolia.db` in ARCHITECTURE.md. Started F1.1.
- 2026-12-19: Tagged `phase-0-done` (local only, not pushed) on the review commit. Model routing: owner declined the Opus switch for now, staying on Sonnet main / Opus advisor.
- 2026-12-19: Phase 0 review (docs/reviews/phase-0.md): pass. Fixed S1's two clippy failures and corrected four review findings that affected recorded results — S2's /AP-generation trigger was mis-attributed to save instead of render, a FreeText render-time check under-sampled, a BGRA/RGBA pixel-format label was wrong, and S1's latency claim overstated a partial measurement as full-pipeline. All fixed in the spike code and docs, not just noted.
- 2026-12-19: S2 done — go, with caveats (ADR-0003). pdfium-render creates/saves/reopens Highlight+Ink+FreeText correctly on the vendored pdfium.dll (161.0.8206.0); confirmed in a second browser-based renderer too. crates/annot must generate /AP explicitly (high-level API only covers Ink/Stamp), use ISO QuadPoints order (not pdfium-render's own doc-comment order, which is wrong), and write /InkList via raw FFI.
- 2026-12-19: S1 done — go, with caveats (ADR-0002). Real hardware session: pressure full range, latency p50=3.3ms/p95=6.7ms (budget 16ms), mouse/trackpad fall back free. Tilt and barrel button not usable on this Huion HS64/driver; design around it (listen for the driver's own keyboard shortcuts instead of barrel detection).
- 2026-12-19: S1 spike code written and verified building (MSVC Build Tools 2022 installed; was missing entirely). egui exposes pen pressure only (as Event::Touch), no tilt/barrel/device-type; WM_POINTER fallback built for those.
- 2026-12-18: Kit created: CLAUDE.md, rules, skills, agents, hooks, phase files, feature map.
