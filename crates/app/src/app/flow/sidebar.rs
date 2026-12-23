//! The left pane: its thumbnails follow its width, and it can be put away and brought back.

use super::*;

/// The width of the frame round the current page's thumbnail.
fn thumbnail(window: &Driven) -> f32 {
    fn framed(shape: &Shape) -> Option<f32> {
        match shape {
            Shape::Rect(r) if r.stroke.color == egui::Color32::from_rgb(0, 120, 215) => {
                Some(r.rect.width())
            }
            Shape::Vec(shapes) => shapes.iter().find_map(framed),
            _ => None,
        }
    }
    let mut shapes = window.painted.iter();
    let width = shapes.find_map(|c| framed(&c.shape));
    width.expect("the current page's thumbnail")
}

fn press_button(window: &mut Driven) {
    let id = egui::Id::new(crate::ui::toolbar::SIDE_PANEL_BUTTON);
    let button = window.ctx.read_response(id).expect("the button");
    window.click(button.rect.center());
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn the_thumbnails_follow_the_panels_width_and_the_panel_can_be_hidden() {
    let (_dir, _path, mut window) = open("plain.pdf");
    window.size = vec2(1000.0, 700.0);
    window.rest();
    let before = thumbnail(&window);

    // The panel's right edge, dragged out.
    window.drag(pos2(220.0, 350.0), pos2(320.0, 350.0));
    window.rest();
    let after = thumbnail(&window);
    assert!((after - before - 100.0).abs() < 4.0, "{before} {after}");

    press_button(&mut window);
    assert!(window.find("Pages").is_none(), "put away");
    press_button(&mut window);
    assert!(window.find("Pages").is_some());
    assert!(
        (thumbnail(&window) - after).abs() < 1.0,
        "as wide as before"
    );
}
