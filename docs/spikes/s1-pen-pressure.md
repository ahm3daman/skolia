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
the full detail; this replaces the "unverified by a compiler" status from the first pass. A real
pen/mouse/trackpad session followed that; see "Real hardware test result" and "Recommendation"
below for the actual numbers and the go/change-plan/stop call.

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

Real numbers from the hardware session: `wm_pointer` p50 ≈ 3.3 ms, p95 ≈ 6.7 ms, max ≈ 9 ms — see
"Real hardware test result" below.

## Mouse and trackpad fallback

A plain mouse never produces `WM_POINTER`/`Touch` messages at all (confirmed from the winit
source: mouse goes through `WM_MOUSEMOVE`/`WM_LBUTTONDOWN`, handled elsewhere in the same file
and never routed through the pen branch). So the subclass proc's `if ptype == PT_PEN` guard
means mouse input never touches the fallback path — it draws exclusively via egui's
`PointerButton`/`PointerMoved`, with no pressure/tilt/barrel and no code path that could panic on
their absence (`Option<f32>`/`None` throughout). A touchpad that emulates `WM_POINTER` with
`PT_TOUCHPAD`/`PT_TOUCH` would also fall through the pen branch untouched and reach egui as a
touch. **Confirmed on real hardware**: the trackpad never produced any touch/`PT_TOUCHPAD` rows at
all — it emulated a plain mouse at the OS level, so it went through the exact same path as the
physical mouse, with no separate handling needed. See "Real hardware test result" below.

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
("confirm it builds and runs without crashing immediately"); the real pointer-input session that
followed is covered in "Real hardware test result" below.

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

## Real hardware test result (Huion HS64, session on 2026-12-19)

The user ran `cargo run` interactively: drew with the pen (tilting it noticeably and pressing its
two side buttons), a plain mouse, and a trackpad (separately). 43,320 rows landed in
`samples.csv`/`latency.csv`. Analysis below is computed directly from that real data, not guessed.

1. **Windows Ink was on** (data exists at all, so this is implicitly confirmed).
2. **Pressure: works well.** 7,366 pen samples via `wm_pointer`, split 3,876 `in_contact=1`
   (actually touching) vs 3,490 `in_contact=0` (hovering) — the hover-gating fix holds on real
   hardware. Pressure values span the full range, finely graded, from `0` up to `0.999`.
3. **Barrel button: never detected via `PEN_FLAG_BARREL`** (`barrel_button` is `0` on every one of
   7,366 rows) — **but the user confirms they did press the pen's two side buttons.** The reason:
   the Huion driver has those buttons mapped to keyboard shortcuts (Ctrl+Z / Ctrl+Y) in its own
   tablet-driver software, so it consumes the press itself and never forwards it as pointer data —
   not as `PEN_FLAG_BARREL`, not even as a synthesized mouse click. `GetPointerPenInfo` is reading
   the right field correctly; there is simply nothing in it to read, because the driver never lets
   the press reach the OS pointer API at all under this (default) driver configuration.
4. **Tilt: the user confirms they did tilt the pen noticeably — and it still reads exactly `0` on
   every sample**, despite `penMask` reporting the tilt-X/tilt-Y capability bits as present
   (`pen_mask_raw=13` on 7,351 of 7,366 pen rows — bits for pressure + tiltX + tiltY). This is a
   real, confirmed hardware/driver limitation, not a spike bug: the HS64/Huion driver advertises
   tilt support but never actually populates a nonzero value through Windows Ink on this machine.
