-- F5.2: lettered marks. `x` and `y` are in the engine's page points, so a mark stays on its place
-- when the page is turned or zoomed in the view.
CREATE TABLE marks (
    doc_hash TEXT NOT NULL,
    letter TEXT NOT NULL,
    page INTEGER NOT NULL,
    x REAL NOT NULL,
    y REAL NOT NULL,
    PRIMARY KEY (doc_hash, letter)
);
