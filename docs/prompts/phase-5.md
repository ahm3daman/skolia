# Prompt: Phase 5 — Reading tools

Paste this as your first message in a fresh Claude Code session (after the master prompt, or in a continued session).

---

Phase 5 — Reading tools. Run `/phase-kickoff 5`. Build OCR for scans, equation-to-LaTeX by hotkey (swappable model behind a trait), reference preview, marks and search helpers. All long work runs on workers with progress and cancel.

Gate to reach before stopping: A scanned book becomes searchable; a boxed equation returns usable LaTeX in under 1 s on CPU.

Rules: work one task at a time; plan first for anything touching more than one crate; stop and ask if the plan or acceptance criteria need to change; end the session with `/phase-review 5` only when all tasks are done, otherwise update `docs/STATUS.md` and stop at a clean commit.
