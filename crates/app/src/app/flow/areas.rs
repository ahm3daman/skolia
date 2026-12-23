//! Area highlights: dragged out, waiting for a colour, written.

use super::*;

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn an_area_of_a_scan_is_dragged_out_and_coloured() {
    let (_dir, path, mut window) = open("scan_no_text.pdf");
    let original = std::fs::read(&path).expect("read");
    let (from, to) = (pos2(350.0, 150.0), pos2(550.0, 250.0));

    // A click draws nothing and leaves the tool armed.
    window.press("Area highlight");
    window.click(from);
    assert_eq!(window.app.state.tool, Some(MarkKind::Highlight));
    assert_eq!(window.app.state.view.area, None);

    // Drawn, then given up with Esc: nothing is written.
    window.drag(from, to);
    window.rest();
    assert_eq!(window.app.state.tool, None, "one rectangle a press");
    assert!(
        window.app.state.view.area.is_some(),
        "it waits for a colour"
    );
    window.key(Key::Escape, Modifiers::NONE);
    assert_eq!(window.app.state.view.area, None);

    // A click elsewhere on the page drops it too.
    window.press("Area highlight");
    window.drag(from, to);
    window.rest();
    window.click(pos2(700.0, 500.0));
    assert_eq!(window.app.state.view.area, None);
    assert_eq!(std::fs::read(&path).expect("read"), original);

    // A number key colours it and writes it.
    window.press("Area highlight");
    window.drag(to, from);
    window.rest();
    let (_, drawn) = window.app.state.view.area.expect("drawn either way round");
    window.key(Key::Num2, Modifiers::NONE);
    window.until("the save", |s| {
        s.view.area.is_none() && !s.doc.changing && rendered(s)
    });
    let marks = window.marks(MarkKind::Highlight);
    assert_eq!(marks.len(), 1);
    let got = marks[0].rects[0];
    assert!(
        (got.0 - drawn.0).abs() < 0.5 && (got.3 - drawn.3).abs() < 0.5,
        "{drawn:?} {got:?}"
    );
    assert!(
        drawn.2 - drawn.0 > 50.0 && drawn.3 - drawn.1 > 25.0,
        "{drawn:?}"
    );
    assert_ne!(std::fs::read(&path).expect("read"), original);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn an_area_and_a_selection_never_wait_together() {
    let (_dir, path, mut window) = open("plain.pdf");
    let (from, to) = (pos2(350.0, 150.0), pos2(550.0, 250.0));
    let word = Selection {
        anchor: (0, 0),
        head: (0, 3),
    };

    window.app.state.view.selection = Some(word);
    window.press("Area highlight");
    window.drag(from, to);
    window.rest();
    assert!(window.app.state.view.area.is_some());
    assert_eq!(window.app.state.view.selection, None, "the drag drops it");

    // Words picked while it waits, as by a double click on commented ones.
    window.app.state.view.selection = Some(word);
    window.rest();
    assert_eq!(window.app.state.view.area, None);
    window.app.state.view.selection = None;

    // A save that fails keeps the rectangle, to try again by its swatch.
    window.press("Area highlight");
    window.drag(from, to);
    window.rest();
    let mut permissions = std::fs::metadata(&path).expect("metadata").permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&path, permissions.clone()).expect("lock");
    window.key(Key::Num1, Modifiers::NONE);
    window.until("the refusal", |s| s.save_error.is_some() && !s.doc.changing);
    assert!(window.app.state.view.area.is_some());
    #[allow(clippy::permissions_set_readonly_false)] // Windows only; this undoes the lock.
    permissions.set_readonly(false);
    std::fs::set_permissions(&path, permissions).expect("unlock");

    window.rest();
    let [r, g, b] = window.app.state.palette[2].rgb;
    let color = egui::Color32::from_rgb(r, g, b);
    let mut painted = window.painted.iter();
    let swatch = painted.find_map(|c| filled_at(&c.shape, color));
    window.click(swatch.expect("the third swatch"));
    window.until("the save", |s| {
        s.view.area.is_none() && !s.doc.changing && rendered(s)
    });
    assert_eq!(window.marks(MarkKind::Highlight).len(), 1);
}
