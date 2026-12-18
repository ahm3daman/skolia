---
name: publish-repo
description: Create the public GitHub repository so that only the owner can write to it, push the history, and lock down the settings. Run once, when the owner asks.
disable-model-invocation: true
---
Goal: a public GitHub repo `skolia` where only the owner can push or merge, everyone else can clone, fork, build and download releases, and the whole commit history is visible.

1. Preconditions, check each and stop with a plain explanation if one fails:
   - `git --version`, `gh --version` (if missing: tell the owner to run `winget install GitHub.cli`).
   - `gh auth status`. If not logged in, tell the owner to run `gh auth login` themselves in a terminal (in the Claude desktop app: the Terminal pane, Ctrl+`; in the CLI: type `! gh auth login`). It is interactive; you cannot do it. Never ask for or handle tokens or passwords.
   - Working tree is clean and tests pass.
2. Confirm with the owner: repo name (default `skolia`), public vs private, licence (`LICENSE` is the owner's own free-use, no-redistribution licence; replace `<YOUR NAME>` with the owner's real name first, ask for it). Explain once: a public GitHub repo can always be forked by GitHub users under GitHub's terms; if that is not acceptable, use `-Private` or publish only release zips.
3. Run `powershell -File scripts/publish-repo.ps1 -Name <name>` (add `-Private` if asked). It creates the repo, pushes, protects `main` and `v*` tags from force-push and deletion, turns off wiki and projects, makes fork workflows need approval, and sets read-only default workflow permissions.
4. Verify and report: `gh repo view --json visibility,url`, `gh api repos/<owner>/<name>/collaborators --jq '.[].login'` (must list only the owner), `gh api repos/<owner>/<name>/rulesets --jq '.[].name'`.
5. Remind the owner to turn on two-factor authentication on GitHub and to check Settings > Collaborators.
Never push to any other remote, never use `--force`, never change the owner's global git config.
