# S1 — Pen pressure spike

## Question

On Windows, does an `egui`/`eframe` (wgpu backend) window receive, for a Huion HS64 pen,
pressure (0–1023), tilt, and barrel-button state through egui's own pointer/touch API? If not,
does reading raw `WM_POINTER` via `GetPointerPenInfo` (through the `windows` crate) on the
eframe/winit window give that data? What is the event-to-paint latency (p50/p95)? Do a plain
mouse and a trackpad degrade gracefully?

## Method

Built a minimal `eframe` app in `spikes/s1-pen-pressure/` with one canvas that:
1. Reads egui's own input (`ctx.input(|i| i.events.clone())`) each frame and draws from
   `egui::Event::Touch{force,..}` (for touch/pen) and `PointerButton`/`PointerMoved` (for mouse).
2. Subclasses the native window (`SetWindowSubclass`, via a `HWND` obtained from
   `CreationContext: HasWindowHandle`) and, on `WM_POINTERDOWN/UPDATE/UP`, calls
   `GetPointerType` + `GetPointerPenInfo` directly — the `windows` crate fallback named in the
   phase-0 doc.
3. Logs every sample to `samples.csv` and every event's latency to `latency.csv` (both files are
   truncated at the start of each run, so one file is always one session).
4. Shows live p50/p95 latency and the last sample's pressure/tilt/barrel in a top panel.

Because I cannot physically operate a pen, mouse, or trackpad, **no sample/latency data was
collected and none is reported here.** What follows for egui's own exposure is established by
reading the exact resolved dependency source (pinned by `Cargo.lock`: `winit 0.30.13`,
`egui-winit 0.29.1`, `egui 0.29.1`), not by guessing from memory or docs. File:line references
below are to `~/.cargo/registry/src/.../<crate>/...`.

**Update after MSVC Build Tools was installed:** `cargo build` compiles clean (0 errors, 0
warnings) with no changes needed to the code described below — every Win32 signature had in fact
been read correctly from the crate source. `S1_AUTO_CLOSE_SECS=5 cargo run` launches the window,
runs the event loop for 5 seconds with no panic, and exits with code 0; `samples.csv`/
`latency.csv` are created with the correct headers and no data rows (no pointer input occurred,
as expected for an unattended run with no device). See "Build and smoke-test result" below for
the full detail; this replaces the "unverified by a compiler" status from the first pass.

## What egui's own API exposes — and what it does not

**It exposes pen pressure, disguised as a touch, and nothing else.**

- `winit`'s Windows backend handles `WM_POINTERDOWN|WM_POINTERUPDATE|WM_POINTERUP` itself
  (`winit-0.30.13/src/platform_impl/windows/event_loop.rs:1985-2129`). For each coalesced pointer
  frame it switches on `pointer_info.pointerType`:
  - `PT_TOUCH` → calls `GetPointerTouchInfo`, reads `.pressure`.
  - `PT_PEN` → calls `GetPointerPenInfo`, reads `.pressure` (line 2087-2098). **Nothing else from
    `POINTER_PEN_INFO` is read**: `tiltX`, `tiltY`, `rotation`, and `penFlags` (which carries the
    barrel button, eraser, and inverted bits) are never touched. `pointer_info.pointerType` itself
    is also discarded after the branch.
  - Both branches funnel into `normalize_pointer_pressure` (line 994-999), which maps raw
    `0..=1024` to `Force::Normalized(p/1024.0)` — **and maps `0` to `None`, same as "not
    reported"**. A hover frame and a just-barely-touching frame are indistinguishable this way.
  - The result is sent as a single `WindowEvent::Touch(Touch { phase, location, force, id,
    device_id: DEVICE_ID, .. })` (line 2106-2124) — one constant `device_id`/`DEVICE_ID` for
    every pointer, pen or finger alike.
  - The phase is derived only from `POINTER_FLAG_DOWN/UP/UPDATE` (line 2109-2118). There is
    **no check for `POINTER_FLAG_INCONTACT`**, so a pen hovering over the tablet without
    touching it still produces `TouchPhase::Moved` events (with `force: None`, since `pressure`
    is near 0). Anything consuming `Touch` naively (as my first draft did) will draw while
    hovering. I had to track my own contact state to fix that; the task's advisor flagged this
    before it hit real hardware.
