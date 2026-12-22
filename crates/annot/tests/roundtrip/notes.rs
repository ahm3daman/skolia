//! Comments and text boxes: add, edit, move and remove, each saved, reopened and compared.

use engine::{Change, EngineError, Mark, MarkKind, Rect, TextBox};

use super::*;

fn arial() -> Vec<u8> {
    std::fs::read(r"C:\Windows\Fonts\arial.ttf").expect("Windows has Arial")
}

fn change(copy: &Copy, change: Change) -> Result<(), EngineError> {
    engine().save(copy.doc, copy.path.clone(), change)
}

/// The page's marks, read from the saved file by a second open of it.
fn reopened(copy: &Copy, page: u32) -> Vec<Mark> {
    let (doc, _info) = engine().open(copy.path.clone()).expect("should reopen");
    let marks = render_of(doc, page).marks;
    engine().close(doc);
    marks
}

fn text_box(copy: &Copy, page: u32, at: (f32, f32), text: &str) -> TextBox {
    let size = copy.sizes[page as usize];
    annot::text_box(&arial(), page, at, size, text, None, 0.0).expect("Arial reads")
}

#[track_caller]
fn close_to(a: Rect, b: Rect) {
    let apart = [a.0 - b.0, a.1 - b.1, a.2 - b.2, a.3 - b.3];
    assert!(apart.iter().all(|d| d.abs() < 0.5), "{a:?} is not {b:?}");
}

fn dark(pixel: &[u8; 3]) -> bool {
    pixel.iter().all(|&v| v < 100)
}

fn inked(copy: &Copy, page: u32, rect: Rect) -> bool {
    let size = copy.sizes[page as usize];
    pixels(&render(copy, page), size, rect).iter().any(dark)
}

/// Whether anything but white shows in `rect`.
fn marked(copy: &Copy, page: u32, rect: Rect) -> bool {
    let size = copy.sizes[page as usize];
    let shown = pixels(&render(copy, page), size, rect);
    shown.iter().any(|&p| p != [255, 255, 255])
}

/// `rect` of the same size with its bottom left at `(left, bottom)`.
fn moved(rect: Rect, left: f32, bottom: f32) -> Rect {
    (
        left,
        bottom,
        left + rect.2 - rect.0,
        bottom + rect.3 - rect.1,
    )
}

