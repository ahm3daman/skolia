# Phase 5 — Reading tools

**Goal:** Previews, marks, OCR, equation-to-LaTeX and other research helpers.

**Phase gate (all must be true before the next phase):** A scanned book becomes searchable; a boxed equation returns usable LaTeX in under 1 s on CPU.

## Tasks (in order)

### F5.1 · Hover previews of references, equations and figures
- Done when: Hover or right-click a link shows the target in a card without moving.
- Status: planned

### F5.2 · Marks (M + letter, ' + letter)
- Done when: Set and jump to lettered marks across the document.
- Status: planned

### F5.3 · Right-click search (arXiv, Scholar, Wikipedia)
- Done when: Selection context menu opens the search in the default browser.
- Status: planned

### F5.4 · Split view
- Done when: Two places in one PDF (or two PDFs) side by side, each with its own position.
- Status: planned

### F5.5 · Reading ruler
- Done when: A band follows the current line and dims the rest; keyboard and pen friendly.
- Status: planned

### F5.6 · OCR for scanned PDFs
- Done when: Invisible text layer added via Windows OCR (Tesseract fallback); scans become selectable and searchable.
- Status: planned

### F5.7 · Equation to LaTeX
- Done when: Box an equation, Ctrl Shift L, LaTeX on the clipboard from a local ONNX model; works on scans.
- Status: planned

## Notes for Claude

- OCR and model inference run on a worker pool with progress and cancel.
- Equation-to-LaTeX: start with an existing small ONNX model (e.g. TeXlet or similar); keep it swappable behind a trait; ship the model in vendor/models (not committed).
- Right-click search only opens the system browser; the app itself makes no network calls.

## End of phase
- Run the `phase-review` skill: demo checklist, review, ADRs, feature map, Notion sync.
