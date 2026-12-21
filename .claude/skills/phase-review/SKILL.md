---
name: phase-review
description: Check a phase against its gate and decide if the next phase may start. Use when all tasks of a phase look done.
argument-hint: "<phase number>"
disable-model-invocation: true
model: opus
---
Review phase $ARGUMENTS against its gate.

1. Run `scripts/check.ps1` (fmt, clippy, every test including the ignored ones).
2. At the start, ask the owner for what only they can provide (a real document, a hardware or feel check). Do not sign off a gate on generated files alone.
3. For every feature id in `docs/phases/phase-$ARGUMENTS.md`, check the "done when" line with evidence (test name, measurement, screenshot). Evidence you did not produce this session does not count.
4. Check each rule in `.claude/rules/` against the code (rules loaded only on file reads get missed).
5. Run the `rust-reviewer` subagent over the whole phase's diff (`git diff <phase-start-tag>..HEAD`). Give it the list from `git diff --stat` and require it to name every file as read.
6. Write `docs/reviews/phase-$ARGUMENTS.md`, about one page: what passed, what failed, what was skipped and why.
5. Only if everything passes: tag `phase-$ARGUMENTS-done` (ask first), update `docs/STATUS.md` and the feature map.
