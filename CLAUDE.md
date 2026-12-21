# Skolia — native PDF reader and notebook (Rust, Windows)

A fast, local PDF reader and annotator that replaces Adobe Acrobat for reading papers and books:
highlights, pen ink (Huion HS64 with pressure), comments, side notes and a big handwriting notebook,
a library, and research tools such as reference previews, OCR for scans and equation-to-LaTeX.
Fully offline. Windows 10/11 first.

## Where things are
- Plan and status: @docs/STATUS.md (current phase and next task; read it first)
- Phases and acceptance criteria: `docs/phases/phase-N.md`
- Feature map (keep it current): `docs/FEATURE_MAP.md`
- Architecture and crate boundaries: @docs/ARCHITECTURE.md
- Decisions (ADRs): `docs/adr/` — never contradict an accepted ADR without writing a new one
- Spike findings: `docs/spikes/`

## Stack (decided, see ADR-0001)
- Rust stable, Cargo workspace under `crates/`
- UI: egui/eframe (wgpu backend)
- PDF engine: Pdfium through `pdfium-render`, DLL bundled in `vendor/pdfium/` (not committed; `scripts/get-pdfium.ps1`)
- Storage: SQLite through `rusqlite` (library, notes, raw ink, marks, reading positions), keyed by file hash
- Pen: Windows pointer events (Windows Ink on in the Huion driver) for pressure, tilt and barrel button
- OCR: Windows.Media.Ocr through the `windows` crate; Tesseract as fallback
- Equation to LaTeX: small ONNX image-to-LaTeX model through `ort`, run on CPU

## Commands
- Build: `cargo build --workspace`
- Run: `cargo run -p app -- <file.pdf>`
- Test: `cargo test --workspace` (use `cargo nextest run` if installed)
- Lint: `cargo clippy --workspace --all-targets -- -D warnings`
- Format: `cargo fmt --all` (a hook formats every .rs file you edit)

## How to work in this repo
1. Start every task from `docs/STATUS.md` and the phase file. One task at a time.
2. Plan first (plan mode) for anything touching more than one crate. Show the plan, then build.
3. Write or update tests in the same change. PDFs for tests live in `tests/corpus/` (see the `pdf-corpus` skill).
4. Before saying a task is done: `scripts/check.ps1` passes (fmt, clippy with no warnings, all tests) and the phase's acceptance check for that task is met.
5. Ask the `rust-reviewer` subagent to review the diff before committing anything non-trivial. One pass; re-review only a fix to a blocker.
6. Update `docs/FEATURE_MAP.md` (status of the feature) and `docs/STATUS.md` (next task). Use the `feature-map` skill. A STATUS log entry is one line under 200 characters and a feature note two or three sentences; detail goes in the commit message.
7. Commit small, with messages like `phase2: selection handles (#task)`.
8. Change files with the Edit and Write tools, not by script: the format hook and the path rules in `.claude/rules/` only fire for those.
9. Put behaviour in pure functions with unit tests. Drive the GUI once per task, for what tests cannot see; hand feel and gestures (touchpad, pen) to the owner with a short checklist and a release build.
10. Start a new session for each feature or phase step; `docs/STATUS.md` carries the context.

## Hard rules
- Never edit or delete the user's original PDFs during tests; work on copies in a temp dir.
- Annotations must be standard PDF annotations that open correctly in other readers (Acrobat, SumatraPDF, browsers).
- No network calls from the app. Everything works offline.
- No `unwrap()`/`expect()` in non-test code paths that handle files or user input; return errors.
- Keep the UI thread free: rendering, OCR, search and model inference run on worker threads.
- Do not add a dependency without saying why in the commit message; prefer well-maintained crates.
- Do not change the phase plan or acceptance criteria on your own; propose the change and ask.

## Tools in this setup
- graphify: for "where is X / what calls Y / how does this span files", query the graph (`/graphify query ...`) before grepping.
- RTK compresses command output through a hook; if you need raw output, use `rtk bypass <cmd>`.
- Ponytail: keep changes minimal; no speculative abstractions.

## Design and Notion
- Look and feel: read `design/README.md`; mockups in `design/looks/`, stills in `design/frames/`. The app name is Skolia. The mockups, videos, stills and feature-map page under `design/` still say "My Shelf" (old placeholder); read that as Skolia (see `.claude/rules/name-is-skolia.md`).
- Notion: `docs/NOTION.md`. Read-only unless the owner asks; never create or link items unasked.
- First session ever? Run the `bootstrap` skill.

## Git and GitHub
- The repository is public history; owner is the only writer. Commit small and often with the `commit` skill (Conventional Commits).
- Never push, tag, force-push or rewrite pushed history; ask the owner. Tags `phase-N-done` mark finished phases.
- Never commit: PDFs from outside `tests/corpus/`, `vendor/`, `*.dll`, model files, `CLAUDE.local.md`, secrets.
- App name is a placeholder; see `docs/NAMING.md`. Use `scripts/rename_project.py` to rename, never by hand.
- Licence: proprietary free-use (see `LICENSE`), not MIT. In `Cargo.toml` use `license-file = "LICENSE"` and `publish = false`; add no open-source licence headers. Keep `THIRD_PARTY_LICENSES.md` current (cargo-about) and ship it in release zips.

## Model routing (saves usage)
- Main model is Sonnet (set in `.claude/settings.json`); `advisorModel` is Opus. Call the advisor for: choosing an approach, an error that repeats, and a final check before saying a phase is done. Do not call it for edits, searches, renames or running tests.
- `phase-kickoff` and `phase-review` run on Opus. Subagents: `rust-reviewer`, `ui-critic`, `spike-runner` on Sonnet; `pdf-compat-tester` on Haiku. Pure search or file-reading subagents should use Haiku.
- Details and caveats: `docs/WORKFLOW.md`.
