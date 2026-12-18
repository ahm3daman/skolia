# First run (paste this as the very first message, before anything else)

The project's hidden configuration folders could not be copied into place when this folder was prepared, so they are waiting in `_install/`.

1. If the folder `_install/` exists and `.claude/` does not, run `powershell -ExecutionPolicy Bypass -File install-dotfiles.ps1` from the project root. Show me the command first. It only moves `_install/dot-claude` to `.claude`, `_install/dot-github` to `.github` and `_install/dot-mcp.json` to `.mcp.json`.
2. Check that `.claude/settings.json`, `.claude/skills/bootstrap/SKILL.md` and `.mcp.json` now exist, and that `_install/` is gone.
3. Then tell me to exit and restart so the skills, rules and settings load: type `/exit`, then run `claude` again in the same folder.
Do nothing else in this session.