- `egui-winit-0.29.1/src/lib.rs:619-645` turns that `Touch` into `egui::Event::Touch{ device_id:
  TouchDeviceId(hash(touch.device_id)), id, phase, pos, force }` — force is just `touch.force`
  unwrapped to `f32`. No tilt or button field exists on `egui::Event::Touch` at all (confirmed
  against the event enum, `egui-0.29.1/src/data/input.rs:479-498`).
- The same function (line 646-681) *also* synthesizes `PointerMoved`/`PointerButton{Primary}`
  events from the touch, purely so normal egui widgets (buttons, sliders) still work with a
  finger or pen. This is why a pen shows up to egui either as `Event::Touch` (with force) or as
  emulated mouse-button events, never as a distinct "pen" device.
- **Device-type is not exposed.** `egui::TouchDeviceId` is a hash of winit's opaque
  `DeviceId`, not a pen/touch/mouse discriminator, and nothing in this path carries
  `POINTER_INPUT_TYPE`. A real mouse, by contrast, never produces `Touch` at all — it goes
  through `WM_MOUSEMOVE`/`WM_LBUTTONDOWN` and arrives as `PointerButton`/`PointerMoved` directly.
  That gives one usable (if indirect) signal: **if a frame's events include `Event::Touch`, the
  device is a pen or a touch surface; if not, it's a mouse** — but pen and touch remain
  indistinguishable from each other through egui's API.
- **Not exposed at all, anywhere in this path: tilt (X or Y), the barrel button, eraser state,
  inverted-pen state, or a pen/touch discriminator.** This matches the phase-0 doc's expectation
  that egui would not expose pressure/tilt/barrel, except that pressure turns out to be present
  (as `Touch.force`) via the touch-emulation path, which was not obvious going in.

## The `WM_POINTER` fallback

