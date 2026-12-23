# ADR-0012: A document is known by a hash of its content, and data follows it

Status: accepted (2026-12-23, the F4.1 plan approved by the owner)

## Context
Notes, ink, positions and rotations must stay with a PDF through a rename or move and through
Skolia's own saves. The owner's rules: identical copies share them until one is changed, then each
keeps its own; a file another program saved asks once whether to bring its notes. The old key
(size, first and last MB) cannot tell large look-alikes apart, and moving rows to the new key on
every save took ink away from an unchanged copy.

## Options considered
- **Fast key, full hash only on collision**: a collision is only known by hashing the whole file, so
  every reopen would hash it anyway, with two kinds of key to keep.
- **Full hash for files over 2 MB** (the two ends already cover smaller ones): one kind of key, small
  files keep theirs; con, large files take longer to open and save.
- **An id written into the PDF**: survives anything; con, changes the user's file just by opening it,
  and copies share the id.

## Decision
- The key is SHA-256 of the size and the content: all of it for files over 2 MB; for smaller ones
  the first and last MB, which is the same key as before. Large files' old keys are moved over when
  first opened.
- `files(path, hash)` records every path seen with each content.
- When a document's key changes (our save, one a crash cut short, or "bring"), its rows are copied
  if a known path still holds the old content, else moved. Strokes the old file never had move.
- A known path with new, unknown content, whose old content had ink, notes or turned pages, is
  asked about. The question is kept in `asks` until answered, whatever is read, drawn or saved
  meanwhile.
- A path that cannot be read and is not known to be gone (an unplugged drive, a locked file) counts
  as still holding its content, so its data is copied, not moved.

## Consequences
- A large file is read whole on each open and two or three times per save, on the worker thread:
  about 65 ms per 100 MB once in the disk cache (release build, this laptop).
- Save now refuses a large file another program changed in its middle, which the old key missed.
- A copy made outside Skolia and never opened in it is unknown: if the original is changed here, the
  data follows the original. The copy still shows the ink saved in it, but cannot edit it.
- The question is also asked if an unrelated file is put where an annotated one was. It is lost if
  the changed file is renamed before it is answered. If something is added before answering and
  another program changes the file again, the question is about that addition and the first
  notes are no longer offered.
- "Bring" writes all the brought page ink into the changed file again, since it may hold none; a
  change the other program made to one of our strokes is overwritten by ours.
- A stroke drawn in one copy that never reached its file (a failed save) goes with whichever copy
  is saved next.
- A path an older version stored as typed (relative, or with `/`) may not be recognised, so a
  change there by another program is not asked about.
