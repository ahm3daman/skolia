-- The editable source of the ink, of which the PDF holds an export (ADR-0010). `status` is 0
-- not yet in the file, 1 in it, 2 erased and still to be taken out.
CREATE TABLE ink (
    id TEXT PRIMARY KEY,
    doc_hash TEXT NOT NULL,
    page INTEGER NOT NULL,
    kind INTEGER NOT NULL,
    color INTEGER NOT NULL,
    width REAL NOT NULL,
    opacity REAL NOT NULL,
    curve REAL NOT NULL,
    samples BLOB NOT NULL,
    status INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX ink_by_doc ON ink (doc_hash);
-- A save about to replace a file, so that a crash before its rows are moved can be made good.
CREATE TABLE moves (
    old_hash TEXT PRIMARY KEY,
    new_hash TEXT NOT NULL
);
