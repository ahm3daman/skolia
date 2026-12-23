//! Links in a page: the card that shows their target, and where a click lands.

use super::*;

/// The links of the first page of `links.pdf`, in its points.
pub(super) const EQUATION: (f32, f32) = (210.0, 683.0);
const FIGURE: (f32, f32) = (215.0, 653.0);
const APPENDIX: (f32, f32) = (170.0, 593.0);

pub(super) fn window() -> (tempfile::TempDir, Driven) {
    let (dir, _path, mut window) = open("links.pdf");
    // Until the page list has stopped moving into place.
    window.until("the renders", |s| {
        s.view.pending.is_empty() && s.doc.thumb_pending.is_empty() && s.doc.links.contains_key(&0)
    });
    window.rest();
    (dir, window)
}

/// Where a point of the first page is on screen. It is centred, as the turned page is wider.
pub(super) fn on_screen(window: &Driven, (x, y): (f32, f32)) -> Pos2 {
    let state = &window.app.state;
    let view = state.brush_area.expect("the page list");
    let scale = state.view.last_viewport.expect("a viewport").x / 612.0;
    let aside = (792.0 - 612.0) / 2.0;
    view.min - state.view.scroll_offset + vec2(x + aside, 792.0 - y) * scale
}

/// The card's picture: where it is, and which part of the page it shows.
fn picture(window: &Driven) -> Option<(egui::Rect, egui::Rect)> {
    window.painted.iter().rev().find_map(|c| match &c.shape {
        Shape::Mesh(mesh) if mesh.texture_id != egui::TextureId::default() => {
            let uv =
                egui::Rect::from_points(&mesh.vertices.iter().map(|v| v.uv).collect::<Vec<_>>());
            (uv.height() < 0.9).then(|| (mesh.calc_bounds(), uv))
        }
        _ => None,
    })
}

/// Whether the card's render of `page` is in.
fn drawn(s: &State, page: u32) -> bool {
    let doc = s.doc.handle().expect("a document");
    s.cache.is_fresh((page, 560, false, 0, doc))
}

fn point_at(window: &mut Driven, at: Pos2) {
    window.frame(vec![Event::PointerMoved(at)]);
    window.rest();
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn resting_on_a_link_shows_its_target_and_the_page_stays_put() {
    let (_dir, mut window) = window();
    let before = window.app.state.view.scroll_offset;
    let equation = on_screen(&window, EQUATION);

    // Crossing it shows nothing.
    window.frame(vec![Event::PointerMoved(equation)]);
    window.frame(Vec::new());
    assert_eq!(window.find("Link preview: page 2"), None);

    window.rest();
    assert!(window.find("Link preview: page 2").is_some());
    window.until("the card's render", |s| drawn(s, 1));
    window.rest();
    let (at, part) = picture(&window).expect("a picture");
    // The equation is 392 points down a page of 792.
    let place = 392.0 / 792.0;
    assert!(part.top() < place && place < part.center().y, "{part:?}");
    let screen = egui::Rect::from_min_size(Pos2::ZERO, window.size);
    assert!(screen.contains_rect(at) && !at.contains(equation), "{at:?}");

    // The figure's page is turned: as displayed it is 192 points down one of 612.
    let figure = on_screen(&window, FIGURE);
    point_at(&mut window, figure);
    assert!(window.find("Link preview: page 3").is_some());
    window.until("the figure", |s| drawn(s, 2));
    window.rest();
    let (_, part) = picture(&window).expect("a picture");
    assert!(part.top() < 192.0 / 612.0 && 192.0 / 612.0 < part.center().y);

    // A link to a page alone shows its top.
    let appendix = on_screen(&window, APPENDIX);
    point_at(&mut window, appendix);
    window.until("the appendix", |s| drawn(s, 4));
    window.rest();
    assert_eq!(picture(&window).expect("a picture").1.top(), 0.0);

    // Off the links it goes, and nothing has moved.
    point_at(&mut window, equation + vec2(0.0, 250.0));
    assert!(window.app.state.view.link_card.is_none() && picture(&window).is_none());
    assert_eq!(window.app.state.view.scroll_offset, before);
    assert!(window.app.state.view.back_to.is_none());
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_right_click_shows_the_card_beside_the_menu() {
    let (_dir, mut window) = window();
    let before = window.app.state.view.scroll_offset;
    let equation = on_screen(&window, EQUATION);
    window.secondary_click(equation);
    window.until("the card's render", |s| drawn(s, 1));

    // It stays while the pointer is in the menu, clear of it.
    let row = window.find("Rotate page right").expect("the menu");
    point_at(&mut window, row);
    assert!(window.find("Link preview: page 2").is_some());
    let (at, _) = picture(&window).expect("a picture");
    assert!(
        !at.contains(row) && !at.contains(equation),
        "{at:?} {row:?}"
    );
    assert_eq!(window.app.state.view.scroll_offset, before);

    window.key(Key::Escape, Modifiers::NONE);
    window.rest();
    assert_eq!(window.find("Link preview: page 2"), None);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn the_card_takes_no_click_and_is_not_there_for_the_pen() {
    let (_dir, mut window) = window();
    let equation = on_screen(&window, EQUATION);
    point_at(&mut window, equation);
    window.until("the card's render", |s| drawn(s, 1));
    window.rest();
    let (at, _) = picture(&window).expect("a picture");
    assert_eq!(
        window.ctx.layer_id_at(at.center()).map(|l| l.order),
        Some(egui::Order::Background)
    );

    window.pen_stroke(equation, equation + vec2(30.0, 60.0));
    assert!(window.app.state.view.link_card.is_none());
    assert_eq!(window.app.state.doc.ink.pages[&0].len(), 1);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_clicked_link_lands_on_its_place_and_back_returns() {
    let (_dir, mut window) = window();
    let before = window.app.state.view.scroll_offset;
    let equation = on_screen(&window, EQUATION);
    window.click(equation);
    let state = &window.app.state;
    let scale = state.view.last_viewport.expect("a viewport").x / 612.0;
    // The place is 392 points down the second page, and lands 0.3 of the way down the view.
    let place = (792.0 + 392.0) * scale + 8.0;
    let expected = place - 0.3 * state.view.height;
    assert!((state.view.scroll_offset.y - expected).abs() < 1.0);
    assert_eq!(state.view.scroll_offset.x, before.x);

    window.press("Back to page 1");
    window.rest();
    assert!((window.app.state.view.scroll_offset - before).length() < 1.0);
}
