//! Laying out a text box and drawing its lettering as filled outlines (ADR-0006): the
//! appearance needs no font of its own, so it looks the same in every reader.

use std::fmt::Write;

use engine::TextBox;
use ttf_parser::{Face, GlyphId, OutlineBuilder};

use crate::placed;

/// Text size, in points.
const SIZE: f32 = 12.0;
/// From one baseline to the next.
const LEADING: f32 = 14.4;
const PAD: f32 = 2.0;
/// A box grows with its text up to this width, then the text wraps.
const MAX_WIDTH: f32 = 200.0;
/// As narrow as a box can be made: no text letters narrower, so this never widens one.
const MIN_WIDTH: f32 = SIZE + 2.0 * PAD;
/// A width read back from the file is on the engine's grid of eighths of a point, so it may be a
/// little under what its lines were wrapped to.
const SLACK: f32 = 0.25;

/// `width` brought within what a text box can be made on a page `page_width` wide.
pub fn box_width(width: f32, page_width: f32) -> f32 {
    width.max(MIN_WIDTH).min(page_width)
}

/// A text box holding `text`, its top left at `at` or as near as the `page` allows, lettered in
/// the TrueType or OpenType font `font`. It is `width` wide (see [`box_width`]), or with `None`
/// as wide as the text asks, and `min_height` tall or as tall as its text if that is more. `None`
/// if the font cannot be read.
pub fn text_box(
    font: &[u8],
    page_index: u32,
    at: (f32, f32),
    page: (f32, f32),
    text: &str,
    width: Option<f32>,
    min_height: f32,
) -> Option<TextBox> {
    let face = Face::parse(font, 0).ok()?;
    let scale = SIZE / f32::from(face.units_per_em());
    let advance = |ch| {
        let units = face.glyph_hor_advance(glyph(&face, ch)).unwrap_or(0);
        f32::from(units) * scale
    };
    let printable: String = text
        .replace('\t', "    ")
        .chars()
        .filter(|&c| c == '\n' || !c.is_control())
        .collect();
    let width = width.map(|width| box_width(width, page.0));
    let widest = width.map_or(MAX_WIDTH.min(page.0), |width| width + SLACK);
    let lines = wrap(&printable, widest - 2.0 * PAD, advance);

    let longest = lines
        .iter()
        .map(|line| line.trim_end().chars().map(advance).sum::<f32>())
        .fold(SIZE, f32::max);
    let ascent = f32::from(face.ascender()) * scale;
    let descent = -f32::from(face.descender()) * scale;
    let fit = 2.0 * PAD + ascent + descent + (lines.len() - 1) as f32 * LEADING;
    let height = fit.max(min_height.min(page.1));
    let width = width.unwrap_or(longest + 2.0 * PAD);

    let mut paths = String::new();
    for (number, line) in lines.iter().enumerate() {
        let baseline = height - PAD - ascent - number as f32 * LEADING;
        let mut x = PAD;
        for ch in line.chars() {
            let mut pen = Pen {
                out: &mut paths,
                origin: (x, baseline),
                scale,
                at: (0.0, 0.0),
            };
            face.outline_glyph(glyph(&face, ch), &mut pen);
            x += advance(ch);
        }
    }
    let appearance = if paths.is_empty() {
        paths
    } else {
        format!("0 g\n{paths}f\n")
    };
    Some(TextBox {
        page_index,
        rect: placed(at, (width, height), page),
        text: text.to_owned(),
        appearance,
    })
}

/// The glyph for `ch`; the font's "missing" glyph for one it lacks, and for the scripts that
/// would come out unjoined and back to front without a shaper (Hebrew, Arabic and their kin).
fn glyph(face: &Face, ch: char) -> GlyphId {
    let shaped =
        matches!(ch, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{feff}');
    face.glyph_index(ch)
        .filter(|_| !shaped)
        .unwrap_or(GlyphId(0))
}

/// `text` cut into lines no wider than `max`: at spaces, and within a word only if the word
/// alone is too wide. Never empty.
fn wrap(text: &str, max: f32, advance: impl Fn(char) -> f32) -> Vec<String> {
    let width = |s: &str| s.chars().map(&advance).sum::<f32>();
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        let mut used = 0.0;
        for (number, word) in paragraph.split(' ').enumerate() {
            let space = if number == 0 { 0.0 } else { advance(' ') };
            let needed = width(word);
            if used + space + needed <= max {
                if number > 0 {
                    line.push(' ');
                }
                line.push_str(word);
                used += space + needed;
                continue;
            }
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
                used = 0.0;
            }
            for ch in word.chars() {
                if !line.is_empty() && used + advance(ch) > max {
                    lines.push(std::mem::take(&mut line));
                    used = 0.0;
                }
                line.push(ch);
                used += advance(ch);
            }
        }
        lines.push(line);
    }
    lines
}

/// Writes one glyph's outline as PDF path operators, in points.
struct Pen<'a> {
    out: &'a mut String,
    origin: (f32, f32),
    scale: f32,
    /// The current point, in font units.
    at: (f32, f32),
}

impl Pen<'_> {
    fn operator(&mut self, points: &[(f32, f32)], operator: char) {
        for &(x, y) in points {
            let x = self.origin.0 + x * self.scale;
            let y = self.origin.1 + y * self.scale;
            // Writing to a String cannot fail.
            let _ = write!(self.out, "{x:.2} {y:.2} ");
        }
        self.out.push(operator);
        self.out.push('\n');
    }
}

