# Prompt: Phase 0 — Spikes

Paste this as your first message in a fresh Claude Code session (after the master prompt, or in a continued session).

---

Phase 0 — Spikes. Run `/phase-kickoff 0`. Then do S1 (pen pressure from the Huion HS64 inside an egui window; measure latency) and S2 (write highlight, ink and free-text annotations with pdfium-render and open the result in SumatraPDF and a browser). Use the spike-runner subagent for each. End with one ADR per spike: go / change plan / stop. Also test the same canvas with a mouse and a trackpad as a fallback. Do not start phase 1.

Gate to reach before stopping: Both spikes have a written finding in docs/spikes/ and a go / change-plan decision recorded as an ADR.

Rules: work one task at a time; plan first for anything touching more than one crate; stop and ask if the plan or acceptance criteria need to change; end the session with `/phase-review 0` only when all tasks are done, otherwise update `docs/STATUS.md` and stop at a clean commit.
