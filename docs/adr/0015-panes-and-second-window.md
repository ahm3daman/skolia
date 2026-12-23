# ADR-0015: The notebook is an egui_dock pane, or a window of its own

Status: accepted (2026-12-23, spike S4 and the approved F4.7 plan)

## Context
F4.7: the notebook drags from slim to more than half the width, opens as a tab, splits 50/50 or
goes to a second monitor. S4 (`docs/spikes/s4-docking-window.md`) tried `egui_dock` and a second
viewport, and the owner tried the pen there.

## Options considered
- **Our own split and tabs** on egui panels: no dependency; con, dragging tabs to split is ours to write.
- **`egui_dock` 0.14** (MIT, matches egui 0.29): tabs, splits and dragging in one.
- For a second monitor: `egui_dock`'s "windows" stay inside the app, so only an egui viewport reaches it.

## Decision
`egui_dock =0.14.0`, used only by `ui/dock.rs`, holds the document and the notebook. With the
notebook closed there is no dock. "Move to window" shows the notebook in an immediate viewport
(`ui/notebook_window.rs`); closing it, or "Side by side" or "As tab", brings it back.

Each window has its own pointer: the pen is read, and strokes are ended, per window.

## Consequences
- An egui upgrade also moves `egui_dock`.
- eframe's `raw_input_hook` is the main window's alone, so a touchpad scrolls the second window
  with egui's easing.
- A drag does not cross windows; "Send to notebook" does that job.
- The layout is not remembered after a restart.
