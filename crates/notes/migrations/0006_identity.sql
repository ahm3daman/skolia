-- ADR-0012. Identical copies may each hold a stroke of the same name, so ink is keyed by both.
CREATE TABLE ink_by_key (
    id TEXT NOT NULL,
    doc_hash TEXT NOT NULL,
    page INTEGER NOT NULL,
    kind INTEGER NOT NULL,
    color INTEGER NOT NULL,
    width REAL NOT NULL,
    opacity REAL NOT NULL,
    curve REAL NOT NULL,
    samples BLOB NOT NULL,
    status INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (doc_hash, id)
);
-- In rowid order: strokes are read back in the order drawn.
INSERT INTO ink_by_key
    SELECT id, doc_hash, page, kind, color, width, opacity, curve, samples, status
    FROM ink ORDER BY rowid;
DROP TABLE ink;
ALTER TABLE ink_by_key RENAME TO ink;

-- Every path seen, with the content it had. Windows paths ignore case.
CREATE TABLE files (
    path TEXT PRIMARY KEY COLLATE NOCASE,
    doc_hash TEXT NOT NULL
);
INSERT OR REPLACE INTO files
    SELECT path, doc_hash FROM positions WHERE path IS NOT NULL ORDER BY updated_at;

-- Paths whose content another program changed, until the reader says whether the notes of the
-- old content belong to the new one.
CREATE TABLE asks (
    path TEXT PRIMARY KEY COLLATE NOCASE,
    old_hash TEXT NOT NULL
);

-- Two copies of one file may each have a save cut short.
CREATE TABLE moves_by_both (
    old_hash TEXT NOT NULL,
    new_hash TEXT NOT NULL,
    PRIMARY KEY (old_hash, new_hash)
);
INSERT INTO moves_by_both SELECT old_hash, new_hash FROM moves;
DROP TABLE moves;
ALTER TABLE moves_by_both RENAME TO moves;

-- Side notes; F4.2 adds what they are tied to.
CREATE TABLE notes (
    doc_hash TEXT NOT NULL,
    id TEXT NOT NULL,
    page INTEGER NOT NULL,
    body TEXT NOT NULL,
    PRIMARY KEY (doc_hash, id)
);
