-- Reading position per document. Never edit an applied migration; add a new numbered file instead.
CREATE TABLE IF NOT EXISTS positions (
    doc_hash TEXT PRIMARY KEY,
    page INTEGER NOT NULL,
    zoom REAL NOT NULL,
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);
