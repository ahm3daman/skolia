# Prompt: Phase 2 — Annotations

Paste this as your first message in a fresh Claude Code session (after the master prompt, or in a continued session).

---

Phase 2 — Annotations. Run `/phase-kickoff 2`. Build selection (with the plus handle to extend), highlights in four colours, comments, text boxes and area highlight, all through crates/annot and the annotation-roundtrip skill. Finish by running pdf-compat-tester.

Gate to reach before stopping: Highlights, comments and text boxes made here open correctly in Acrobat or SumatraPDF, and survive a save/close/reopen.

Rules: work one task at a time; plan first for anything touching more than one crate; stop and ask if the plan or acceptance criteria need to change; end the session with `/phase-review 2` only when all tasks are done, otherwise update `docs/STATUS.md` and stop at a clean commit.
