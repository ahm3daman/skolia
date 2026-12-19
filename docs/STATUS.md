# Status

- Current phase: 0 — Spikes
- Next task: S1 · Pen pressure spike — code builds and smoke-tests clean; needs a human pen/mouse/trackpad session with the Huion HS64 before the ADR (see docs/spikes/s1-pen-pressure.md, "Pending" section). Then S2 (see docs/phases/phase-0.md).
- Blocked on: human hardware session for S1 (run `cd spikes/s1-pen-pressure && cargo run`, draw with pen/mouse/trackpad, report back)
- Last updated: 2026-12-19

## Recent log (newest first, one line each)
- 2026-12-19: S1 spike code written and verified building (MSVC Build Tools 2022 installed; was missing entirely). egui exposes pen pressure only (as Event::Touch), no tilt/barrel/device-type; WM_POINTER fallback built for those. Pending real hardware test.
- 2026-12-18: Kit created: CLAUDE.md, rules, skills, agents, hooks, phase files, feature map.
