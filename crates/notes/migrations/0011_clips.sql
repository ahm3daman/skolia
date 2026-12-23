-- F4.7: pictures cut from a document's pages into its notebook, each with the place it came
-- from (ADR-0016). `x`, `y`, `width` and `height` are in notebook page points from its top left;
-- "left" to top is the source box in the engine's page points.
CREATE TABLE clips (
    doc_hash TEXT NOT NULL,
    id TEXT NOT NULL,
    page INTEGER NOT NULL,
    x REAL NOT NULL,
    y REAL NOT NULL,
    width REAL NOT NULL,
    height REAL NOT NULL,
    source_page INTEGER NOT NULL,
    "left" REAL NOT NULL,
    bottom REAL NOT NULL,
    "right" REAL NOT NULL,
    top REAL NOT NULL,
    png BLOB NOT NULL,
    PRIMARY KEY (doc_hash, id)
);
