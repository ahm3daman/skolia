-- The reader's own quarter turns (clockwise) of single pages. The PDF is not changed.
CREATE TABLE rotations (
    doc_hash TEXT NOT NULL,
    page INTEGER NOT NULL,
    quarter_turns INTEGER NOT NULL,
    PRIMARY KEY (doc_hash, page)
);
