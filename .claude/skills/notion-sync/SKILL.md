---
name: notion-sync
description: Log progress to the project's Notion page and tasks. Use after a phase task or review finishes, when the Notion connector is available.
disable-model-invocation: true
---
Only if a Notion tool is available. Otherwise print the update as text.

1. Read `docs/features.json` and `docs/STATUS.md`.
2. In the Notion project page "PDF viewer and editor" (search by title), append a dated Log line: what finished, what is next.
3. For each feature whose status changed, update the matching task's Status. Do not create or link items without asking the user first.
4. Report what you changed in two lines.