Implemented in `spikes/s1-pen-pressure/src/main.rs` as a `SetWindowSubclass` hook
(`subclass_proc`) on the real `HWND`. Subclass procs run before winit's own `WndProc`, on the
same UI thread, so there is no threading or race concern; state is shared through a single
`Rc<RefCell<Shared>>` (the `Rc` is deliberately leaked into the subclass's `dwRefData` for the
process's lifetime — acceptable for a throwaway spike, not for `crates/`).

On `WM_POINTERDOWN/UPDATE/UP`, if `GetPointerType` reports `PT_PEN`, it calls
`GetPointerPenInfo` directly and reads, from `POINTER_PEN_INFO`:
- `pressure` (raw `0..=1024`, gated by `penMask & PEN_MASK_PRESSURE`) — normalized to `0.0..=1.0`
  for the CSV/drawing, but the raw 0–1024 scale the task asked about is exactly what the driver
  reports here, before any egui/winit normalization.
- `tiltX`/`tiltY` (gated by `penMask & PEN_MASK_TILT_X/_Y`) — **not available through egui at
  all**, only through this path.
- `penFlags & PEN_FLAG_BARREL` — the barrel button. Also not available through egui.
- `pointerInfo.pointerFlags & POINTER_FLAG_INCONTACT` — used to gate drawing so pen hover
  doesn't draw a stroke (see the hover bug above).
- `pointerInfo.historyCount` — logged as a diagnostic. `winit` itself calls
  `GetPointerFrameInfoHistory` to read every coalesced sample in a frame; my subclass proc only
  reads the single latest sample via `GetPointerPenInfo`. If `history_count` is often `>1` on
  real hardware, the WM_POINTER path here is seeing fewer samples per message than winit's own
  internal (but pressure-only) path — worth knowing before trusting this path's sample density.

Coordinates are converted with `ScreenToClient` then divided by `ctx.pixels_per_point()` to line
up with egui's logical coordinate space for drawing.

This compiles clean (see "Build and smoke-test result" below). Every API call's exact signature,
field names, and feature-gating were verified by reading the resolved `windows 0.58.0` crate
source directly (not from memory) before the compiler was available: `GetPointerPenInfo`/
`GetPointerType` (`windows-0.58.0/src/Windows/Win32/UI/Input/Pointer/mod.rs:110-146`),
`POINTER_PEN_INFO`/`POINTER_INFO` field layout (same file, lines 352-391), `PEN_FLAG_BARREL`/
`PEN_MASK_*`/`PT_PEN`/`POINTER_FLAG_INCONTACT` constants, and `SetWindowSubclass`/
`DefSubclassProc`/`SUBCLASSPROC` (`windows-0.58.0/src/Windows/Win32/UI/Shell/mod.rs:242,4538,
37094`, which needs the `Win32_UI_Shell` feature, not `Win32_UI_Controls`). The compiler then
confirmed all of it with zero fixes needed.

## Latency measurement — what was actually measured

Two latency paths, logged separately because they measure different things:
- **`wm_pointer`**: `Instant::now()` captured at the very top of the subclass proc (true
  event-received time, before any dispatch) to `Instant::now()` at the end of that frame's
  `update()` call, *after* painting but *before* the CSV flush. This is the event-to-paint proxy
  the task asked for when a GPU-present timestamp isn't easily available.
- **`egui_touch`/`egui_mouse`**: egui's own API gives no pre-dispatch timestamp, so the earliest
  available point is the start of `update()` itself. This number is essentially `update()`'s own
  duration, not a real input latency, and the UI/doc both label it that way. Treat only the
  `wm_pointer` p50/p95 as meaningful.

No numbers are reported here — see "Pending" below.

## Mouse and trackpad fallback

A plain mouse never produces `WM_POINTER`/`Touch` messages at all (confirmed from the winit
source: mouse goes through `WM_MOUSEMOVE`/`WM_LBUTTONDOWN`, handled elsewhere in the same file
and never routed through the pen branch). So the subclass proc's `if ptype == PT_PEN` guard
means mouse input never touches the fallback path — it draws exclusively via egui's
`PointerButton`/`PointerMoved`, with no pressure/tilt/barrel and no code path that could panic on
their absence (`Option<f32>`/`None` throughout). A touchpad that emulates `WM_POINTER` with
`PT_TOUCHPAD`/`PT_TOUCH` would also fall through the pen branch untouched and reach egui as a
touch (handled, pressure likely `None`). This was not run on real hardware; see "Pending".

## Environment blocker — now resolved

The first pass of this spike was built and reviewed entirely by reading crate source, with no
compiler available: this machine had no MSVC Build Tools, no Windows SDK, and no mingw
toolchain, so no Rust program at all would link (confirmed at the time with a plain `cargo new`
hello-world failing on the identical linker error). That was a project-wide gap, not anything
about this spike's code, and it also blocked Phase 1's `cargo build --workspace`.

**MSVC Build Tools 2022 (the "Desktop development with C++" workload) has since been installed**
and independently verified (a throwaway hello-world crate builds and runs). This matches the
MSVC-format import library already in `vendor/pdfium/lib/pdfium.dll.lib` and what `pdfium-render`/
the `windows` crate/`ort` expect on Windows, so it's also the right toolchain for the rest of the
project, not just this spike.

## Build and smoke-test result

With the toolchain in place:

```
$ cargo build
   Compiling ... (141 crates)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 54.71s
```

**0 errors, 0 warnings, no code changes needed.** Every Win32 API call that had been verified
against crate source in the first pass (`GetPointerPenInfo`, `GetPointerType`,
`SetWindowSubclass`, `DefSubclassProc`, `POINTER_PEN_INFO`/`POINTER_INFO` field access,
`POINTER_FLAG_INCONTACT`, the `HWND`/`BOOL` handling) compiled as written.

```
$ S1_AUTO_CLOSE_SECS=5 cargo run
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.49s
     Running `target\debug\s1-pen-pressure.exe`
$ echo $?
0
```

The window launched, ran its event loop for 5 seconds with no pointer input, and closed itself
cleanly (exit code `0`, no panic). `samples.csv` and `latency.csv` were created in
`spikes/s1-pen-pressure/` with the correct headers and zero data rows — exactly what's expected
when no pointer device touches the window. This is the smoke test described in the task
("confirm it builds and runs without crashing immediately"); it does not exercise real pointer
input, which is still the "Pending" work below.

## How to run it

```sh
cd spikes/s1-pen-pressure
cargo run
```

First build will be slow (wgpu's dependency tree). For an automated launch/exit smoke test with
no manual interaction:

```sh
S1_AUTO_CLOSE_SECS=5 cargo run
```

This closes the window after 5 seconds — if it returns `0` with no panic, the window opened,
ran its event loop, and closed cleanly. It does not exercise real pointer input.

`samples.csv` and `latency.csv` are written into `spikes/s1-pen-pressure/` (the crate root when
run via `cargo run`), truncated at the start of each run.

## Pending — needs a human with the Huion HS64

The build/launch smoke test is done (see above). Everything below still needs real hardware;
none of it was measured in this session.

1. **Turn on Windows Ink in the Huion driver first.** If Windows Ink is off, the pen arrives as
   WinTab or plain mouse input, and *neither* path (egui's `Touch` nor the `WM_POINTER` fallback)
   will see pressure at all. Confirm this setting before concluding either path "doesn't work".
2. **Draw with the pen** and watch the blue strokes (wm_pointer path): width should visibly track
   pressure. Watch the overlay line `last: source=... pressure=... tilt=... barrel=...` — confirm
   `tilt` becomes `Some((x,y))` rather than staying `None` (the HS64's tilt support is unconfirmed;
   `penMask` must have the tilt bits set for this to populate at all — if it stays `None`, that's
   itself a finding about the HS64/driver, not a bug in the spike).
3. **Test the barrel button**, held while drawing and while just hovering. Check whether it shows
   up as `barrel=true` in the overlay/CSV (`PEN_FLAG_BARREL`), or whether the Huion driver instead
   maps it to a synthesized right-click (which would show up as a `mouse`/`PointerButton`
   `Secondary` event in `samples.csv` instead, not as `barrel=true`). Check the Huion driver's own
   barrel-button mapping setting if results look wrong.
4. **Confirm hover doesn't draw a stroke**: move the pen just above the tablet without touching.
   `samples.csv` should show `in_contact=0` rows with no corresponding mark on screen.
5. **Check the `history_count` column** in `samples.csv` for pen rows — if it's often `>1`, note
   it; it means the fallback path here is under-sampling relative to what winit itself reads
   internally (for pressure only).
6. **Collect `latency.csv` for a few minutes of normal drawing** and read the overlay's
   `wm_pointer latency p50=.../p95=...` line (the `egui update()-only` number next to it is not
   real latency — see above). Report both numbers here once collected.
7. **Test a plain mouse** (no pen): confirm green strokes draw via the egui path, no pressure
   logged (blank `pressure` column), no panic.
8. **Test a trackpad**, if available: confirm it either draws via the egui `Touch` path or is
   ignored gracefully; note whether Windows ever routes it through `PT_TOUCHPAD`/`PT_TOUCH` at
   all on this hardware, and whether pressure/force comes through.
9. Rename or copy `samples.csv`/`latency.csv` out of `spikes/s1-pen-pressure/` before each new
   `cargo run`, since each run truncates them.

No go/change-plan/stop recommendation is made here, per the task. Build and launch are now
verified (see above); the recommendation follows once the real hardware behavior above is
verified too.

## What surprised me

- Pen pressure reaches egui's own API after all — not as something egui calls "pressure", but
  disguised as `Event::Touch{force}`, because winit forwards `WM_POINTER` pen frames into the
  same code path as touch. I expected egui to expose nothing for pen input; instead it exposes
  *one* field, on a type that looks unrelated ("touch"), with no way to tell it apart from a
  finger.
- winit reads `GetPointerPenInfo` already (for pressure) but throws away tilt, rotation, and the
  barrel/eraser/inverted flags that are sitting right there in the same struct it already
  fetched — it's not that winit can't see this data, it's that it discards it immediately.
- winit doesn't check `POINTER_FLAG_INCONTACT` before turning a pointer-update into a touch
  "move". A hovering pen (not touching) still generates move events; a naive consumer of
  `Event::Touch` (my first draft) will draw lines while the pen hovers. I had to add my own
  contact tracking for both paths once this was pointed out.
- By far the bigger surprise was outside the pen question entirely: this machine had no MSVC
  Build Tools, no Windows SDK, and no mingw toolchain, so **no Rust program linked at all**,
  confirmed with a plain hello-world. That was a prerequisite gap for the whole project, not
  something caused by this spike's code. It's now fixed (MSVC Build Tools 2022 installed and
  verified), and this spike compiled clean on the first real attempt with no code changes needed
  — the hours spent reading crate source instead of guessing from memory paid off once a
  compiler was actually available to check it.
