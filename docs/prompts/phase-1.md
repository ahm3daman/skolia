# Prompt: Phase 1 — Core viewer

Paste this as your first message in a fresh Claude Code session (after the master prompt, or in a continued session).

---

Phase 1 — Core viewer. Run `/phase-kickoff 1`. Set up the workspace crates from docs/ARCHITECTURE.md first (engine, app, keymap stub, empty others), CI must be green, then build tasks F1.x in order. Add corpus PDFs with the pdf-corpus skill. Performance budgets are in .claude/rules/performance.md; record measurements in each commit.

Gate to reach before stopping: A 500-page paper opens in under 1 s, scrolls smoothly at 60 fps on your laptop, and reopens where you left it.

Rules: work one task at a time; plan first for anything touching more than one crate; stop and ask if the plan or acceptance criteria need to change; end the session with `/phase-review 1` only when all tasks are done, otherwise update `docs/STATUS.md` and stop at a clean commit.
