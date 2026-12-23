//! From a box on a page to LaTeX on the clipboard: with the real model, and with a made-up one
//! that can be held back, for what may happen while it reads.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::Instant;

use engine::{Progress, Scan};
use tools::latex::{LatexError, Model, Pix2Text};

use super::split::{split, two_files};
use super::*;
use crate::equation::{Equations, Outcome};
use crate::maths::drawn;

const CTRL_SHIFT: Modifiers = Modifiers {
    shift: true,
    ..Modifiers::CTRL
};
const NAMES: [&str; 6] = [
    "fraction",
    "integral",
    "matrix",
    "operators",
    "sum",
    "tensor",
];

/// The corpus's equations, on a page as tall as the window so that all six show, and the place
/// for a database.
fn window() -> (tempfile::TempDir, PathBuf, Driven) {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = copy_to(dir.path(), "equation_pages.pdf");
    let mut window = open_at(&path, Some(dir.path().join("test.db")));
    window.size = vec2(860.0, 1000.0);
    settle(&mut window);
    (dir, path, window)
}

fn copy_to(dir: &Path, name: &str) -> PathBuf {
    let corpus = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus");
    let path = dir.join(name);
    std::fs::copy(corpus.join("equation_pages.pdf"), &path).expect("copy");
    path
}

fn settle(window: &mut Driven) {
    window.rest();
    window.until("the renders", |s| {
        s.view.pending.is_empty() && s.doc.thumb_pending.is_empty()
    });
    window.rest();
}

/// Where the corners of the box round equation `i` of `page` are on screen: its band of the page.
fn band(window: &Driven, page: u32, i: usize) -> (Pos2, Pos2) {
    const GAP: f32 = 8.0;
    let view = &window.app.state.view;
    let area = window.app.state.brush_area.expect("the page list");
    let origin =
        area.min - view.scroll_offset + vec2(0.0, page as f32 * (792.0 * view.scale + GAP));
    let at = |x, y| origin + vec2(x, y) * view.scale;
    let top = 36.0 + 120.0 * i as f32;
    (at(190.0, top + 25.0), at(422.0, top + 95.0))
}

fn boxed(window: &mut Driven, page: u32, i: usize) {
    let (from, to) = band(window, page, i);
    window.press("Area highlight");
    window.drag(from, to);
    window.rest();
    assert!(window.app.state.view.area.is_some(), "a box");
}

fn over(s: &State) -> bool {
    let shown = s.equations.shown.as_ref();
    shown.is_some_and(|e| !matches!(e.outcome, Outcome::Reading))
}

fn known(name: &str) -> String {
    let images = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/equation_images");
    std::fs::read_to_string(images.join(format!("{name}.tex"))).expect("reads")
}

