//! The notebook as a wide panel, a tab and half the window, and pictures dragged or sent into it.

use ink::NOTEBOOK;

use super::saved_ink::copy;
use super::*;

/// Where the notebook's first page is painted.
fn page(window: &Driven) -> egui::Rect {
    let [r, g, b] = theme::NOTEBOOK_PAPER;
    let color = egui::Color32::from_rgb(r, g, b);
    let mut shapes = window.painted.iter();
    let found = shapes.find_map(|c| match &c.shape {
        Shape::Rect(shape) if shape.fill == color => Some(shape.rect),
        _ => None,
    });
    found.expect("a notebook page")
}

/// Where a picture on the notebook's first page is.
fn picture_at(window: &Driven, clip: &crate::clips::Clip) -> egui::Rect {
    let paper = page(window);
    let scale = paper.width() / crate::ui::notebook::PAGE.0;
    let corner = paper.min + vec2(clip.at.0, clip.at.1) * scale;
    egui::Rect::from_min_size(corner, vec2(clip.size.0, clip.size.1) * scale)
}

fn open(path: &std::path::Path, db: &std::path::Path) -> Driven {
    let mut window = open_at(path, Some(db.to_owned()));
    window.size = vec2(1200.0, 700.0);
    window.press("Notes");
    window.press("Handwritten");
    window.rest();
    window
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn the_panel_widens_past_half_takes_a_tab_and_splits_evenly() {
    let (_dir, path, db) = copy();
    let mut window = open(&path, &db);
    let start = page(&window);
    assert!(start.width() < 600.0);

    // The divider sits just left of the notebook's tab body; drag it far left.
    // How far left of the page depends on the dock's margins, so take the first that holds.
    let widened = (1..20).any(|i| {
        let at = pos2(start.left() - i as f32, 400.0);
        window.drag(at, pos2(250.0, 400.0));
        window.rest();
        page(&window).width() > 600.0
    });
    assert!(widened, "{:?}", page(&window));

    window.press("Side by side");
    window.rest();
    let half = page(&window);
    // Half of what the sidebar leaves.
    assert!((half.left() - 710.0).abs() < 40.0, "{half:?}");

    window.press("As tab");
    window.rest();
    let full = page(&window);
    assert!(full.width() > 900.0, "{full:?}");
    // Ctrl+Tab to the document and back.
    window.key(Key::Tab, Modifiers::CTRL);
    window.rest();
    assert!(window.find("Ruled").is_none(), "the notebook is behind");
    assert!(window.find("Fit width").is_some());
    window.key(Key::Tab, Modifiers::CTRL);
    window.rest();
    assert!(window.find("Ruled").is_some());
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_save_error_shows_with_the_notebook_tab_in_front() {
    let (_dir, path, db) = copy();
    let mut window = open(&path, &db);
    window.press("As tab");
    window.app.state.save_error = Some("not kept".into());
    window.rest();
    assert!(window.find("not kept").is_some());
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn brush_keys_still_work_after_ctrl_tab() {
    let (_dir, path, db) = copy();
    let mut window = open(&path, &db);
    window.press("As tab");
    for modifiers in [Modifiers::CTRL, Modifiers::CTRL.plus(Modifiers::SHIFT)] {
        for _ in 0..2 {
            window.key(Key::Tab, modifiers);
            window.rest();
        }
        window.key(Key::P, Modifiers::NONE);
        window.rest();
        assert!(window.app.state.ink.held.is_some(), "{modifiers:?}");
        window.app.state.ink.held = None;
    }
    // Side by side nothing flips, so whatever took the focus would stay on screen.
    window.press("Side by side");
    window.rest();
    window.key(Key::Tab, Modifiers::CTRL.plus(Modifiers::SHIFT));
    window.rest();
    window.key(Key::P, Modifiers::NONE);
    window.rest();
    assert!(window.app.state.ink.held.is_some(), "side by side");
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn the_notebook_leaves_for_its_window_and_comes_back() {
    let (_dir, path, db) = copy();
    let mut window = open(&path, &db);
    // Tests have no second window, so it floats; the pane is gone all the same.
    window.press("Move to window");
    window.rest();
    assert!(window.app.state.panel.windowed);
    assert_eq!(window.app.panes.main_surface().num_tabs(), 1);
    assert!(window.find("Ruled").is_some(), "it still shows");
    window.press("Side by side");
    window.rest();
    assert!(!window.app.state.panel.windowed);
    assert_eq!(window.app.panes.main_surface().num_tabs(), 2);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_box_is_dragged_into_the_notebook_keeps_its_link_and_stays() {
    let (_dir, path, db) = copy();
    let original = std::fs::read(&path).expect("read");
    let mut window = open(&path, &db);
    window.until("a render", rendered);

    window.press("Area highlight");
    // Right of the sidebar, under the toolbar.
    let from = pos2(350.0, 250.0);
    window.drag(from, from + vec2(160.0, 50.0));
    window.rest();
    let (page_number, source) = window.app.state.view.area.expect("a box");

    let target = page(&window).center_top() + vec2(0.0, 250.0);
    window.drag(from + vec2(80.0, 25.0), target);
    window.until("the picture", |s| !s.doc.notes.pictures.is_empty());
    let clip = window.app.state.doc.notes.pictures[0].clip.clone();
    assert_eq!((clip.page, clip.source_page), (0, page_number));
    assert_eq!(clip.source, source);
    assert!(window.app.state.view.area.is_none());

    // Its link takes no room from the layout: the next page starts below this one.
    let paper = page(&window);
    let overlaps = window.painted.iter().any(|c| {
        let [r, g, b] = theme::NOTEBOOK_PAPER;
        matches!(&c.shape, Shape::Rect(next) if next.fill == egui::Color32::from_rgb(r, g, b)
            && next.rect.top() > paper.top() && next.rect.top() < paper.bottom())
    });
    assert!(!overlaps, "the pages overlap");

    // Sent, a second one goes under the first.
    window.press("Area highlight");
    window.drag(from, from + vec2(100.0, 40.0));
    window.press("Send to notebook");
    window.until("the second", |s| s.doc.notes.pictures.len() == 2);
    let second = &window.app.state.doc.notes.pictures[1].clip;
    assert!(
        second.at.1 >= clip.at.1 + clip.size.1,
        "{second:?} {clip:?}"
    );

    // Its link asks for the place it came from.
    window.rest();
    window.app.state.view.history = Default::default();
    let link = "p. 1 \u{2197}";
    window.frame(vec![Event::PointerMoved(pos2(5.0, 5.0))]);
    window.rest();
    assert_eq!(window.find(link), None, "only with the pointer on it");
    let first = picture_at(&window, &clip);
    window.frame(vec![Event::PointerMoved(first.center())]);
    window.rest();
    let at = window.find(link).expect("the link");
    assert!(!first.contains(at), "{at:?} covers {first:?}");
    window.press(link);
    assert_eq!(
        window.app.state.view.jump_to_note, None,
        "taken by the viewer"
    );

    drop(window);
    assert_eq!(std::fs::read(&path).expect("read"), original);
    let mut window = open(&path, &db);
    assert_eq!(window.app.state.doc.notes.pictures.len(), 2);
    assert_eq!(window.app.state.doc.notes.pictures[0].clip, clip);
    assert!(!window.app.state.doc.ink.pages.contains_key(&NOTEBOOK));

    // Removed from its menu, just after the frame has painted it: `Driven::frame` checks that
    // the picture outlasts that frame.
    window.rest();
    window.secondary_click(picture_at(&window, &clip).center());
    window.press("Remove picture");
    assert_eq!(window.app.state.doc.notes.pictures.len(), 1);
}
