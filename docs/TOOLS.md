# Third-party tools used with Claude Code

Vetted on 2026-12-18 with NVIDIA SkillSpector v2.14.0 (`skillspector scan <path> --no-llm`, static analysis only) plus a manual read of every flagged line. A scan is a screen, not proof. Re-run `scripts/vet-tools.ps1` before upgrading any of them.

## graphify (code graph for Claude)
- Official: github.com/Graphify-Labs/graphify, PyPI package `graphifyy` (two y's; other `graphify*` packages are not the same project). Apache-2.0.
- Install: `uv tool install graphifyy`, then `graphify install`, then `/graphify .` in Claude Code.
- Scan: hooks SAFE (0). SKILL.md scored CRITICAL (14 findings); read by hand, all false positives (cache cleanup `rm -f graphify-out/.graphify_*.json`, "without warning" in its own prompt text, unpinned `uv tool run`).
- Notes: code is parsed locally (tree-sitter); the semantic pass uses your own Claude session. Query log at `~/.cache/graphify-queries.log` (turn off with `GRAPHIFY_QUERY_LOG_DISABLE=1`). Respect `.graphifyignore` (already in this repo).
- Verdict: acceptable. Pin the version.
- In this repo (2026-12-22, v0.9.131): code-only graph in `graphify-out/` (not committed), built with `graphify update .` and rebuilt by git hooks (`graphify hook install`; remove the `graphify-out` line it adds to `.gitattributes`, keeping the rest of that file). If `graphify` is not on PATH, it is at `~/.local/bin/graphify.exe`. Docs are not in the graph.

## RTK — Rust Token Killer (shrinks command output)
- Official: github.com/rtk-ai/rtk. Main binary Apache-2.0; the optional `rtk-proxy` daemon and compression engine are BUSL-1.1.
- Install on Windows: `winget install rtk-ai.rtk`; check with `rtk gain`. Do NOT use `cargo install rtk` (a different crate).
- Claude hook only: `rtk init -g --agent claude --hook-only`; check with `rtk init --show`.
- Decline the proxy daemon. Telemetry is off by default; leave it off (`rtk telemetry disable`).
- Scan: plugin SAFE (0). hooks/ scored CRITICAL (43 findings), almost all in test files and adapters for other agents (a test string `rm -rf /` is deliberate). Only `claude/rtk-rewrite.sh` matters for Claude Code.
- Verdict: acceptable with hook-only, no proxy, no telemetry. Need raw output? `rtk bypass <cmd>`.

## ponytail (keep code minimal)
- Official: github.com/DietrichGebert/ponytail, MIT, npm `@dietrichgebert/ponytail`.
- Install in Claude Code: `/plugin marketplace add DietrichGebert/ponytail`, then as a separate prompt `/plugin install ponytail@ponytail`. Needs `node` on PATH for two lifecycle hooks.
- Scan: skills SAFE (0). hooks MEDIUM (39): one regex `.exec` false positive, one 0o666 file mode (minor). The optional "band" webhook sends only if you configure `webhookUrl`; leave it unset.
- Verdict: acceptable.

## Not installed on purpose
Anything that proxies traffic to the model API, and any skill that has not been scanned.
