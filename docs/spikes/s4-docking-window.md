# S4: tabs, split and a second window

Run 2026-12-23 with `eframe` 0.29.1 and `egui_dock` 0.14.0. Code: `spikes/s4-docking-window/`
(throwaway). From its folder:

```powershell
cargo run --release
```

`cargo run -- --check` opens both windows with a test drawing and screenshots the main one.

## Finding
**Go.** The owner tried the pen in the second window on 2026-12-23; a second monitor is untried.

| Checked | Result |
|---|---|
| `egui_dock` 0.14 with our egui 0.29 | builds; two panes split side by side, each with its tab |
| A second native window (`show_viewport_immediate`) | opens; a real Windows window, not one drawn inside the app |
| The app's ink pipeline (`ink_gpu.rs`, unchanged) in both windows | pen line and marker drawn; black stays black under the marker |
| Pen pressure in the second window | works (owner's Huion, 2026-12-23): the "with pressure" count rises and lines thicken with pressure |

## What the code that follows must know
- `egui_dock`'s own "windows" stay inside the app window. A second monitor needs our own "move to
  window" action using an egui viewport.
- An immediate viewport can use the app's `&mut State`; a deferred one would need it behind a lock.
  The price is that both windows repaint together.
- `eframe` calls `raw_input_hook` for the main window only, so the touchpad handling in
  `app/src/touchpad.rs` has to be applied to the second window's input some other way.
- Screenshots (`ViewportCommand::Screenshot`) do not work in an immediate viewport.
- Input (pen, keys, pointer) is per window: `pen.rs` state must be read in the window it is in.
- Not tried: dragging from one window to the other (F4.7's equations), which Windows gives no
  events for across windows as egui sees them. Offer a "send to notebook" action if it fails.
