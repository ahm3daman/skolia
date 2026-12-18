---
name: egui-ui
description: Conventions for building UI with egui in this app (panes, theme tokens, actions, workers). Use when writing or changing anything in crates/app or crates/theme.
paths: ["crates/app/**", "crates/theme/**"]
---
- Structure: `App` holds state; `ui/` has one module per pane (viewer, sidebar, notes, notebook, palette). Panes take `&mut State` and return actions; they do not call services.
- Docking: use `egui_dock` for tabs and split; the notebook is just another tab kind.
- Theme: `Theme { tokens }` loaded from `themes/*.toml`; four layouts x light/dark; swap live. Widgets read `ctx.theme()`, never literals.
- Actions: every command is an enum variant with an id string, default key, and label; the palette, menus, buttons and hotkeys all dispatch the same enum.
- Workers: use a small thread pool and `crossbeam` channels; each job carries a request id and a cancel flag; stale results are dropped.
- Repaint only when something changed; idle CPU should be near zero.
- Fonts: bundle the five UI fonts and the hand fonts; load user fonts from the Windows fonts folder on demand.
- Screenshot test: render a pane headlessly to PNG for `tests/snapshots/`.
