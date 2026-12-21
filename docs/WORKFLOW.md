# Efficient workflow

## Lessons from Phases 0 and 1
The rules that follow from these are in `CLAUDE.md` ("How to work"), the phase skills and `rust-reviewer`.

| What happened | Change |
|---|---|
| `check.ps1` exited 0 even when a step failed, and skipped the Pdfium tests | Fixed: stops on the first failure, runs all tests |
| No test corpus; test PDFs were rebuilt by hand again and again | Kickoff makes the phase's corpus first |
| GUI driving was slow and unreliable (focus, simulated wheel and pinch not arriving) | Unit-test the logic; one GUI check per task; owner checks feel and gestures |
| Flicker and missing pinch zoom surfaced only when the owner tried the app | Ask for the owner's hands-on check early, not at the phase end |
| The WAL storage rule was missed until the phase review | Edit with Edit/Write so path rules load; review checks each rule |
| `STATUS.md` (loaded into every session) grew into long paragraphs | One line per entry; old entries in `STATUS-history.md` |
| One long session covering nine features had to be summarised part-way | One session per feature |
| Timing and frame logging were added and removed by hand three times | Proposed, not built: keep an env-switched frame log and a timing test in the code |

Worth keeping: the `rust-reviewer` pass found a real blocker or data-affecting bug in most features.

## Open: model routing
`advisorModel` is in `.claude/settings.json`, and the advisor tool is due to be switched off on 5 January 2027. Moving to a single model is the owner's decision; nothing here changes it.

## Model routing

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
