# ADR-0019: A split window is two sides, and one of them is in use

Status: accepted (2026-12-23, within the approved Phase 5 plan)

## Context
F5.4: two places in one PDF, or two PDFs, side by side. The app's state assumed one document with
one view. The main danger is writing a change into the wrong PDF.

## Options considered
- A list of views and documents, with an id passed to everything: open-ended, but every pane and
  test changes, and nothing asks for more than two.
- A second window with its own state: simple, but two copies of one PDF's highlights and ink.
- Two sides, one in hand at a time: the panes stay as they are; only two views.

## Decision
- `State` holds the side in use (`doc`, `view`) and `other`. Work on the other side swaps it in
  (`with_other`), runs the same code and swaps back. While `away` is set, keys and pen are not taken.
- One PDF in both views is one `Document` with two `View`s. A file is never open twice: opening
  it on the second side shares it.
- A press or the pen on a side, its tab, or F6 makes it the side in use; pointing or scrolling
  does not. It has an outline. Toolbar, sidebar, notes and notebook follow it.
- The library worker is asked by document handle, and every reply is applied to the document
  with that handle, or dropped if it is closed. A handle outlives saves; the content key does not.
- An opened file goes to the view that asked for it, by the view's id.
- Views are tabs of the dock from ADR-0015. Closing one first writes its ink and notes; words
  still in an editor hold it open.
- Positions are kept per file. For one PDF in two views, the place of the view used last is kept.
- One tile cache with one memory cap serves both; its keys carry the document handle.

## Consequences
- Two views at most. A third would need the list above.
- The split is not remembered when the app closes.
- Identical copies share notes, notebook, marks and position until one is changed (ADR-0012).
  Unwritten strokes on two open copies are told apart while the app runs, not after a crash.
