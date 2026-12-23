//! `$...$` in typed notes: finding it, and typesetting it (RaTeX, ADR-0014) on a worker thread
//! into pictures the UI paints.

use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use eframe::egui::{Color32, ColorImage, Context, TextureHandle, TextureOptions, Vec2};
use ratex_layout::{layout, to_display_list, LayoutOptions};
use ratex_render::{render_to_png, RenderOptions};
use ratex_types::color::Color;

/// Longer than any formula typed by hand; a huge one only makes the worker slow.
const LONGEST: usize = 2000;
/// Pixels either way: a bigger picture than this is no formula, and may not fit in a texture.
const BIGGEST: f64 = 2048.0;
/// Pixels of nothing round a picture, so that no edge of a letter is cut.
const PADDING: f32 = 1.0;
const FAILED: &str = "This formula could not be typeset.";

/// A stretch of a note.
#[derive(Debug, PartialEq)]
pub enum Part<'a> {
    /// Words as they are shown: `\$` is a plain `$`.
    Text(String),
    /// What stood between two dollars.
    Maths(&'a str),
}

/// Where the formula opened by the `$` at `open` ends. As in Pandoc, so that prices stay words:
/// no space just inside the dollars and no digit just after the closing one; nor a new line.
fn closing(body: &str, open: usize) -> Option<usize> {
    let bytes = body.as_bytes();
    if bytes.get(open + 1).is_none_or(u8::is_ascii_whitespace) {
        return None;
    }
    let mut i = open + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 1,
            b'\n' => return None,
            b'$' => {
                let spaced = bytes[i - 1].is_ascii_whitespace();
                let price = bytes.get(i + 1).is_some_and(u8::is_ascii_digit);
                return (!spaced && !price).then_some(i);
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// `body` as words and formulas, in order.
pub fn split(body: &str) -> Vec<Part<'_>> {
    let mut parts = Vec::new();
    let mut words = String::new();
    let mut rest = 0;
    while let Some(c) = body[rest..].chars().next() {
        let here = &body[rest..];
        if here.starts_with("\\$") {
            words.push('$');
            rest += 2;
        } else if here.starts_with("$$") {
            words.push_str("$$");
            rest += 2;
        } else if let Some(end) = (c == '$').then(|| closing(body, rest)).flatten() {
            if !words.is_empty() {
                parts.push(Part::Text(std::mem::take(&mut words)));
            }
            parts.push(Part::Maths(&body[rest + 1..end]));
            rest = end + 1;
        } else {
            words.push(c);
            rest += c.len_utf8();
        }
    }
    if !words.is_empty() {
        parts.push(Part::Text(words));
    }
    parts
}

/// A typeset formula, in pixels.
struct Picture {
    image: ColorImage,
    /// From the top of the image down to the line the words stand on.
    ascent: f32,
}

/// `source` at `px` pixels to the em in `color` on nothing, or why not.
fn typeset(source: &str, px: f32, color: Color32) -> Result<Picture, String> {
    if source.len() > LONGEST {
        return Err("This formula is too long to typeset.".into());
    }
    let nodes = ratex_parser::parse(source).map_err(|e| e.to_string())?;
    let [r, g, b, a] = color.to_array().map(|c| f32::from(c) / 255.0);
    let options = LayoutOptions {
        color: Color::new(r, g, b, a),
        ..LayoutOptions::default()
    };
    let boxes = layout(&nodes, &options);
    // Before the drawing commands: a few bytes (a dashed rule a mile high) can ask for billions.
    ratex_layout::validate_layout(&boxes).map_err(|e| e.to_string())?;
    let list = to_display_list(&boxes);
    let em = f64::from(px);
    let room = BIGGEST - 2.0 * f64::from(PADDING);
    if !(list.width * em <= room && (list.height + list.depth) * em <= room) {
        return Err("This formula is too large to show.".into());
    }
    let png = render_to_png(
        &list,
        &RenderOptions {
            font_size: px,
            padding: PADDING,
            background_color: Color::new(0.0, 0.0, 0.0, 0.0),
            ..RenderOptions::default()
        },
    )?;
    let mut reader = png::Decoder::new(png.as_slice())
        .read_info()
        .map_err(|e| e.to_string())?;
    let mut pixels = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut pixels).map_err(|e| e.to_string())?;
    let size = [info.width as usize, info.height as usize];
    if info.color_type != png::ColorType::Rgba || pixels.len() != size[0] * size[1] * 4 {
        return Err(FAILED.into());
    }
    Ok(Picture {
        image: ColorImage::from_rgba_unmultiplied(size, &pixels),
        ascent: PADDING + list.height as f32 * px,
    })
}

