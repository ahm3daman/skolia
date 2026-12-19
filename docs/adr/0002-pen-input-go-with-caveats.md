# ADR-0002: Pen input approach — go, with two caveats

Status: accepted

## Context
Phase 0 spike S1 tested whether `egui`/`eframe` + the `windows` crate (`WM_POINTER`/
`GetPointerPenInfo`) can deliver Huion HS64 pressure, tilt, and barrel-button state with
immediate latency, and whether mouse/trackpad degrade gracefully. Full method, source citations
and real-hardware data are in `docs/spikes/s1-pen-pressure.md`.

## Options considered
- **Go as planned** (egui's own `Event::Touch{force}` path, plus a `WM_POINTER` subclass fallback
  for tilt/barrel): pressure and latency proven on real hardware; tilt and barrel are limited by
  the Huion driver, not by this approach — pro: no new toolkit risk; con: two features need a
  product workaround.
- **Change plan** (different UI toolkit or a WinTab-based input layer): would not fix tilt
  (hardware/driver limitation, not an API gap) or barrel (driver intercepts it before any Win32
  API sees it) — rejected: solves nothing the problem actually has.

## Decision
**Go.** Use egui's own pointer/touch path for pressure (proven: full 0–0.999 range, hover-gating
correct) and the `WM_POINTER`/`GetPointerPenInfo` subclass fallback for anything egui doesn't
expose. Partial event-to-paint latency (event received to end of `update()`, not the full pipeline
to presented pixels) measured on real hardware: p50 ≈ 3.3 ms, p95 ≈ 6.7 ms, against a 16 ms budget
in `.claude/rules/ink-and-pen.md` — enough headroom to expect the full pipeline fits, not proof
that it does; re-measure end-to-end once rendering is real. Mouse and trackpad need no separate
code path — the trackpad was confirmed to emulate mouse input at the OS level.

Two scoped product caveats for `crates/ink` (Phase 3), not a change to this stack decision:
- **Tilt is not usable** on the Huion HS64 under Windows Ink — the driver advertises the
  capability bit but never reports a nonzero value, confirmed with the pen tilted during the test.
  Do not plan tilt-based brush behavior against this device.
- **The barrel button is not detectable via the OS pointer API** under the Huion driver's default
  configuration — it intercepts the two pen-side buttons for its own Ctrl+Z/Ctrl+Y shortcut
  mapping before any pointer message is sent. Default design assumption: make the app's own
  undo/redo listen on the same keyboard shortcuts the driver already sends, rather than relying on
  in-app barrel-button detection.
- Also carry forward: read `GetPointerPenInfoHistory` (full coalesced samples) rather than the
  latest `GetPointerPenInfo` sample per message — `history_count` was >1 on 86% of real pen
  samples, so the single-sample fallback used in the spike under-samples relative to what winit
  itself reads internally.

## Consequences
- ADR-0001's stack choice stands, now confirmed by real hardware rather than assumed.
- `crates/ink` (Phase 3) should read full pointer history, not just the latest sample per message.
- Any UI for pen-side-button actions (e.g. eraser toggle) should be designed as "listens for a
  keyboard shortcut" rather than "detects barrel button," since the latter is unreliable with this
  driver.
- No tilt-dependent brush feature should be planned against the Huion HS64 without separately
  confirming tilt on different hardware.