const NOTE_TEXT: &str = "check \u{2211} \u{3b1}\u{3b2} \u{645}\u{631}\nsecond line";

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_comment_is_added_edited_moved_and_removed() {
    let copy = copy_of("plain.pdf");
    let page = copy.sizes[0];
    let note = annot::note(0, (300.0, 200.0), page, NOTE_TEXT);
    assert!(!marked(&copy, 0, note.rect), "the spot is empty");

    change(&copy, Change::AddNote(note.clone())).expect("should add");

    let marks = reopened(&copy, 0);
    assert_eq!(marks.len(), 1);
    assert_eq!(marks[0].kind, MarkKind::Comment);
    assert_eq!(marks[0].text, NOTE_TEXT);
    assert!(marks[0].ours);
    close_to(marks[0].rects[0], note.rect);
    assert!(marked(&copy, 0, note.rect), "its icon shows");
    let saved = saved_text(&copy);
    for entry in [
        "/Subtype/Text",
        "/AP<<",
        "/C[",
        "/F 4",
        "/M(D:",
        "/CreationDate(D:",
        "/T(Skolia)",
    ] {
        assert!(saved.contains(entry), "missing {entry}");
    }

    change(
        &copy,
        Change::EditNote {
            page_index: 0,
            mark: marks[0].clone(),
            text: "CHANGEDWORDS".into(),
        },
    )
    .expect("should edit");
    let marks = reopened(&copy, 0);
    assert_eq!(marks.len(), 1);
    assert_eq!(marks[0].text, "CHANGEDWORDS");

    let to = moved(note.rect, 100.0, 80.0);
    change(
        &copy,
        Change::Move {
            page_index: 0,
            mark: marks[0].clone(),
            to,
        },
    )
    .expect("should move");
    let marks = reopened(&copy, 0);
    close_to(marks[0].rects[0], to);
    assert_eq!(marks[0].text, "CHANGEDWORDS");
    assert!(marked(&copy, 0, to));
    assert!(!marked(&copy, 0, note.rect), "nothing is left behind");

    change(
        &copy,
        Change::Remove {
            page_index: 0,
            mark: marks[0].clone(),
        },
    )
    .expect("should remove");
    assert_eq!(reopened(&copy, 0), Vec::new());
    assert!(!marked(&copy, 0, to));
    assert!(!saved_text(&copy).contains("CHANGEDWORDS"));
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_text_box_is_added_edited_moved_and_removed() {
    let copy = copy_of("plain.pdf");
    let chars = render(&copy, 0).chars;
    let first = text_box(&copy, 0, (200.0, 300.0), "see (12) \u{3b1}\u{3b2} \u{2211}");
    assert!(!marked(&copy, 0, first.rect), "the spot is empty");

    change(&copy, Change::AddTextBox(first.clone())).expect("should add");

    let marks = reopened(&copy, 0);
    assert_eq!(marks.len(), 1);
    assert_eq!(marks[0].kind, MarkKind::TextBox);
    assert_eq!(marks[0].text, first.text);
    assert!(marks[0].ours);
    close_to(marks[0].rects[0], first.rect);
    assert!(inked(&copy, 0, first.rect), "the lettering shows");
    assert_eq!(
        render(&copy, 0).chars,
        chars,
        "the page's text is untouched"
    );
    let saved = saved_text(&copy);
    for entry in [
        "/Subtype/FreeText",
        "/AP<<",
        "/DA(/Helv 12 Tf 0 g)",
        "/F 4",
        "/M(D:",
        "/CreationDate(D:",
        "/T(Skolia)",
    ] {
        assert!(saved.contains(entry), "missing {entry}");
    }

    let second = text_box(&copy, 0, (200.0, 300.0), &"longer words ".repeat(12));
    change(
        &copy,
        Change::EditTextBox {
            mark: marks[0].clone(),
            new: second.clone(),
        },
    )
    .expect("should edit");
    let marks = reopened(&copy, 0);
    assert_eq!(marks.len(), 1);
    assert_eq!(marks[0].text, second.text);
    close_to(marks[0].rects[0], second.rect);
    let below = (second.rect.0, second.rect.1, second.rect.2, first.rect.1);
    assert!(inked(&copy, 0, below), "the new lines show");

    // A highlight on the same page must not make Pdfium draw the box its own way.
    let size = copy.sizes[0];
    let before = pixels(&render(&copy, 0), size, second.rect);
    let line = annot::highlight(0, &[(72.0, 100.0, 140.0, 110.0)], [255, 224, 120]);
    change(&copy, Change::Add(vec![line.expect("a line")])).expect("should highlight");
    assert_eq!(pixels(&render(&copy, 0), size, second.rect), before);

    let marks = reopened(&copy, 0);
    let mark = marks
        .into_iter()
        .find(|m| m.kind == MarkKind::TextBox)
        .expect("still there");
    let to = moved(second.rect, 60.0, 130.0);
    change(
        &copy,
        Change::Move {
            page_index: 0,
            mark,
            to,
        },
    )
    .expect("should move");
    assert!(inked(&copy, 0, to));
    assert!(!marked(&copy, 0, second.rect), "nothing is left behind");

    let marks = reopened(&copy, 0);
    let mark = marks
        .into_iter()
        .find(|m| m.kind == MarkKind::TextBox)
        .expect("still there");
    close_to(mark.rects[0], to);
    change(
        &copy,
        Change::Remove {
            page_index: 0,
            mark,
        },
    )
    .expect("should remove");
    assert_eq!(reopened(&copy, 0).len(), 1, "the highlight stays");
    assert!(!marked(&copy, 0, to));
}

/// A wide line at the top of a box with blank lines under it: it shows only upright.
#[track_caller]
fn upright_box_on(name: &str, page: u32) {
    let copy = copy_of(name);
    let size = copy.sizes[page as usize];
    let at = (size.0 * 0.25, size.1 * 0.3);
    let new = text_box(&copy, page, at, "mmmmmmmmmm\n\n\n\n");
    assert!(!marked(&copy, page, new.rect), "{name} {page}: not empty");

    change(&copy, Change::AddTextBox(new.clone())).expect("should add");

    let marks = reopened(&copy, page);
    close_to(marks[0].rects[0], new.rect);
    let (left, bottom, right, top) = new.rect;
    let line = top - 16.0;
    // Both ends of the line are inked, and nothing under it.
    assert!(
        inked(&copy, page, (left, line, left + 10.0, top)),
        "{name} {page}"
    );
    assert!(
        inked(&copy, page, (right - 10.0, line, right, top)),
        "{name} {page}"
    );
    assert!(
        !marked(&copy, page, (left, bottom, right, line)),
        "{name} {page}"
    );

    let to = moved(new.rect, size.0 * 0.4, size.1 * 0.1);
    change(
        &copy,
        Change::Move {
            page_index: page,
            mark: marks[0].clone(),
            to,
        },
    )
    .expect("should move");
    close_to(reopened(&copy, page)[0].rects[0], to);
    assert!(
        inked(&copy, page, (to.0, to.3 - 16.0, to.2, to.3)),
        "{name} {page}"
    );
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_text_box_is_upright_on_rotated_and_cropped_pages() {
    for page in 0..4 {
        upright_box_on("rotated.pdf", page);
    }
    upright_box_on("cropbox.pdf", 0);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_comment_lands_where_it_was_put_on_rotated_and_cropped_pages() {
    for (name, page) in [("rotated.pdf", 1), ("rotated.pdf", 3), ("cropbox.pdf", 0)] {
        let copy = copy_of(name);
        let size = copy.sizes[page as usize];
        let note = annot::note(page, (size.0 * 0.5, size.1 * 0.3), size, "here");
        change(&copy, Change::AddNote(note.clone())).expect("should add");
        close_to(reopened(&copy, page)[0].rects[0], note.rect);
        assert!(marked(&copy, page, note.rect), "{name} {page}");
    }
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_text_box_is_added_to_an_encrypted_file() {
    let copy = copy_of("encrypted_empty_password.pdf");
    let new = text_box(&copy, 0, (100.0, 200.0), "locked in");
    change(&copy, Change::AddTextBox(new.clone())).expect("should add");
    assert_eq!(reopened(&copy, 0)[0].text, "locked in");
    assert!(inked(&copy, 0, new.rect));
}

/// Comments the first words of a page, then edits, empties and removes the comment.
#[track_caller]
fn comment_on_words(name: &str, page: u32) {
    let copy = copy_of(name);
    let size = copy.sizes[page as usize];
    let before = render(&copy, page);
    let words = first_run(&before.chars, 4);
    let plain = pixels(&before, size, words);
    // Tinted, and the words still black.
    let readable = |copy: &Copy| {
        let shown = pixels(&render(copy, page), size, words);
        shown.contains(&annot::COMMENT_TINT) && shown.iter().any(|p| p.iter().all(|&v| v < 60))
    };
    let mut new = annot::highlight(page, &[words], annot::COMMENT_TINT).expect("one line");
    new.note = NOTE_TEXT.into();

    change(&copy, Change::Add(vec![new])).expect("should add");

    let marks = reopened(&copy, page);
    assert_eq!(marks.len(), 1, "no second annotation: {name}");
    assert_eq!(marks[0].kind, MarkKind::Highlight);
    assert_eq!(marks[0].text, NOTE_TEXT);
    assert!(marks[0].ours && readable(&copy), "{name} {page}");

    for text in ["CHANGEDWORDS", ""] {
        let mark = reopened(&copy, page).remove(0);
        let edit = Change::EditNote {
            page_index: page,
            mark,
            text: text.into(),
        };
        change(&copy, edit).expect("should edit");
        let marks = reopened(&copy, page);
        assert_eq!((marks.len(), marks[0].text.as_str()), (1, text));
        assert!(readable(&copy), "{name} {page}: the tint stays");
        // Other readers paint the saved appearance, so an edit must not drop it.
        assert!(saved_text(&copy).contains("/AP<<"), "{name} {page}");
    }
    assert!(!saved_text(&copy).contains("CHANGEDWORDS"));

    let mark = reopened(&copy, page).remove(0);
    let remove = Change::Remove {
        page_index: page,
        mark,
    };
    change(&copy, remove).expect("should remove");
    assert_eq!(reopened(&copy, page), Vec::new());
    assert_eq!(pixels(&render(&copy, page), size, words), plain);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_comment_on_words_is_added_edited_emptied_and_removed() {
    comment_on_words("plain.pdf", 0);
    comment_on_words("rotated.pdf", 1);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_stale_edit_or_move_changes_nothing() {
    let copy = copy_of("plain.pdf");
    let note = annot::note(0, (300.0, 200.0), copy.sizes[0], "kept");
    change(&copy, Change::AddNote(note.clone())).expect("should add");
    let mark = render(&copy, 0).marks.remove(0);
    let saved = std::fs::read(&copy.path).expect("read");
    let stale = Mark {
        text: "what it said before".into(),
        ..mark.clone()
    };

    let edit = Change::EditNote {
        page_index: 0,
        mark: stale.clone(),
        text: "new".into(),
    };
    assert!(change(&copy, edit).is_err());
    let to = moved(note.rect, 10.0, 10.0);
    let shift = Change::Move {
        page_index: 0,
        mark: stale,
        to,
    };
    assert!(change(&copy, shift).is_err());
    // A comment is not a text box.
    let as_box = Change::EditTextBox {
        mark,
        new: text_box(&copy, 0, (100.0, 200.0), "new"),
    };
    assert!(change(&copy, as_box).is_err());
    assert_eq!(std::fs::read(&copy.path).expect("read"), saved);
}
