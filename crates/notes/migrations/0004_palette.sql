-- The highlight colours, in key order (1-9). `color` is 0xRRGGBB.
CREATE TABLE palette (
    slot INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    color INTEGER NOT NULL
);
