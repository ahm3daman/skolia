# Skolia

A fast, offline, native PDF reader and notebook for Windows, written in Rust. Highlights, comments and pen ink saved as standard PDF annotations, side notes and a big handwriting notebook linked to each PDF, a library, OCR for scans, equation-to-LaTeX, and four switchable looks (Paper Desk, Night Lab, Sketchbook, Focus) in light and dark.

Status: in development. See `docs/STATUS.md` and `docs/FEATURE_MAP.md`.

## Use it (once releases exist)
1. Open the Releases page of this repository and download the latest `*-windows-x64.zip`.
2. Unzip anywhere and run `skolia.exe`. `pdfium.dll` must stay next to it.

## Build from source
Needs Windows 10/11, [Rust](https://rustup.rs) (stable, MSVC toolchain) and Git.
```powershell
git clone <this repository>
cd skolia
powershell -File scripts/get-pdfium.ps1
cargo run --release -p app -- path\to\file.pdf
```

## See the history
Every change is a commit. `git log --oneline --graph --decorate`, `git log -p -- <file>`, `git show <commit>`, or the Commits page on GitHub. Tags `phase-N-done` mark the end of each phase.

## Licence and who can change this repository
Free to download, build and use for yourself; not free to redistribute or sell (see `LICENSE`). Only the owner can change this repository. You can read, clone and build it; see `CONTRIBUTING.md`.

---

## Building it with Claude Code (for the owner)

### One-time setup
1. Install: Git, Rust, Claude Code. Run `scripts/get-pdfium.ps1`.
2. Optional tools, already vetted (read `docs/TOOLS.md` first): graphify, RTK (hook only), ponytail.
3. Copy `CLAUDE.local.md.example` to `CLAUDE.local.md` for personal notes (git-ignored).
4. Start Claude Code in this folder. Approve the project's `.mcp.json` (Notion) only if you want progress logged there.
5. Publish: `powershell -File scripts/publish-repo.ps1 -Name <repo-name>` (creates the GitHub repo, no other writers, protects `main` and release tags).

### The loop for every phase
1. `/phase-kickoff N` — reads the phase file, checks the previous gate, proposes a task order. Approve it.
2. Work task by task. Each task: plan, tests and code, the format hook runs itself, `rust-reviewer` checks the diff, `/feature-map <id> done <evidence>`, `/commit`.
3. `/phase-review N` — runs every check, writes `docs/reviews/phase-N.md`, tags the phase if it passes.
4. `/notion-sync` — logs progress to Notion (optional). `/release` when you want a download.

Ready-made first messages for each phase are in `docs/prompts/`. Paste `00-master.md` into the first session; then the phase prompt.

### What is in the box
- `CLAUDE.md` short project brief (loaded every session); `CLAUDE.local.md` yours.
- `.claude/rules/` path-scoped rules (load only when matching files are touched).
- `.claude/skills/` bootstrap, vet-tool, publish-repo, spike, phase-kickoff, phase-review, feature-map, pdf-corpus, annotation-roundtrip, egui-ui, notion-sync, adr, commit, release. (Skills replace the old `commands/` folder.)
- `.claude/agents/` rust-reviewer, ui-critic, pdf-compat-tester, spike-runner.
- `.claude/settings.json` permissions and the format hook; `.mcp.json` Notion.
- `docs/WORKFLOW.md` model routing (Sonnet main, Opus advisor, Haiku subagents).
- `docs/` plan, phases, feature map, architecture, ADRs, tool vetting, naming.

### Rename the app
`python scripts/rename_project.py "Scholiast" scholiast`, then review with `git diff`.
