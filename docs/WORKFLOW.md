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

## Model routing
One main model, Sonnet (`"model": "sonnet"` in `.claude/settings.json`), with no advisor: the owner chose this on 2026-12-22, ahead of the advisor tool being switched off.

- Subagent models are set in each agent's `model:` line (Haiku for read-only checking jobs, Sonnet for reviewers). `CLAUDE_CODE_SUBAGENT_MODEL` plus `CLAUDE_CODE_SUBAGENT_MODEL_FORCE=1` can force one model on all subagents.
- The `phase-kickoff` and `phase-review` skills are still pinned to Opus.
- Prompts are cached per model, so avoid switching models mid-task.
