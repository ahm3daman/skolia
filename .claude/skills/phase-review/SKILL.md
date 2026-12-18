---
name: phase-review
description: Check a phase against its gate and decide if the next phase may start. Use when all tasks of a phase look done.
argument-hint: "<phase number>"
disable-model-invocation: true
model: opus
---
Review phase $ARGUMENTS against its gate.

1. Run `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` and the ignored tests.
2. For every feature id in `docs/phases/phase-$ARGUMENTS.md`, check the "done when" line with evidence (test name, measurement, screenshot). Evidence you did not produce this session does not count.
3. Run the `rust-reviewer` subagent over the whole phase's diff (`git diff <phase-start-tag>..HEAD`).
4. Write `docs/reviews/phase-$ARGUMENTS.md`: what passed, what failed, what was skipped and why.
5. Only if everything passes: tag `phase-$ARGUMENTS-done` (ask first), update `docs/STATUS.md` and the feature map.
