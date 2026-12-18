# Start here (owner)

1. Open PowerShell in this folder and start Claude Code: `claude`.
2. Paste the contents of `docs/prompts/00-first-run.md`. Claude Code moves the hidden `.claude`, `.github` and `.mcp.json` into place (approve the command), then asks you to restart: `/exit`, then `claude` again.
3. In the restarted session paste `docs/prompts/00-master.md`. It runs the `bootstrap` skill: checks your tools, vets and installs graphify, RTK and ponytail (it will ask you to type two `/plugin` commands and, if needed, `! gh auth login`), reads the design files, and makes the first commit. It offers to create the GitHub repo at the end.
4. When it stops, paste `docs/prompts/phase-0.md`. Repeat for each phase; each ends with `/phase-review N`.
5. Glance at `docs/STATUS.md` any time to see where it is, and `docs/FEATURE_MAP.md` for the maps.

Fill in your name in `LICENSE` before publishing (Claude Code will ask).
