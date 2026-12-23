//! The reading ruler in the whole window: which words are left undimmed, and that it takes nothing
//! from the pen, the mouse or the other keys.

use super::brushes::{a_line_of_text, hover};
use super::links::{on_screen, EQUATION};
use super::place_marks::book;
use super::split::split;
use super::*;

impl Driven {
    /// Where the pages are on screen.
    fn pages(&self) -> egui::Rect {
        self.app.state.brush_area.expect("the page list")
    }

    /// The part of the pages the last frame left undimmed, if it dimmed any.
    fn band(&self) -> Option<egui::Rect> {
        let area = self.pages();
        let [r, g, b, a] = self.app.state.page_mode.ruler_dim();
        let dim = egui::Color32::from_rgba_unmultiplied(r, g, b, a);
        let dimmed = self.painted.iter().filter_map(|c| match &c.shape {
            Shape::Rect(r) if r.fill == dim => Some(r.rect),
            _ => None,
        });
        let dimmed: Vec<_> = dimmed.collect();
        let mut band = area;
        for r in &dimmed {
            if r.width() == area.width() {
                match r.top() == area.top() {
                    true => band.min.y = r.bottom(),
                    false => band.max.y = r.top(),
                }
            } else {
                match r.left() == area.left() {
                    true => band.min.x = r.right(),
                    false => band.max.x = r.left(),
                }
            }
        }
        (!dimmed.is_empty()).then_some(band)
    }

    /// The words in the band, on pages the reader has not turned.
    pub(super) fn read(&self) -> String {
        let band = self.band().expect("a band");
        let state = &self.app.state;
        let sizes = &state.doc.contents().expect("a document").1;
        let scale = state.view.scale;
        let widest = sizes.iter().map(|s| s.0 * scale).fold(0.0, f32::max);
        let widest = widest.max(self.pages().width());
        let mut top = self.pages().top() - state.view.scroll_offset.y;
        let mut words = String::new();
        for (page, size) in (0..).zip(sizes) {
            let left = self.pages().left() - state.view.scroll_offset.x;
            let left = left + (widest - size.0 * scale) / 2.0;
            for c in state.doc.text.get(&page).into_iter().flatten() {
                let Some((l, b, r, t)) = c.rect else { continue };
                let middle = vec2((l + r) / 2.0, size.1 - (b + t) / 2.0) * scale;
                if band.contains(pos2(left, top) + middle) {
                    words.push(c.ch);
                }
            }
            top += size.1 * scale + 8.0;
        }
        words.trim().to_owned()
    }

    pub(super) fn down(&mut self) {
        self.tap(Key::ArrowDown);
    }

    /// Presses Up once the page of the line before is there to be read.
    fn up(&mut self) {
        self.tap(Key::ArrowUp);
        self.until("the renders", |s| s.view.pending.is_empty());
        self.frame(Vec::new());
    }