/// How `source` looks typeset, to compare with another.
#[cfg(test)]
pub fn drawn(source: &str) -> Result<ColorImage, String> {
    typeset(source, 32.0, Color32::BLACK).map(|picture| picture.image)
}

/// What is known of a formula.
pub enum Formula {
    Waiting,
    /// Its picture; `size` and `ascent` are in pixels.
    Ready {
        texture: TextureHandle,
        size: Vec2,
        ascent: f32,
    },
    Bad(String),
}

/// How the pictures are wanted: pixels to the em (as bits) and colour.
type Look = (u32, Color32);
type Reply = (String, Look, Result<Picture, String>);
/// The worker's two ends.
type Worker = (Sender<(String, Look)>, Receiver<Reply>);

/// The formulas of the notes shown, and the thread that typesets them.
#[derive(Default)]
pub struct Maths {
    worker: Option<Worker>,
    look: Look,
    // shortcut: emptied only with the document, zoom or theme (one picture per formula shown);
    // evict by use if a document with thousands of formulas matters.
    formulas: HashMap<String, Formula>,
}

impl Maths {
    /// `source` at `px` pixels to the em in `color`. Asks for it the first time; the window is
    /// repainted when it arrives.
    pub fn get(&mut self, ctx: &Context, source: &str, px: f32, color: Color32) -> &Formula {
        let look = (px.to_bits(), color);
        if look != self.look {
            self.look = look;
            self.formulas.clear();
        }
        self.collect(ctx);
        if !self.formulas.contains_key(source) {
            let sent = self
                .sender(ctx)
                .is_some_and(|jobs| jobs.send((source.into(), look)).is_ok());
            let formula = match sent {
                true => Formula::Waiting,
                false => Formula::Bad(FAILED.into()),
            };
            self.formulas.insert(source.into(), formula);
        }
        &self.formulas[source]
    }

    /// Whether any picture is still on its way.
    #[cfg(test)]
    pub fn waiting(&self) -> bool {
        self.formulas
            .values()
            .any(|f| matches!(f, Formula::Waiting))
    }

    fn collect(&mut self, ctx: &Context) {
        let Some((_, replies)) = &self.worker else {
            return;
        };
        for (source, look, result) in replies.try_iter() {
            if look != self.look {
                continue;
            }
            let formula = match result {
                Ok(picture) => {
                    let [w, h] = picture.image.size;
                    Formula::Ready {
                        texture: ctx.load_texture("formula", picture.image, TextureOptions::LINEAR),
                        size: Vec2::new(w as f32, h as f32),
                        ascent: picture.ascent,
                    }
                }
                Err(why) => Formula::Bad(why),
            };
            self.formulas.insert(source, formula);
        }
    }

