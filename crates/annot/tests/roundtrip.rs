//! Write, save, reopen and compare, on copies of the corpus in a temp dir.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use engine::{
    Change, DocHandle, EngineError, EngineHandle, Highlight, Mark, RenderedPage, TextChar,
};
use tempfile::TempDir;

/// Area highlights.
#[path = "roundtrip/area.rs"]
mod area;
/// Pen strokes.
#[path = "roundtrip/ink.rs"]
mod ink;
/// Comments and text boxes.
#[path = "roundtrip/notes.rs"]
mod notes;
/// Underlines, strike-outs and squares.
#[path = "roundtrip/shapes.rs"]
mod shapes;

const YELLOW: [u8; 3] = [255, 224, 120];
const WIDTH: u32 = 1200;

type Rect = (f32, f32, f32, f32);

/// The one engine of this test binary: Pdfium can only be initialised once per process.
fn engine() -> &'static EngineHandle {
    static ENGINE: OnceLock<EngineHandle> = OnceLock::new();
    ENGINE.get_or_init(|| {
        let dll = root().join("vendor/pdfium/bin/pdfium.dll");
        EngineHandle::spawn(&dll).expect("run scripts/get-pdfium.ps1 first")
    })
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A corpus file copied to a temp dir, opened.
struct Copy {
    dir: TempDir,
    path: PathBuf,
    doc: DocHandle,
    sizes: Vec<(f32, f32)>,
}

fn copy_of(name: &str) -> Copy {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join(name);
    std::fs::copy(root().join("tests/corpus").join(name), &path).expect("copy the corpus file");
    let (doc, info) = engine().open(path.clone()).expect("should open");
    Copy {
        dir,
        path,
        doc,
        sizes: info.page_sizes,
    }
}

fn render(copy: &Copy, page: u32) -> RenderedPage {
    render_of(copy.doc, page)
}

fn render_of(doc: DocHandle, page: u32) -> RenderedPage {
    engine()
        .request_render(doc, page, WIDTH, None, 0, Arc::new(AtomicBool::new(false)))
        .recv()
        .expect("engine should reply")
        .expect("should render")
}

/// The rect of the first `count` boxed characters, which lie on one line.
fn first_run(chars: &[TextChar], count: usize) -> Rect {
    chars
        .iter()
        .filter_map(|c| c.rect)
        .take(count)
        .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
        .expect("the page has text")
}

/// The RGB of every pixel of `page` inside `rect`.
fn pixels(page: &RenderedPage, (width, height): (f32, f32), rect: Rect) -> Vec<[u8; 3]> {
    let scale = page.width as f32 / width;
    let columns = (rect.0 * scale).ceil() as u32..(rect.2 * scale) as u32;
    let rows = ((height - rect.3) * scale).ceil() as u32..((height - rect.1) * scale) as u32;
    rows.flat_map(|y| {
        columns.clone().map(move |x| {
            let at = ((y * page.width + x) * 4) as usize;
            [page.rgba[at], page.rgba[at + 1], page.rgba[at + 2]]
        })
    })
    .collect()
}

fn save(copy: &Copy, highlights: Vec<Highlight>) {
    engine()
        .save_highlights(copy.doc, copy.path.clone(), highlights)
        .expect("should save");
}

fn saved_text(copy: &Copy) -> String {
    String::from_utf8_lossy(&std::fs::read(&copy.path).expect("read back")).into_owned()
}