impl OutlineBuilder for Pen<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.at = (x, y);
        self.operator(&[(x, y)], 'm');
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.at = (x, y);
        self.operator(&[(x, y)], 'l');
    }

    /// PDF has no quadratic curve, so it becomes the cubic that draws the same.
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let toward = |(x, y): (f32, f32)| (x + (x1 - x) * 2.0 / 3.0, y + (y1 - y) * 2.0 / 3.0);
        let points = [toward(self.at), toward((x, y)), (x, y)];
        self.at = (x, y);
        self.operator(&points, 'c');
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.at = (x, y);
        self.operator(&[(x1, y1), (x2, y2), (x, y)], 'c');
    }

    fn close(&mut self) {
        self.operator(&[], 'h');
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every character one unit wide.
    fn lines(text: &str, max: f32) -> Vec<String> {
        wrap(text, max, |_| 1.0)
    }

    #[test]
    fn text_wraps_at_spaces_and_keeps_its_line_breaks() {
        assert_eq!(lines("one two three", 7.0), ["one two", "three"]);
        assert_eq!(lines("one\n\ntwo", 7.0), ["one", "", "two"]);
        assert_eq!(lines("  in  set", 20.0), ["  in  set"]);
        assert_eq!(lines("", 7.0), [""]);
    }

    #[test]
    fn a_word_too_wide_for_a_line_is_cut() {
        assert_eq!(lines("a abcdefgh b", 3.0), ["a", "abc", "def", "gh", "b"]);
        // However narrow, every line takes a character, so it ends.
        assert_eq!(lines("ab", 0.0), ["a", "b"]);
    }

    fn arial() -> Vec<u8> {
        std::fs::read(r"C:\Windows\Fonts\arial.ttf").expect("Windows has Arial")
    }

    fn lettered(text: &str) -> TextBox {
        sized(text, None)
    }

    fn sized(text: &str, width: Option<f32>) -> TextBox {
        tall(text, width, 0.0)
    }

    fn tall(text: &str, width: Option<f32>, min_height: f32) -> TextBox {
        let (at, page) = ((100.0, 700.0), (600.0, 800.0));
        text_box(&arial(), 0, at, page, text, width, min_height).expect("a box")
    }

    #[test]
    fn a_box_is_as_tall_as_asked_unless_its_text_needs_more() {
        let height = |b: &TextBox| b.rect.3 - b.rect.1;
        let asked = tall("one line", Some(100.0), 90.0);
        assert_eq!((height(&asked), asked.rect.3), (90.0, 700.0));
        // Its words stay at the top of it.
        assert_eq!(tall("Hi", None, 90.0).rect.3, 700.0);
        assert!(height(&tall(&"line\n".repeat(10), Some(100.0), 20.0)) > 100.0);
        assert_eq!(height(&tall("x", None, 9999.0)), 800.0);
    }

    #[test]
    fn a_width_read_back_a_shade_narrow_does_not_wrap_again() {
        for text in ["Hi", "several words in the margin"] {
            let auto = sized(text, None).rect;
            let again = sized(text, Some(auto.2 - auto.0 - 0.125)).rect;
            assert_eq!(again.3 - again.1, auto.3 - auto.1, "{text}");
        }
    }

    #[test]
    fn a_box_given_a_width_is_that_wide_and_wraps_to_it() {
        let text = "several words in the margin";
        let (auto, narrow, wide) = (
            sized(text, None),
            sized(text, Some(60.0)),
            sized(text, Some(400.0)),
        );
        let width = |b: &TextBox| b.rect.2 - b.rect.0;
        let height = |b: &TextBox| b.rect.3 - b.rect.1;
        assert_eq!((width(&narrow), width(&wide)), (60.0, 400.0));
        assert!(height(&narrow) > height(&auto));
        assert_eq!(height(&wide), height(&auto));
        assert_eq!((narrow.rect.0, narrow.rect.3), (100.0, 700.0));
        assert_eq!(width(&sized(text, Some(1.0))), MIN_WIDTH);
        assert_eq!(width(&sized(text, Some(9999.0))), 600.0);
    }

    #[test]
    fn a_box_grows_with_its_text_and_stays_on_the_page() {
        let short = lettered("Hi").rect;
        assert_eq!((short.0, short.3), (100.0, 700.0));
        let long = lettered(&"word ".repeat(100)).rect;
        assert!(long.2 - long.0 <= MAX_WIDTH && long.2 - long.0 > short.2 - short.0);
        assert!(long.3 - long.1 > 5.0 * (short.3 - short.1));

        let corner =
            text_box(&arial(), 0, (599.0, 1.0), (600.0, 800.0), "edge", None, 0.0).expect("a box");
        assert!(corner.rect.2 <= 600.0 && corner.rect.1 >= 0.0);
    }

    #[test]
    fn lettering_is_filled_outlines_with_no_font() {
        let drawn = lettered("Aq \u{3b1}\u{3b2} \u{2211}");
        assert!(drawn.appearance.starts_with("0 g\n"));
        assert!(drawn.appearance.ends_with("h\nf\n"));
        assert!(drawn.appearance.contains(" c\n"), "curves");
        assert!(!drawn.appearance.contains("Tf"));
        assert_eq!(drawn.text, "Aq \u{3b1}\u{3b2} \u{2211}");
        // Nothing to draw, nothing to fill.
        assert_eq!(lettered(" ").appearance, "");
    }

    #[test]
    fn a_character_that_cannot_be_drawn_shows_as_missing_not_as_nothing() {
        let missing = lettered("\u{4e2d}").appearance;
        assert!(!missing.is_empty());
        // Arabic is in Arial, but unjoined and back to front it would mislead.
        assert_eq!(lettered("\u{645}").appearance, missing);
    }

    #[test]
    fn an_unreadable_font_makes_no_box() {
        assert_eq!(
            text_box(b"not a font", 0, (0.0, 0.0), (10.0, 10.0), "x", None, 0.0),
            None
        );
    }
}
