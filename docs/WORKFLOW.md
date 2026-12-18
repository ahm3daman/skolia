# Efficient workflow: model routing

Based on a reel the owner shared (Sonnet as the main model, Opus as advisor for the hard parts, Haiku for small subagent jobs). Checked against the Claude Code docs on 2026-12-18; the reel's settings are real.

## Setup (already in `.claude/settings.json`)
- `"model": "sonnet"` — Sonnet writes and runs the code.
- `"advisorModel": "opus"` — the experimental advisor tool: Sonnet can ask Opus at key moments. `/advisor` shows or changes it; `/advisor off` turns it off. The advisor must be at least as capable as the main model; if Claude Code prints "advisor will not activate", pick another pairing with `/advisor`.
- Subagent models are set in each agent's `model:` line (Haiku for read-only checking jobs, Sonnet for reviewers). `CLAUDE_CODE_SUBAGENT_MODEL` plus `CLAUDE_CODE_SUBAGENT_MODEL_FORCE=1` can force one model on all subagents if you want to cut cost further.
- Phase planning and phase review are skills pinned to Opus.

## What to expect
- It usually stretches your usage, but it is not guaranteed: a commenter notes Sonnet can use more tokens per task, and the docs say the advisor "may use more tokens". Check `/usage` after a day and adjust.
- Combined with RTK (shorter command output) and graphify (fewer file reads) this is the cheapest setup that still puts the strongest model on planning and review.
- Prompts are cached per model, so avoid switching models mid-task; start a new task when you change.
