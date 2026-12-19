# Status

- Current phase: 0 — Spikes
- Next task: S2 · Pdfium round-trip spike (see docs/phases/phase-0.md). pdfium.dll already downloaded to vendor/pdfium/.
- Blocked on: nothing
- Last updated: 2026-12-19

## Recent log (newest first, one line each)
- 2026-12-19: S1 done — go, with caveats (ADR-0002). Real hardware session: pressure full range, latency p50=3.3ms/p95=6.7ms (budget 16ms), mouse/trackpad fall back free. Tilt and barrel button not usable on this Huion HS64/driver; design around it (listen for the driver's own keyboard shortcuts instead of barrel detection).
- 2026-12-19: S1 spike code written and verified building (MSVC Build Tools 2022 installed; was missing entirely). egui exposes pen pressure only (as Event::Touch), no tilt/barrel/device-type; WM_POINTER fallback built for those.
- 2026-12-18: Kit created: CLAUDE.md, rules, skills, agents, hooks, phase files, feature map.
