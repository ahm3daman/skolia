---
name: vet-tool
description: Security-scan a third-party skill, plugin or tool with NVIDIA SkillSpector before installing it. Use before installing anything that adds skills, hooks, plugins or MCP servers.
argument-hint: "<git url or package> [subpath]"
disable-model-invocation: true
---
Vet: $ARGUMENTS

1. Clone the source into a fresh temp directory (never inside this repo). Only the official repo named by the user or in `docs/TOOLS.md`; check the owner and package name carefully (typosquats exist).
2. `pip install --user skillspector` if missing, then `skillspector scan <dir> --no-llm --format json --output <tmp>/report.json` on skills, hooks and plugin folders separately.
3. Read every finding at the flagged line. Classify as real risk, false positive, or test-file noise. Look especially for: network calls to unexpected hosts, reading credentials or env vars, writing outside the project, `curl | sh`, obfuscation, hooks that run on every tool call.
4. Report to the owner in a short list: verdict (install / install with limits / do not install), the limits, the exact install command, and the pinned version. A scan is a screen, not proof.
5. Install only after the owner says yes. Record the result in `docs/TOOLS.md`.
