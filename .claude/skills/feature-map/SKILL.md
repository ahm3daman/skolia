---
name: feature-map
description: Update the feature map and status when a feature's state changes. Use after finishing, starting or blocking any feature id (S1, F2.3, ...).
argument-hint: "<feature id> <todo|doing|done|blocked> [note]"
---
Set feature $ARGUMENTS.

1. Edit `docs/features.json`: set `status` (and `note`) for that id. This file is the source of truth.
2. Run `python scripts/render_feature_map.py` to regenerate `docs/FEATURE_MAP.md`.
3. Update the "next task" in `docs/STATUS.md` (first `todo` feature of the current phase).
4. Never mark `done` without evidence: the test or measurement that proves the "done when" line. Put it in the note.
5. If the Notion connector is available, offer to run `notion-sync`.
