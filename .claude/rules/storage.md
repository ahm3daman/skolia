---
paths:
  - "crates/notes/**/*.rs"
---
# Storage (SQLite)
- One database in the app data folder (`%APPDATA%/Skolia/skolia.db`). Migrations are numbered SQL files in `crates/notes/migrations/`; never edit an applied migration.
- Documents are keyed by content hash (see phase 4 notes), not by path; paths are just the last-seen location.
- All writes in transactions; WAL mode on.
- Notes, raw ink, marks, reading positions, library folders and tags live here. Annotations that belong in the PDF do not.