/// The timings printed are of a release build when run with `--release`.
#[test]
#[ignore = "needs vendor/onnxruntime and vendor/models; run `scripts/get-models.ps1` first"]
fn every_corpus_equation_goes_from_its_box_to_the_clipboard() {
    let (_dir, _path, mut window) = window();
    let mut wrong = Vec::new();
    // Text, a scan, and a scan put right by its page's /Rotate.
    for page in 0..3 {
        window.app.state.view.jump_to_page = Some(page);
        settle(&mut window);
        for (i, name) in NAMES.into_iter().enumerate() {
            boxed(&mut window, page, i);
            let before = window.copied.len();
            let start = Instant::now();
            window.key(Key::L, CTRL_SHIFT);
            window.until("the LaTeX", over);
            let took = start.elapsed();
            assert_eq!(window.copied.len(), before + 1, "copied once");
            let got = window.copied[before].clone();
            println!("page {page} {name}: {took:.2?}: {got}");
            // Its own LaTeX looks the same as what was read, pixel for pixel, but for the width of
            // a thin space: the model reads the one before `dx` as `\,` or `\:`.
            let want = drawn(known(name).trim()).expect("typesets");
            if drawn(&got.replace(r"\:", r"\,")).as_ref() != Ok(&want) {
                wrong.push(format!("page {page} {name}: {got}"));
            }
            window.press("Dismiss");
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// What a made-up model has been shown and is to do.
#[derive(Default)]
struct Script {
    seen: Mutex<Vec<Scan>>,
    loads: AtomicUsize,
    /// It does not finish while this is set.
    held: AtomicBool,
    latex: Mutex<String>,
}

struct Scripted(Arc<Script>);

impl Model for Scripted {
    fn read(&mut self, picture: &Scan, progress: &Progress) -> Result<String, LatexError> {
        self.0.seen.lock().expect("no panic").push(picture.clone());
        while self.0.held.load(Relaxed) {
            if progress.cancelled() {
                return Err(LatexError::Cancelled);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok(self.0.latex.lock().expect("no panic").clone())
    }
}

/// Gives `window` a model that reads everything as `x^2`.
fn scripted(window: &mut Driven) -> Arc<Script> {
    let script = Arc::new(Script {
        latex: Mutex::new("x^2".into()),
        ..Script::default()
    });
    let given = script.clone();
    window.app.state.equations = Equations::default();
    window.app.state.equations.load = Arc::new(move || {
        given.loads.fetch_add(1, Relaxed);
        Ok(Box::new(Scripted(given.clone())))
    });
    script
}

impl Script {
    fn last(&self) -> Scan {
        let seen = self.seen.lock().expect("no panic");
        seen.last().expect("a picture").clone()
    }

    fn hold(&self, held: bool) {
        self.held.store(held, Relaxed);
    }
}

fn read(window: &mut Driven) {
    window.key(Key::L, CTRL_SHIFT);
    window.until("the LaTeX", over);
    window.rest();
}

/// Starts a reading that does not end until it is let go.
fn read_held(window: &mut Driven, script: &Script) {
    script.hold(true);
    let before = script.seen.lock().expect("no panic").len();
    window.key(Key::L, CTRL_SHIFT);
    for _ in 0..1000 {
        window.frame(Vec::new());
        if script.seen.lock().expect("no panic").len() > before {
            return;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("the model was never asked");
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn the_key_asks_for_a_box_then_reads_it_and_the_card_shows_both() {
    let (_dir, _path, mut window) = window();
    let script = scripted(&mut window);
    // Nothing boxed: the key takes up the tool, and does not open the library.
    window.key(Key::L, CTRL_SHIFT);
    window.rest();
    assert!(window.app.state.library_view.is_none());
    assert_eq!(window.app.state.tool, Some(MarkKind::Highlight));
    let (from, to) = band(&window, 0, 0);
    window.drag(from, to);
    window.rest();
    read(&mut window);
    assert_eq!(window.copied, ["x^2"]);
    assert_eq!(window.app.state.view.area, None);
    assert!(window.find("x^2").is_some(), "the LaTeX is on the card");
    let equation = window.app.state.equations.shown.as_ref().expect("a card");
    assert!(equation.picture.is_some());
    window.until("the typeset one", |s| !s.equations.maths.waiting());

    // By the button too; the model is loaded only once.
    window.press("Dismiss");
    assert!(window.app.state.equations.shown.is_none());
    *script.latex.lock().expect("no panic") = r"\frac{a}{".into();
    boxed(&mut window, 0, 1);
    window.press("LaTeX");
    window.until("the LaTeX", over);
    window.until("the typesetter", |s| !s.equations.maths.waiting());
    window.rest();
    assert_eq!(window.copied, ["x^2", r"\frac{a}{"]);
    let warning = "This LaTeX could not be typeset: check it.";
    assert!(window.find(warning).is_some());
    assert_eq!(script.loads.load(Relaxed), 1);

    window.key(Key::L, Modifiers::CTRL);
    assert!(window.app.state.library_view.is_some(), "its key still is");
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn what_is_drawn_over_an_equation_is_not_in_its_picture_and_a_turned_page_is_upright() {
    let (_dir, _path, mut window) = window();
    let script = scripted(&mut window);
    boxed(&mut window, 0, 0);
    let area = window.app.state.view.area;
    read(&mut window);
    window.press("Dismiss");
    let plain = script.last();
    assert!(plain.grey.iter().any(|&v| v < 60), "it shows the letters");

    // A highlight and a pen stroke, both in the file.
    window.app.state.view.area = area;
    window.rest();
    window.key(Key::Num1, Modifiers::NONE);
    window.until("the highlight", |s| {
        s.view.area.is_none() && !s.doc.changing && rendered(s)
    });
    let (from, to) = band(&window, 0, 0);
    window.pen_stroke(from.lerp(to, 0.2), from.lerp(to, 0.8));
    window.until("the ink", |s| s.doc.ink.settled() && rendered(s));
    assert_eq!(window.marks(MarkKind::Highlight).len(), 1);
    window.app.state.view.area = area;
    window.rest();
    read(&mut window);
    window.press("Dismiss");
    assert!(script.last() == plain, "the same picture");

    // As the reader sees it: on its side, once they have turned the page.
    window.app.state.view.rotate_request = Some((0, 1));
    settle(&mut window);
    window.app.state.view.area = area;
    window.rest();
    read(&mut window);
    let turned = script.last();
    assert_eq!((turned.width, turned.height), (plain.height, plain.width));
    // The top left pixel is now at the top right.
    let row = |y: usize| &plain.grey[y * plain.width..][..plain.width];
    let last_column = turned.grey.chunks_exact(turned.width);
    assert!(last_column
        .map(|r| r[r.len() - 1])
        .eq(row(0).iter().copied()));
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_slow_reading_never_replaces_what_was_copied_since_and_can_be_cancelled() {
    let (_dir, _path, mut window) = window();
    let script = scripted(&mut window);
    boxed(&mut window, 0, 0);
    read_held(&mut window, &script);
    window.rest();
    assert!(window.find("Reading…").is_some());
    window.app.state.view.selection = Some(Selection {
        anchor: (0, 0),
        head: (0, 0),
    });
    window.frame(vec![Event::Copy]);
    let words = window.copied.clone();
    assert_eq!(words.len(), 1);
    script.hold(false);
    window.until("the LaTeX", over);
    window.rest();
    assert_eq!(window.copied, words, "still what the reader copied");
    let said = "Not copied, as you copied something else meanwhile.";
    assert!(window.find(said).is_some());
    window.app.state.view.selection = None;
    window.press("Copy");
    assert_eq!(window.copied.last().map(String::as_str), Some("x^2"));
    window.press("Dismiss");

    boxed(&mut window, 0, 1);
    read_held(&mut window, &script);
    window.press("Cancel");
    script.hold(false);
    window.rest();
    std::thread::sleep(Duration::from_millis(20));
    window.rest();
    assert!(window.app.state.equations.shown.is_none());
    assert_eq!(window.copied.len(), 2, "nothing more");

    // A second equation takes the place of one still being read.
    boxed(&mut window, 0, 0);
    read_held(&mut window, &script);
    boxed(&mut window, 0, 2);
    script.hold(false);
    read(&mut window);
    assert_eq!(window.copied.len(), 3, "one of the two");
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_reading_outlasts_a_turn_to_the_other_side_and_a_save_but_not_its_document() {
    let dir = tempfile::tempdir().expect("temp dir");
    let db = dir.path().join("test.db");
    let left = copy_to(dir.path(), "left.pdf");
    let right = dir.path().join("plain.pdf");
    let corpus = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus");
    std::fs::copy(corpus.join("plain.pdf"), &right).expect("copy");
    let rect = (190.0, 660.0, 422.0, 740.0);

    let mut window = split(&left, &db);
    let script = scripted(&mut window);
    window.app.state.view.area = Some((0, rect));
    window.rest();
    read(&mut window);
    window.press("Dismiss");
    let equation = script.last();
    drop(window);

    let mut window = two_files(&left, &right, &db);
    let script = scripted(&mut window);
    // On the left, whose equation it is; then the other side is used, and changed.
    window.key(Key::F6, Modifiers::NONE);
    window.rest();
    let doc = window.app.state.doc.handle();
    window.app.state.view.area = Some((0, rect));
    window.rest();
    read_held(&mut window, &script);
    window.key(Key::F6, Modifiers::NONE);
    window.rest();
    assert_ne!(window.app.state.doc.handle(), doc);
    window.app.state.view.area = Some((0, rect));
    window.rest();
    window.key(Key::Num1, Modifiers::NONE);
    window.until("the save", |s| s.view.area.is_none() && !s.doc.changing);
    script.hold(false);
    window.until("the LaTeX", over);
    assert_eq!(window.copied, ["x^2"]);
    assert!(script.last() == equation, "from the side it was asked on");
    window.press("Dismiss");

    // Its document closed: nothing is copied, and it says so.
    window.app.state.view.area = Some((0, rect));
    window.rest();
    read_held(&mut window, &script);
    let asked = window.app.state.doc.handle();
    window.app.state.open_file(copy_to(dir.path(), "third.pdf"));
    window.until("the third file", |s| {
        !s.view.opening && s.doc.handle() != asked
    });
    window.rest();
    let said = "The equation was not read: its document was closed.";
    assert!(window.find(said).is_some());
    script.hold(false);
    window.rest();
    assert!(window.app.state.equations.shown.is_none());
    assert_eq!(window.copied, ["x^2"]);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn without_the_model_it_says_what_is_missing_and_the_rest_works() {
    let (dir, _path, mut window) = window();
    let folder = dir.path().to_owned();
    let runtime = folder.join("onnxruntime.dll");
    window.app.state.equations.load =
        Arc::new(move || Ok(Box::new(Pix2Text::load(&runtime, &folder)?)));
    boxed(&mut window, 0, 0);
    read(&mut window);
    let shown = window.app.state.equations.shown.as_ref().expect("a card");
    let Outcome::Failed(why) = &shown.outcome else {
        panic!("read by nothing");
    };
    assert!(why.contains("onnxruntime.dll is missing"), "{why}");
    assert!(window.copied.is_empty());
    window.press("Dismiss");

    boxed(&mut window, 0, 0);
    window.key(Key::Num1, Modifiers::NONE);
    window.until("the highlight", |s| {
        s.view.area.is_none() && !s.doc.changing && rendered(s)
    });
    // Put there meanwhile, it is found without a new start.
    let script = scripted(&mut window);
    boxed(&mut window, 0, 1);
    read(&mut window);
    assert_eq!(script.loads.load(Relaxed), 1);
    assert_eq!(window.copied, ["x^2"]);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn selected_text_is_read_where_it_is_printed() {
    let (_dir, _path, mut window) = window();
    let script = scripted(&mut window);
    // The last equation, dragged over from end to end.
    let (from, to) = band(&window, 0, 5);
    let y = (from.y + to.y) / 2.0;
    window.drag(pos2(from.x - 20.0, y), pos2(to.x + 20.0, y));
    window.rest();
    assert!(window.app.state.view.selection.is_some());
    window.press("LaTeX");
    window.until("the LaTeX", over);
    let seen = script.last();
    let selected = (seen.size.0, seen.size.1);
    assert!((140.0..240.0).contains(&selected.0), "{selected:?}");
    assert!((20.0..60.0).contains(&selected.1), "{selected:?}");
    // Nothing printed is cut off: the edge of the picture is white.
    let width = seen.width;
    let edge = |i: usize| i < width || [0, width - 1].contains(&(i % width));
    let mut pixels = seen.grey.iter().enumerate();
    assert!(pixels.all(|(i, &v)| v > 200 || !edge(i)), "{selected:?}");
}