5. **Hover vs. touch: confirmed working** — see point 2's `in_contact` split; no stray strokes
   from hover-only movement (visually confirmed by the user: hover didn't draw).
6. **`history_count` is frequently >1**: only 1,038 of 7,366 pen rows (14%) have `history_count=1`;
   the rest range 2–14 (most commonly 4–5). This confirms the predicted under-sampling: this
   subclass path reads only the latest coalesced `WM_POINTER` sample per message via
   `GetPointerPenInfo`, while winit's own internal path calls `GetPointerFrameInfoHistory` to read
   every coalesced sample. A real ink implementation should read the full history
   (`GetPointerPenInfoHistory`), not just the latest sample, to avoid losing fine-grained pressure
   data between UI frames.
7. **Latency: a lower bound, not the full pipeline, and that lower bound is well under budget.**
   Computed from `latency.csv`'s `wm_pointer` rows (7,366 samples): **p50 ≈ 3.3 ms, p95 ≈ 6.7 ms**,
   max ≈ 9 ms, measured from `Instant::now()` at the top of the subclass proc to the end of that
   frame's `update()` call. This excludes digitizer-to-message-queue time, egui's own
   tessellation, and the wgpu submit/present and display scan-out that happen after `update()`
   returns — stages this spike's instrumentation does not reach. So "p95 ≈ 6.7 ms" is a floor on
   real event-to-pixels latency, not the whole of it; the true number is this plus whatever those
   later stages cost. Treat it as a strong signal (there is at least 9+ ms of headroom to the 16 ms
   budget in `.claude/rules/ink-and-pen.md` before the parts this spike didn't measure), not as
   proof the full pipeline meets the budget — `crates/ink`/`crates/app` should re-measure
   end-to-end (event to presented frame) once a real render pipeline exists.
8. **Mouse: works, no pressure, no crash.** 627 samples, `in_contact` tracks the left button held
   down, `pressure`/`tilt` columns blank throughout (as coded — `width_from_pressure(None)`).
9. **Trackpad: tested separately, but indistinguishable from mouse in the data** — no distinct
   `touch`/`PT_TOUCHPAD` rows appear anywhere in `samples.csv`; the trackpad produced ordinary
   `WM_MOUSEMOVE`/`WM_LBUTTONDOWN` input, routed through the exact same `mouse`/egui path as the
   physical mouse. This is a real finding, not a gap in the logging: on this machine, a
   single-finger drag on the trackpad is emulated as mouse movement at the OS level before it ever
   reaches the app, so "trackpad fallback" needs no separate code path — it already *is* the mouse
   path.
10. **Confirmed by the user, independent of the CSVs: drawing with the pen produced both a blue
    stroke (the `wm_pointer` fallback path) and a green stroke (the egui path) at once**, which is
    direct visual, real-hardware confirmation of this doc's main finding above
    ("What egui's own API exposes") — pen input really does reach egui's own API too, disguised as
    `Event::Touch`, simultaneously with the `WM_POINTER` fallback. This is expected (both paths log
    and draw independently, by design, to allow this exact comparison) but the overlay's own label
    text ("blue = WM_POINTER fallback, or mouse/trackpad (green = egui path)") is misleading — it
    reads as if green only happens with mouse/trackpad, when a pen produces both. Worth fixing if
    this spike code is ever reused, not worth a new commit for a throwaway spike.

## Recommendation: go, with two scoped caveats

**Go** — proceed with `egui`/`eframe` + the `windows` crate's `WM_POINTER`/`GetPointerPenInfo` path
for Phase 3 (`crates/ink`). Pressure fidelity is proven on the real target hardware, hover-gating
works, and mouse/trackpad fall back with zero extra code (trackpad *is* mouse input here). The
measured partial latency (p50 3.3 ms / p95 6.7 ms, against a 16 ms budget — see finding 7 above
for exactly what this does and doesn't cover) leaves enough headroom that the full pipeline is
likely to fit, but that full-pipeline number still needs measuring once rendering is real. Nothing
here overturns ADR-0001's stack choice.

Two things don't fully meet phase-0's literal "barrel button detected" criterion, and need a
product decision before `crates/ink` is built, not a toolkit change:

- **Tilt is not usable** on this hardware/driver combination — any tilt-based brush behavior
  (e.g. calligraphy-style angle) should not be built as a planned feature against this device.
- **The barrel button is not detectable via the OS pointer API** under the Huion driver's default
  configuration, because the driver intercepts it for its own shortcut mapping before it reaches
  Windows. Two options, untested: (a) the user remaps the two pen buttons in Huion's own tablet
  software away from Ctrl+Z/Ctrl+Y to "no action"/"pass through", which might then surface as
  `PEN_FLAG_BARREL` or a synthesized mouse click — unconfirmed; or (b) the app treats "pen button"
  as something the user maps to a keyboard shortcut *in the Huion driver itself* (e.g. keep
  Ctrl+Z/Ctrl+Y mapped, and make sure the app's own undo/redo already listens on those same
  shortcuts) rather than relying on in-app barrel-button detection at all. Recommend option (b) as
  the default design assumption, since it needs no driver reconfiguration from the user.
- Also worth carrying into `crates/ink`: read `GetPointerPenInfoHistory` (full coalesced samples),
  not just the latest `GetPointerPenInfo` sample per message (finding 6 above), to not lose
  pressure resolution between frames.

Also worth fixing in a real implementation, not just a spike compromise: the throwaway `Rc<RefCell<Shared>>`
leaked into the subclass's `dwRefData` (acceptable for a spike, flagged already above).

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
