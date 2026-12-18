---
name: bootstrap
description: First-session setup: check prerequisites, install and vet graphify, RTK and ponytail, read the design assets, initialise git, and optionally publish the repo. Run once at the very start.
disable-model-invocation: true
---
Do these in order. Report each as done / needs the owner / skipped. Explain any command before running it.

1. Prerequisites (Windows): `git`, `rustc`/`cargo` (MSVC toolchain, via rustup), `python`, `uv` (`winget install astral-sh.uv`), `node`, `gh`. List what is missing with the install command; install only with the owner's yes.
2. `git init -b main` if needed; set nothing in global git config. Check `git config user.name` and `user.email` exist; if not, ask the owner and set them for this repo only.
3. Pdfium: run `scripts/get-pdfium.ps1` (downloads from bblanchon/pdfium-binaries).
4. Tools, each through the `vet-tool` skill first, then install, details in `docs/TOOLS.md`:
   - graphify: `uv tool install graphifyy` then `graphify install`; build the graph later, after the crates exist.
   - RTK: `winget install rtk-ai.rtk`, then `rtk init -g --agent claude --hook-only`. Decline the proxy daemon and telemetry. Verify with `rtk gain` and `rtk init --show`.
   - ponytail: needs plugin commands that only the owner can type. Tell the owner to enter, as two separate prompts: `/plugin marketplace add DietrichGebert/ponytail` and `/plugin install ponytail@ponytail`.
5. Read `design/README.md`, view `design/looks/*.png` and a few `design/frames/*.jpg` so you know the intended look.
6. Read `docs/NOTION.md`; if the Notion MCP server is connected, fetch the project page to confirm access (read only).
7. First commit using the `commit` skill: `chore: initial project kit`.
8. Ask whether to run `publish-repo` now or later. Then summarise and stop; the owner will paste the Phase 0 prompt.
