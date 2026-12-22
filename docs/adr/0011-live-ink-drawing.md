# ADR-0011: Live ink is drawn by our own small wgpu pipeline

Status: accepted (2026-12-22, part of the approved F3.1 plan)

## Context
F3.1 draws ink on the page before it is saved. The marker must keep the text under it black, and a
see-through stroke must not darken where it overlaps itself. egui blends only "over", and its page
is a texture, so neither is possible with its shapes. (0010 is kept for F3.3's saving.)

## Options considered
- **egui shapes and meshes**: pro, no GPU code; con, a marker greys the text and overlapping
  triangles of one stroke show as dark beads.
- **Paint ink into the page's pixels on the CPU**: pro, exact; con, re-uploading a page texture up
  to 4096 px wide while the pen moves.
- **A pipeline of our own in egui's render pass** (paint callback, `eframe::wgpu`): pro, any blend,
  no new dependency; con, a shader and buffers to maintain.

## Decision
`app/src/ui/ink_gpu.rs` paints each stroke's triangles with one of three blends: over (pen,
pencil), multiply (marker), and on a dark page the blend equal to inverting a multiplied page.
Each stroke has its own depth and `Less` testing, so each of its pixels is blended once. The stencil
could not do this: egui's pass attaches it read-only.

## Consequences
- The window is created with a 32-bit depth buffer and 4x multisampling (`main.rs`), which
  smooths stroke edges and costs some GPU bandwidth.
- Triangles are built once per finished stroke and kept on the GPU; only the live stroke is rebuilt
  each frame.
- The GPU code is not covered by tests (window tests run without a renderer); look at the app after
  changing it or updating eframe.
