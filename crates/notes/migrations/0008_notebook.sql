-- The notebook's paper style (F4.3). Its strokes are rows of `ink` (ADR-0013).
CREATE TABLE notebook (
    doc_hash TEXT PRIMARY KEY,
    paper INTEGER NOT NULL
);
