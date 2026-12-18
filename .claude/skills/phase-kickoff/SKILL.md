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
5. Stop and ask for approval. Do not write code before approval.
6. After approval, create tasks in the task list and start the first one.
