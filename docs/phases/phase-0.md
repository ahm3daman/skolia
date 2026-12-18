# Phase 0 — Spikes

**Goal:** Prove the two risky parts before building on them.

**Phase gate (all must be true before the next phase):** Both spikes have a written finding in docs/spikes/ and a go / change-plan decision recorded as an ADR.

## Tasks (in order)

### S1 · Pen pressure spike (egui window + Windows pointer events)
- Done when: A test window draws strokes whose width follows Huion pressure; latency feels immediate; barrel button detected.
- Status: planned

### S2 · Pdfium round-trip spike (open, highlight, save)
- Done when: Add a highlight with pdfium-render, save, and see it in Acrobat/SumatraPDF and a browser.
- Status: planned

## Notes for Claude

- Timebox each spike to one or two sessions. Use the `spike` skill.
- S1 (also test mouse and trackpad as a fallback): try `eframe` first; if egui does not expose pen pressure, read WM_POINTER messages through the `windows` crate (GetPointerPenInfo) on the eframe window handle. Record what works.
- S2: use `pdfium-render`; check highlight (Highlight annot with QuadPoints), ink (Ink annot) and text (FreeText). Open the result in Acrobat/SumatraPDF and a browser.
- If either spike fails, stop and write an ADR proposing the change (e.g. different UI toolkit or engine) instead of working around it.

## End of phase
- Run the `phase-review` skill: demo checklist, review, ADRs, feature map, Notion sync.
