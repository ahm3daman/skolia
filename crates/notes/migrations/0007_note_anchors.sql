-- What a side note is tied to (F4.2): the words quoted from a selection and the box round them
-- in the engine's page points. A note on the page as a whole has neither.
ALTER TABLE notes ADD COLUMN quote TEXT NOT NULL DEFAULT '';
ALTER TABLE notes ADD COLUMN "left" REAL;
ALTER TABLE notes ADD COLUMN bottom REAL;
ALTER TABLE notes ADD COLUMN "right" REAL;
ALTER TABLE notes ADD COLUMN top REAL;
