use super::*;

fn doc(window: &Driven) -> engine::DocHandle {
    let opened = window.app.state.doc.opened.as_ref().expect("opened");
    opened.doc.as_ref().expect("readable").0
}

fn lock(path: &std::path::Path, locked: bool) {
    let mut permissions = std::fs::metadata(path).expect("metadata").permissions();
    permissions.set_readonly(locked);
    std::fs::set_permissions(path, permissions).expect("permissions");
}

fn mark_words(window: &mut Driven, from: usize, to: usize) {
    let doc = doc(window);
    let words = Selection {
        anchor: (0, from),
        head: (0, to),
    };
    crate::annotations::highlight(&mut window.app.state, doc, words, 0);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_later_save_does_not_hide_one_that_failed() {
    let (_dir, path, mut window) = open("plain.pdf");

    lock(&path, true);
    mark_words(&mut window, 0, 3);
    window.until("the refusal", |s| s.save_error.is_some());
    let said = window.app.state.save_error.clone();
    lock(&path, false);

    mark_words(&mut window, 20, 25);
    window.until("the second save", |s| {
        s.doc.saving.is_none() && !s.doc.marks.contains_key(&0)
    });
    assert_eq!(window.app.state.save_error, said);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn what_was_said_about_an_open_editor_goes_with_it() {
    let (_dir, _path, mut window) = open("plain.pdf");

    window.app.state.tool = Some(MarkKind::TextBox);
    window.click(pos2(650.0, 420.0));
    window.type_text("in the margin");
    window.key(Key::P, Modifiers::CTRL);
    assert!(window.app.state.save_error.is_some(), "held");

    window.key(Key::Enter, Modifiers::CTRL);
    window.until("the save", |s| s.doc.editor.is_none() && rendered(s));
    assert_eq!(window.app.state.save_error, None);

    // The same when another box takes an emptied one's place.
    window.app.state.tool = Some(MarkKind::TextBox);
    window.click(pos2(650.0, 500.0));
    window.type_text("never mind");
    window.key(Key::P, Modifiers::CTRL);
    // `command` as well: that is what the text field selects all on.
    window.key(Key::A, Modifiers::CTRL | Modifiers::COMMAND);
    window.key(Key::Backspace, Modifiers::NONE);
    assert!(window.app.state.save_error.is_some(), "still said");
    window.app.state.tool = Some(MarkKind::TextBox);
    window.click(pos2(500.0, 250.0));
    assert!(window.app.state.doc.editor.is_some());
    assert_eq!(window.app.state.save_error, None);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_tiny_window_during_a_selection_drag_does_not_crash() {
    let (_dir, _path, mut window) = open("plain.pdf");
    let at = pos2(400.0, 200.0);
    window.frame(vec![Event::PointerMoved(at)]);
    window.button(at, true);

    let sizes = [vec2(800.0, 40.0), vec2(220.0, 640.0), vec2(120.0, 30.0)];
    for size in sizes {
        window.size = size;
        for _ in 0..3 {
            // As a drag under way; a real one would need the text under the pointer.
            window.app.state.view.selecting = Some(egui::Vec2::ZERO);
            window.app.state.view.selection = Some(Selection {
                anchor: (0, 0),
                head: (0, 3),
            });
            window.frame(vec![Event::PointerMoved(at)]);
        }
    }
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn no_text_box_is_placed_on_a_turned_page() {
    let (_dir, path, mut window) = open("plain.pdf");
    let original = std::fs::read(&path).expect("read");
    window.app.state.view.rotate_request = Some((0, 1));
    window.rest();
    window.until("the turned page", rendered);

    // A drag that selects text, so that the tool's own drag can be seen not to.
    let ends = |x| (pos2(x, 200.0), pos2(x, 400.0));
    let text_at = (0..60).map(|i| 200.0 + i as f32 * 8.0).find(|&x| {
        let (from, to) = ends(x);
        window.drag(from, to);
        window.rest();
        window.app.state.view.selection.take().is_some()
    });
    let (from, to) = ends(text_at.expect("some text on the page"));

    for dragged in [false, true] {
        window.rest();
        window.app.state.save_error = None;
        window.app.state.tool = Some(MarkKind::TextBox);
        if dragged {
            window.drag(from, to);
            window.rest();
        } else {
            window.click(pos2(500.0, 400.0));
        }
        assert!(window.app.state.doc.editor.is_none(), "dragged: {dragged}");
        assert_eq!(window.app.state.view.selection, None, "dragged: {dragged}");
        assert_eq!(window.app.state.tool, None);
        let said = window.app.state.save_error.as_deref().unwrap_or_default();
        assert!(said.contains("Turn the page back"), "{said}");
    }
    assert_eq!(std::fs::read(&path).expect("read"), original);

    // Turned back, a text box goes on as ever and the message goes.
    window.app.state.view.rotate_request = Some((0, 3));
    window.rest();
    window.until("the page", rendered);
    window.app.state.tool = Some(MarkKind::TextBox);
    window.click(pos2(650.0, 420.0));
    assert!(window.app.state.doc.editor.is_some());
    assert_eq!(window.app.state.save_error, None);
}