/// Highlights the first `count` characters of `page`, saves, reopens and checks what shows there.
fn highlight_and_check(name: &str, page: u32, count: usize) -> Copy {
    let copy = copy_of(name);
    let size = copy.sizes[page as usize];
    let before = render(&copy, page);
    let rect = first_run(&before.chars, count);
    assert!(pixels(&before, size, rect).contains(&[255, 255, 255]));

    save(
        &copy,
        vec![annot::highlight(page, &[rect], YELLOW).expect("one line")],
    );

    // The same handle now shows the saved file, and so does a fresh open of it.
    let again = engine().open(copy.path.clone()).expect("should reopen").0;
    let fresh = Copy {
        dir: tempfile::tempdir().expect("temp dir"),
        path: copy.path.clone(),
        doc: again,
        sizes: copy.sizes.clone(),
    };
    for shown in [render(&copy, page), render(&fresh, page)] {
        let inside = pixels(&shown, size, rect);
        assert!(inside.contains(&YELLOW), "{name} page {page}: no colour");
        assert!(
            !inside.contains(&[255, 255, 255]),
            "{name} page {page}: the highlight does not cover the run"
        );
        assert!(
            inside.iter().any(|p| p.iter().all(|&v| v < 60)),
            "{name} page {page}: the text is no longer black"
        );
        assert_eq!(
            shown.chars, before.chars,
            "the page's own text is untouched"
        );
    }
    drop(fresh.dir);
    copy
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_highlight_is_saved_as_a_standard_annotation() {
    let copy = highlight_and_check("plain.pdf", 0, 12);
    let text = saved_text(&copy);
    for entry in [
        "/Subtype/Highlight",
        "/QuadPoints[",
        "/C[",
        "/F 4",
        "/M(D:",
        "/CreationDate(D:",
        "/T(Skolia)",
        "/AP<<",
        "/Multiply",
    ] {
        assert!(text.contains(entry), "missing {entry}");
    }
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_highlight_lands_on_the_text_of_a_rotated_page() {
    for page in 0..4 {
        highlight_and_check("rotated.pdf", page, 4);
    }
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_highlight_lands_on_the_text_of_a_cropped_page() {
    highlight_and_check("cropbox.pdf", 0, 12);
}

fn remove(copy: &Copy, page_index: u32, mark: Mark) -> Result<(), EngineError> {
    let change = Change::Remove { page_index, mark };
    engine().save(copy.doc, copy.path.clone(), change)
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn removing_one_highlight_leaves_the_other_and_the_text() {
    let copy = copy_of("plain.pdf");
    let before = render(&copy, 0);
    let size = copy.sizes[0];
    let boxes: Vec<Rect> = before.chars.iter().filter_map(|c| c.rect).collect();
    let (first, last) = (boxes[0], boxes[boxes.len() - 1]);
    save(
        &copy,
        [first, last]
            .into_iter()
            .map(|rect| annot::highlight(0, &[rect], YELLOW).expect("a line"))
            .collect(),
    );
    let marks = render(&copy, 0).marks;
    assert_eq!(marks.len(), 2);
    assert!(marks[0].text.is_empty());

    remove(&copy, 0, marks[0].clone()).expect("should remove");

    let after = render(&copy, 0);
    assert_eq!(after.marks.len(), 1);
    assert_eq!(after.marks[0].rects, marks[1].rects);
    assert!(!pixels(&after, size, first).contains(&YELLOW));
    assert!(pixels(&after, size, last).contains(&YELLOW));
    assert_eq!(
        after.chars, before.chars,
        "the page's own text is untouched"
    );
    assert_eq!(saved_text(&copy).matches("/Subtype/Highlight").count(), 1);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_highlight_is_removed_from_a_rotated_page() {
    for page in 0..4 {
        let copy = highlight_and_check("rotated.pdf", page, 4);
        // The handle the highlight was saved through.
        let marks = render(&copy, page).marks;
        assert_eq!(marks.len(), 1, "page {page}");
        remove(&copy, page, marks[0].clone()).expect("should remove");
        assert_eq!(render(&copy, page).marks, Vec::new());
    }
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_stale_removal_changes_nothing() {
    let copy = copy_of("plain.pdf");
    let line = annot::highlight(0, &[(72.0, 600.0, 200.0, 610.0)], YELLOW).expect("a line");
    save(&copy, vec![line]);
    let mark = render(&copy, 0).marks.remove(0);
    let saved = std::fs::read(&copy.path).expect("read");

    let elsewhere = Mark {
        rects: vec![(72.0, 500.0, 200.0, 510.0)],
        ..mark.clone()
    };
    assert!(remove(&copy, 0, elsewhere).is_err());
    assert_eq!(std::fs::read(&copy.path).expect("read"), saved);

    remove(&copy, 0, mark.clone()).expect("should remove");
    assert!(remove(&copy, 0, mark).is_err(), "it is gone already");
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_highlight_shows_in_an_encrypted_file() {
    highlight_and_check("encrypted_empty_password.pdf", 0, 4);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_broken_file_is_saved_whole_or_left_alone() {
    let copy = copy_of("broken_xref.pdf");
    let original = std::fs::read(&copy.path).expect("read");
    let pages = copy.sizes.len();
    let made = annot::highlight(0, &[(72.0, 600.0, 200.0, 610.0)], YELLOW).expect("a line");
    match engine().save_highlights(copy.doc, copy.path.clone(), vec![made]) {
        Ok(()) => {
            let (_doc, info) = engine().open(copy.path.clone()).expect("should reopen");
            assert_eq!(info.page_sizes.len(), pages);
            assert!(saved_text(&copy).contains("/Subtype/Highlight"));
        }
        Err(_) => assert_eq!(std::fs::read(&copy.path).expect("read"), original),
    }
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn several_lines_make_one_annotation_and_overlaps_are_kept() {
    let copy = copy_of("plain.pdf");
    let page = render(&copy, 0);
    let boxes: Vec<Rect> = page.chars.iter().filter_map(|c| c.rect).collect();
    let (first, second) = (boxes[0], boxes[boxes.len() - 1]);
    let two_lines = annot::highlight(0, &[first, second], YELLOW).expect("lines");
    let over_the_first = annot::highlight(0, &[first], [168, 230, 196]).expect("a line");

    save(&copy, vec![two_lines]);
    save(&copy, vec![over_the_first]);

    let text = saved_text(&copy);
    assert_eq!(text.matches("/Subtype/Highlight").count(), 2);
    let quads = text
        .split("/QuadPoints[")
        .skip(1)
        .map(|rest| {
            rest.split(']')
                .next()
                .unwrap_or("")
                .split_whitespace()
                .count()
                / 8
        })
        .collect::<Vec<_>>();
    assert_eq!(quads, [2, 1]);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_thousand_highlights_on_one_page_survive() {
    let copy = copy_of("plain.pdf");
    let highlights: Vec<Highlight> = (0..1000)
        .map(|i| {
            let left = 50.0 + (i % 100) as f32 * 5.0;
            let bottom = 100.0 + (i / 100) as f32 * 20.0;
            annot::highlight(0, &[(left, bottom, left + 4.0, bottom + 10.0)], YELLOW)
                .expect("a line")
        })
        .collect();
    let start = Instant::now();
    save(&copy, highlights);
    println!("saved 1000 highlights in {:?}", start.elapsed());
    assert_eq!(
        saved_text(&copy).matches("/Subtype/Highlight").count(),
        1000
    );
    render(&copy, 0);
}

/// Every file in the temp dir but the document itself.
fn beside(copy: &Copy) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(copy.dir.path())
        .expect("list the temp dir")
        .map(|entry| entry.expect("entry").file_name().to_string_lossy().into())
        .filter(|name: &String| !copy.path.ends_with(name))
        .collect();
    names.sort();
    names
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn the_backup_holds_the_file_as_opened_and_goes_on_the_next_open() {
    let copy = copy_of("plain.pdf");
    let original = std::fs::read(&copy.path).expect("read");
    let line = |bottom| {
        annot::highlight(0, &[(72.0, bottom, 200.0, bottom + 10.0)], YELLOW).expect("a line")
    };
    save(&copy, vec![line(600.0)]);
    save(&copy, vec![line(560.0)]);
    assert_eq!(beside(&copy), ["plain.pdf.skolia.bak"]);
    let backup = copy.dir.path().join("plain.pdf.skolia.bak");
    assert_eq!(std::fs::read(backup).expect("read the backup"), original);

    engine().open(copy.path.clone()).expect("should reopen");
    assert_eq!(beside(&copy), Vec::<String>::new());
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_save_that_fails_leaves_the_file_and_the_document_as_they_were() {
    let copy = copy_of("plain.pdf");
    let original = std::fs::read(&copy.path).expect("read");
    let made = annot::highlight(0, &[(72.0, 600.0, 200.0, 610.0)], YELLOW).expect("a line");
    let try_save = |highlight: Highlight| {
        engine().save_highlights(copy.doc, copy.path.clone(), vec![highlight])
    };

    // No such page.
    let missing = Highlight {
        page_index: 99,
        ..made.clone()
    };
    assert!(try_save(missing).is_err());

    // A read-only file.
    let mut permissions = std::fs::metadata(&copy.path)
        .expect("metadata")
        .permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&copy.path, permissions.clone()).expect("lock");
    assert!(try_save(made.clone()).is_err());
    #[allow(clippy::permissions_set_readonly_false)] // Windows only; this undoes the lock.
    permissions.set_readonly(false);
    std::fs::set_permissions(&copy.path, permissions).expect("unlock");

    assert_eq!(std::fs::read(&copy.path).expect("read"), original);
    assert_eq!(beside(&copy), Vec::<String>::new());
    render(&copy, 0);
    assert!(try_save(made).is_ok(), "the document is still usable");
}

#[cfg(windows)]
#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_file_another_program_holds_is_left_alone() {
    use std::os::windows::fs::OpenOptionsExt;

    let copy = copy_of("plain.pdf");
    let original = std::fs::read(&copy.path).expect("read");
    // Shared for reading only, so it cannot be replaced.
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&copy.path)
        .expect("hold the file");
    let made = annot::highlight(0, &[(72.0, 600.0, 200.0, 610.0)], YELLOW).expect("a line");
    assert!(engine()
        .save_highlights(copy.doc, copy.path.clone(), vec![made])
        .is_err());
    drop(held);

    assert_eq!(std::fs::read(&copy.path).expect("read"), original);
    assert!(!beside(&copy).iter().any(|name| name.ends_with(".tmp")));
    render(&copy, 0);
}
