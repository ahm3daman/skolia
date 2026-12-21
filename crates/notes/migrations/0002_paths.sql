-- Last-seen location of each document, for quick open.
ALTER TABLE positions ADD COLUMN path TEXT;
