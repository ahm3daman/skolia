# Notion access (for Claude Code)

Connected through `.mcp.json` (Notion MCP; the owner approves it and signs in once). Use it for reading the plan and logging progress, with the `notion-sync` skill. Do not create, delete or link items without asking the owner first.

- Project page "PDF viewer and editor (Rust)": page id `439c64960afe81ba84d1c090db6bd784` (decisions, phases, log, links). Holds the same plan as `docs/`.
- Data sources (Work Space): Tasks `434c6496-0afe-81df-bcde-000b9fe89c4c`, Projects `437c6496-0afe-81d5-9a7f-000b9c59ca97`. Idea Space: Ideas `434c6496-0afe-81ee-b154-000b0ce889b0`, Inbox `434c6496-0afe-8169-a9d4-000b47d26392`.
- The project has about 40 tasks named like "1 · ...", "4 · ...": the number is the phase. A task is set to Done only when its feature is done in `docs/features.json`. The project itself stays Active until the whole app is made.
- Rules from the owner: file ideas only when asked; ask before creating links between items and explain why first.
- The design looks, demos and feature map that Notion links to (claude.ai artifacts) are private and not readable from here; their content is in `design/` instead.