    #[track_caller]
    fn assert_band_in_view(&self) {
        let (area, band) = (self.pages(), self.band().expect("a band"));
        assert!(band.top() >= area.top() + 20.0, "{band:?} {area:?}");
        assert!(band.bottom() <= area.bottom() - 20.0, "{band:?} {area:?}");
    }
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn the_keys_step_line_by_line_down_one_column_and_then_the_other() {
    let (_dir, _path, mut window) = open("two_column.pdf");
    window.rest();
    let still = window.app.state.view.scroll_offset;
    window.down();
    assert_eq!(window.band(), None);
    assert_eq!(window.app.state.view.scroll_offset, still);

    // An awaited letter is given up for the ruler's key, which does its own work.
    window.tap(Key::M);
    window.tap(Key::F7);
    assert_eq!(window.find("Set mark: press a letter"), None);
    assert!(window.read().starts_with("Left column line"));
    while window.read() != "Left column line 1 with reading-order text." {
        window.up();
    }
    for i in 1..35 {
        assert_eq!(
            window.read(),
            format!("Left column line {i} with reading-order text.")
        );
        window.down();
        window.assert_band_in_view();
    }
    let low = window.app.state.view.scroll_offset.y;
    assert!(low > 0.0, "it scrolled along");
    window.down();
    assert_eq!(
        window.read(),
        "Right column line 1 with reading-order text."
    );
    window.assert_band_in_view();
    assert!(window.app.state.view.scroll_offset.y < low);
    window.up();
    assert_eq!(
        window.read(),
        "Left column line 35 with reading-order text."
    );
    window.assert_band_in_view();

    // The same band in every colour of page.
    let band = window.band();
    for mode in PageMode::ALL {
        window.app.state.page_mode = mode;
        window.rest();
        assert_eq!(window.band(), band, "{mode:?}");
    }
    window.tap(Key::F7);
    assert_eq!(window.band(), None);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn stepping_goes_on_to_the_next_page_and_back_to_one_never_shown() {
    let (_dir, path, db) = book();
    let mut window = open_at(&path, Some(db));
    window.app.state.view.jump_to_page = Some(4);
    window.rest();
    window.until("the renders", |s| s.view.pending.is_empty());
    // As if the thumbnails had not read it.
    window.app.state.doc.text.remove(&3);
    window.app.state.doc.lines.remove(&3);
    window
        .app
        .state
        .cache
        .mark_stale(window.app.state.doc.handle().expect("a document"), 3);
    window.press("Ruler");
    window.app.state.view.jump_to_page = Some(4);
    window.rest();
    let first = window.read();
    assert!(first.starts_with("Appendix"), "{first}");
    window.up();
    assert!(window.read().starts_with("[14] A. Author 14"));
    window.assert_band_in_view();
    window.down();
    assert_eq!(window.read(), first);

    // At either end of the document there is nowhere to go.
    for _ in 0..80 {
        window.up();
    }
    assert_eq!(window.read(), "1. Introduction");
    window.tap(Key::ArrowUp);
    assert_eq!(window.read(), "1. Introduction");
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn the_band_follows_the_mouse_and_a_hovering_pen_and_starts_where_a_link_lands() {
    let (_dir, mut window) = super::links::window();
    let start = window.app.state.view.scroll_offset;
    window.tap(Key::F7);
    let equation = on_screen(&window, EQUATION);
    window.frame(vec![Event::PointerMoved(equation)]);
    assert_eq!(window.read(), "The energy is given byEq. (1)");
    // The card still shows, and is not dimmed: it is on a layer above.
    window.rest();
    assert!(window.find("Link preview: page 2").is_some());

    // The keys move it off the mouse, which takes it back only by moving.
    window.down();
    window.rest();
    assert_eq!(window.read(), "The apparatus is drawn inFig. 1");
    window.frame(hover(equation + vec2(0.0, 1.0)));
    assert_eq!(window.read(), "The energy is given byEq. (1)");
    window.frame(vec![Event::PointerMoved(equation)]);

    // Scrolling brings another line under the mouse.
    let wheel = Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -100.0),
        modifiers: Modifiers::NONE,
    };
    window.frame(vec![wheel]);
    window.rest();
    assert_ne!(window.read(), "The energy is given byEq. (1)");
    window.app.state.view.scroll_to = Some(start);
    window.rest();

    let equation = on_screen(&window, EQUATION);
    window.click(equation);
    window.until("the renders", |s| s.view.pending.is_empty());
    window.rest();
    assert_eq!(window.read().replace(' ', ""), "E=mc^2(1)");

    // Scrolled away with no pointer there, it comes along.
    window.frame(vec![Event::PointerGone]);
    window.app.state.view.scroll_to = Some(start);
    window.rest();
    window.assert_band_in_view();
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn it_takes_no_stroke_click_or_selection_and_stays_put_under_them() {
    let (_dir, _path, mut window) = open("plain.pdf");
    window.press("Ruler");
    // Below the title, which is short.
    let (title, end) = a_line_of_text(&mut window);
    let (from, to) = (title + vec2(0.0, 60.0), end + vec2(0.0, 60.0));
    window.frame(vec![Event::PointerMoved(from)]);
    let line = window.band();
    // A drag across the line that wanders off it, over what is dimmed.
    window.button(from, true);
    let astray = to + vec2(0.0, 60.0);
    window.frame(vec![Event::PointerMoved(astray)]);
    assert_eq!(window.band(), line);
    window.button(astray, false);
    let selection = window.app.state.view.selection.expect("a selection");
    let words = selection.head.1.saturating_sub(selection.anchor.1);
    assert!(words > 60, "more than a line: {selection:?}");
    // The bar over the selection works.
    window.press("Comment");
    assert!(window.app.state.doc.editor.is_some());
    // While words are typed the arrows are the text's.
    let line = window.band();
    window.down();
    assert_eq!(window.band(), line);
    window.key(Key::Escape, Modifiers::NONE);
    window.rest();

    // The pen draws from the band out over the rest, and off it.
    window.pen_stroke(from, from + vec2(80.0, 90.0));
    window.pen_stroke(from + vec2(0.0, 200.0), from + vec2(80.0, 200.0));
    assert_eq!(window.app.state.doc.ink.pages[&0].len(), 2);

    // A click on the dimmed margin places a text box.
    window.app.state.tool = Some(MarkKind::TextBox);
    window.click(pos2(700.0, 420.0));
    assert!(window.app.state.doc.editor.is_some());
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_page_without_text_has_a_plain_band_at_the_pointer() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("scan.pdf");
    let corpus = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus");
    std::fs::copy(corpus.join("scan_no_text.pdf"), &path).expect("copy");
    let mut window = open_at(&path, None);
    window.tap(Key::F7);
    let band = |window: &Driven| window.band().expect("a band");
    let scale = window.app.state.view.scale;
    let height = 24.0 * scale;
    for y in [250.0, 300.5] {
        window.frame(vec![Event::PointerMoved(pos2(500.0, y))]);
        let at = band(&window);
        assert!((at.center().y - y).abs() < 0.1 && (at.height() - height).abs() < 0.1);
        assert_eq!(at.width(), window.pages().width());
    }
    let before = band(&window);
    window.down();
    assert!((band(&window).top() - before.bottom()).abs() < 0.1);
    // To the foot of the page and no further.
    for _ in 0..60 {
        window.down();
    }
    let page = window.pages().top() - window.app.state.view.scroll_offset.y + 792.0 * scale;
    assert!((band(&window).bottom() - page).abs() < 0.5);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn on_a_page_the_reader_turned_the_band_runs_with_the_text() {
    let (_dir, _path, mut window) = open("plain.pdf");
    window.tap(Key::F7);
    let flat = window.band().expect("a band");
    assert!(flat.width() > flat.height() * 5.0);
    window.app.state.view.rotate_request = Some((0, 1));
    window.rest();
    window.frame(vec![Event::PointerMoved(window.pages().center())]);
    let turned = window.band().expect("a band");
    assert!(turned.height() > turned.width() * 5.0, "{turned:?}");
    // Turned clockwise, the next line is to the left.
    window.down();
    let next = window.band().expect("a band");
    assert!(next.center().x < turned.center().x - 5.0);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn of_two_views_only_the_one_in_use_has_it_and_each_keeps_its_place() {
    let (_dir, path, db) = book();
    let mut window = split(&path, &db);
    window.tap(Key::F7);
    let dimmed = |window: &Driven| {
        let band = window.band().expect("a band");
        let (used, other) = window.sides();
        assert!(used.contains_rect(band) && !other.intersects(band.shrink(1.0)));
        window.read()
    };
    window.down();
    window.down();
    let right = dimmed(&window);
    window.f6();
    window.rest();
    let left = dimmed(&window);
    assert_ne!(left, right);
    window.f6();
    window.rest();
    assert_eq!(dimmed(&window), right);

    // Put away and taken up on one side, it starts afresh on both.
    window.f6();
    window.tap(Key::F7);
    window.tap(Key::F7);
    window.f6();
    window.rest();
    let now = window.band().map(|_| window.read());
    assert_ne!(now, Some(right));
}
