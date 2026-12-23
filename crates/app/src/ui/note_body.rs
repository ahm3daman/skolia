//! A note's words with its formulas set among them. egui lays out text only, so a formula holds
//! its place as a run of no-break spaces of its width and height, and its picture is painted there.

use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{
    pos2, Align, Color32, Rect, Sense, TextStyle, TextureId, Ui, Vec2, WidgetInfo, WidgetType,
};

use crate::maths::{split, Formula, Maths, Part};

/// The em of a formula next to that of the words, so that their letters look the same size.
const EM: f32 = 1.1;
const NBSP: char = '\u{a0}';

/// A picture and the text section that holds its place; sizes in points.
struct Placed {
    section: usize,
    texture: TextureId,
    size: Vec2,
    ascent: f32,
}

/// Shows `body`. A formula still being typeset, or a bad one, shows as typed; a bad one also
/// says what is wrong.
pub(super) fn show(ui: &mut Ui, body: &str, maths: &mut Maths) {
    let parts = split(body);
    if let [Part::Text(words)] = parts.as_slice() {
        ui.label(words);
        return;
    }

    let font = TextStyle::Body.resolve(ui.style());
    let color = ui.visuals().text_color();
    let ppp = ui.ctx().pixels_per_point();
    let width = ui.available_width();
    let probe = ui.fonts(|f| f.layout_no_wrap("x".into(), font.clone(), color));
    let Some(x) = probe.rows.first().and_then(|r| r.glyphs.first()) else {
        return;
    };
    let (ascent, height) = (x.font_ascent, x.font_height);
    // As laid out: egui rounds each to a whole pixel, which adds up along a run.
    let run = NBSP.to_string().repeat(32);
    let run = ui.fonts(|f| f.layout_no_wrap(run, font.clone(), color));
    let space = (run.size().x / 32.0).max(1.0);

    // Centred in the row, so that a tall formula pads the line above and below alike.
    let words_format = TextFormat {
        font_id: font,
        color: Color32::PLACEHOLDER,
        valign: Align::Center,
        ..TextFormat::default()
    };
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    let mut placed = Vec::new();
    let mut wrong = Vec::new();
    for part in parts {
        let source = match part {
            Part::Text(words) => {
                job.append(&words, 0.0, words_format.clone());
                continue;
            }
            Part::Maths(source) => source,
        };
        match maths.get(ui.ctx(), source, font_px(&words_format, ppp), color) {
            Formula::Ready {
                texture,
                size,
                ascent: above,
            } => {
                let room = (width - space).max(1.0);
                let fit = (room / (size.x / ppp)).min(1.0) / ppp;
                let (size, above) = (*size * fit, above * fit);
                let over = (above - ascent)
                    .max((size.y - above) - (height - ascent))
                    .max(0.0);
                // shortcut: in a row with nowhere else to break (a wide formula glued to a
                // word) egui splits the run and the picture overhangs; give it its own row
                // if anyone writes that.
                let spaces = (size.x / space).ceil().max(1.0) as usize;
                let format = TextFormat {
                    line_height: Some(height + 2.0 * over),
                    ..words_format.clone()
                };
                placed.push(Placed {
                    section: job.sections.len(),
                    texture: texture.id(),
                    size,
                    ascent: above,
                });
                job.append(&NBSP.to_string().repeat(spaces), 0.0, format);
            }
            formula => {
                job.append(&format!("${source}$"), 0.0, words_format.clone());
                if let Formula::Bad(why) = formula {
                    wrong.push(why.clone());
                }
            }
        }
    }

    let galley = ui.fonts(|f| f.layout_job(job));
    let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, body));
    if ui.is_rect_visible(rect) {
        ui.painter().galley(rect.min, galley.clone(), color);
        let mut next = placed.iter().peekable();
        for row in &galley.rows {
            let line = row.rect.min.y + ascent + 0.5 * (row.rect.height() - height);
            for glyph in &row.glyphs {
                let Some(p) = next.next_if(|p| p.section == glyph.section_index as usize) else {
                    continue;
                };
                let at = rect.min + Vec2::new(glyph.pos.x, line - p.ascent);
                ui.painter().image(
                    p.texture,
                    Rect::from_min_size(at, p.size),
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    // White leaves the picture's own colours as they are.
                    Color32::WHITE,
                );
            }
        }
    }
    for why in wrong {
        ui.weak(why);
    }
}

fn font_px(words: &TextFormat, ppp: f32) -> f32 {
    words.font_id.size * EM * ppp
}

#[cfg(test)]
mod tests {
    use eframe::egui::{self, Shape};

    use super::*;

    /// The words and the number of pictures painted once every formula has arrived, and how far
    /// past each picture the words go on.
    fn painted(body: &str) -> (String, usize, Vec<f32>) {
        let ctx = egui::Context::default();
        let mut maths = Maths::default();
        for _ in 0..500 {
            let output = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| show(ui, body, &mut maths));
            });
            let mut words = String::new();
            let (mut ends, mut rights) = (Vec::new(), Vec::new());
            for clipped in output.shapes {
                match clipped.shape {
                    Shape::Text(text) => {
                        words.push_str(text.galley.text());
                        for row in &text.galley.rows {
                            for pair in row.glyphs.windows(2) {
                                if pair[0].chr == NBSP && pair[1].chr != NBSP {
                                    ends.push(text.pos.x + pair[1].pos.x);
                                }
                            }
                        }
                    }
                    Shape::Mesh(mesh) if mesh.texture_id != TextureId::default() => {
                        rights.push(mesh.calc_bounds().max.x);
                    }
                    _ => {}
                }
            }
            if !maths.waiting() {
                let gaps = ends.iter().zip(&rights).map(|(end, right)| end - right);
                return (words, rights.len(), gaps.collect());
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("a formula never arrived");
    }

    #[test]
    fn formulas_are_painted_among_the_words_and_bad_ones_show_their_source() {
        let (words, pictures, gaps) = painted("energy $E=mc^2$ and $\\frac{a}{b}$ for $5");
        assert_eq!(pictures, 2);
        // The place held is the picture's width, to within a space or so.
        assert_eq!(gaps.len(), 2);
        assert!(gaps.iter().all(|g| (0.0..6.0).contains(g)), "{gaps:?}");
        assert!(words.starts_with("energy "), "{words}");
        assert!(
            words.ends_with(" for $5") && !words.contains("mc^2"),
            "{words}"
        );

        let (words, pictures, _) = painted("oh $\\frac{a}{$ no");
        assert_eq!(pictures, 0);
        assert!(words.starts_with("oh $\\frac{a}{$ no"), "{words}");
        // The reason follows.
        assert!(words.len() > "oh $\\frac{a}{$ no".len(), "{words}");
    }
}
