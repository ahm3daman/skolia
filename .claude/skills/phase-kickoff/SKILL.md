---
name: phase-kickoff
description: Start a phase. Reads the phase file, checks the previous gate, proposes a task order and waits for approval.
argument-hint: "<phase number>"
disable-model-invocation: true
model: opus
---
Kick off phase $ARGUMENTS.

1. Read `docs/STATUS.md`, `docs/phases/phase-$ARGUMENTS.md`, `docs/ARCHITECTURE.md` and the ADRs.
2. If $ARGUMENTS > 0, confirm the previous phase's gate in its file is met; if not, stop and say what is missing.
3. Use graphify (if installed) to see which crates the phase touches.
4. Produce a plan: ordered tasks (feature ids), per task the crates touched, the test that proves it, and risks. Keep it under one page.
5. The plan also lists, ahead of the features:
   - the `tests/corpus/` files the phase needs (make them first with the `pdf-corpus` skill, not ad hoc per test);
   - the `.claude/rules/` files that apply to the crates touched;
   - any touched file over ~400 lines, to be split before features are added to it;
   - what only the owner can check (hardware, gestures, feel, real documents), and after which task to ask, early rather than at the phase end.
6. Stop and ask for approval. Do not write code before approval.
7. After approval, create tasks in the task list and start the first one.
