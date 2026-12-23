-- F4.6: what the library shows of a document: the PDF's own title, and the folder and tags the
-- reader gave it (labels only; files are never moved).
CREATE TABLE library (
    doc_hash TEXT PRIMARY KEY,
    title TEXT NOT NULL DEFAULT '',
    folder TEXT NOT NULL DEFAULT '',
    tags TEXT NOT NULL DEFAULT ''
);