    /// The worker's queue, starting it if it is not running.
    fn sender(&mut self, ctx: &Context) -> Option<&Sender<(String, Look)>> {
        if self.worker.is_none() {
            let (jobs, job_rx) = mpsc::channel::<(String, Look)>();
            let (reply_tx, replies) = mpsc::channel();
            let ctx = ctx.clone();
            thread::Builder::new()
                .name("maths".into())
                // RaTeX stops deep nesting itself, but recurses a long way first.
                .stack_size(8 << 20)
                .spawn(move || {
                    for (source, look) in job_rx {
                        let (px, color) = (f32::from_bits(look.0), look.1);
                        // A bug in the typesetter must not stop the formulas after it.
                        let result = std::panic::catch_unwind(|| typeset(&source, px, color))
                            .unwrap_or_else(|_| Err(FAILED.into()));
                        if reply_tx.send((source, look, result)).is_err() {
                            break;
                        }
                        ctx.request_repaint();
                    }
                })
                .ok()?;
            self.worker = Some((jobs, replies));
        }
        self.worker.as_ref().map(|(jobs, _)| jobs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn maths(body: &str) -> Vec<&str> {
        split(body)
            .into_iter()
            .filter_map(|p| match p {
                Part::Maths(m) => Some(m),
                Part::Text(_) => None,
            })
            .collect()
    }

    #[test]
    fn dollars_round_maths_are_found_and_prices_stay_words() {
        assert_eq!(
            split("so $E=mc^2$, then"),
            [
                Part::Text("so ".into()),
                Part::Maths("E=mc^2"),
                Part::Text(", then".into())
            ]
        );
        assert_eq!(maths("$a$ and $b$"), ["a", "b"]);
        assert_eq!(maths(r"$\$5 + x$"), [r"\$5 + x"]);
        assert_eq!(maths("cost $5, and $x$ here"), ["x"]);
        for words in [
            "$5 and $10",
            "$5-$10",
            "a $ alone",
            "$ x $",
            "$x\ny$",
            "$$x$$",
            "é $",
            "$",
        ] {
            assert_eq!(split(words), [Part::Text(words.into())], "{words:?}");
        }
        assert_eq!(split(r"\$x\$"), [Part::Text("$x$".into())]);
    }

    #[test]
    fn a_set_of_formulas_is_typeset_in_the_colour_asked_for() {
        for source in [
            r"E = mc^2",
            r"\rho_{AB} = \mathrm{Tr}_\phi \left[ U |0\rangle\langle 0| U^\dagger \right]",
            r"\int_{-\infty}^{\infty} e^{-x^2/2}\,dx = \sqrt{2\pi}",
            r"\sum_{n=0}^{\infty} \frac{(-1)^n x^{2n}}{(2n)!} = \cos x",
            r"\begin{pmatrix} a & b \\ c & d \end{pmatrix}^{-1}",
            r"f(x) = \begin{cases} x & x \ge 0 \\ -x & x < 0 \end{cases}",
            r"\mathbb{R}^n \ni \lvert\psi\rangle",
        ] {
            let picture = typeset(source, 20.0, Color32::RED).unwrap_or_else(|e| panic!("{e}"));
            let [w, h] = picture.image.size;
            assert!(
                picture.ascent > 0.0 && picture.ascent <= h as f32,
                "{source}"
            );
            let inked: Vec<_> = picture.image.pixels.iter().filter(|p| p.a() > 0).collect();
            assert!(!inked.is_empty() && inked.len() < w * h, "{source}");
            assert!(inked.iter().all(|p| p.g() == 0 && p.b() == 0), "{source}");
        }
    }

    #[test]
    fn bad_or_hostile_formulas_are_refused_with_a_reason() {
        let nested = format!("{}x{}", "{".repeat(900), "}".repeat(900));
        let fractions = format!("{}x{}", r"\frac{".repeat(150), "}{y}".repeat(150));
        for source in [
            r"\frac{a}{",
            r"\nosuchthing{x}",
            r"\def\a{\a\a}\a",
            r"\rule{9000em}{1em}",
            r"\begin{array}{:c}\rule{1em}{1000000000em}\end{array}",
            &nested,
            &fractions,
            &"x+".repeat(LONGEST),
        ] {
            // On a thread of the worker's size: a test thread is smaller.
            let source = source.to_string();
            let result = thread::Builder::new()
                .stack_size(8 << 20)
                .spawn(move || typeset(&source, 20.0, Color32::BLACK).map(|_| source))
                .unwrap()
                .join()
                .unwrap();
            match result {
                Ok(source) => panic!("typeset {source:.40}"),
                Err(why) => assert!(!why.is_empty()),
            }
        }
    }
}
