-- F4.5: a colour and tags on side notes, and the filter each document was left with.
ALTER TABLE notes ADD COLUMN color INTEGER;
ALTER TABLE notes ADD COLUMN tags TEXT NOT NULL DEFAULT '';
CREATE TABLE note_filters (
    doc_hash TEXT PRIMARY KEY,
    color INTEGER,
    tag TEXT NOT NULL,
    page INTEGER
);
