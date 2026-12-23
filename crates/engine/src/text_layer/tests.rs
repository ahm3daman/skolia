use std::path::PathBuf;
use std::time::Duration;

use super::*;
use crate::test_support::{build_pdf_with, engine, write_fixture};
use crate::{Change, EngineHandle, TextChar};

fn word(text: &str, start: (f32, f32), end: (f32, f32), top: (f32, f32)) -> Word {
    Word {
        text: text.into(),
        start,
        end,
        top,
    }
}

/// A level word with its box at `(left, bottom, right, top)`.
fn level(text: &str, (left, bottom, right, top): (f32, f32, f32, f32)) -> Word {
    word(text, (left, bottom), (right, bottom), (left, top))
}

fn layer(page_index: u32, words: Vec<Word>) -> TextLayer {
    TextLayer {
        pages: vec![PageWords { page_index, words }],
        progress: Arc::default(),
    }
}

fn read(handle: &EngineHandle, doc: u64, page: u32) -> (Vec<u8>, Vec<TextChar>) {
    let page = handle.request_render(doc, page, 400, None, 0, Arc::default());
    let page = page
        .recv_timeout(Duration::from_secs(60))
        .expect("engine should reply")
        .expect("should render");
    (page.rgba, page.chars)
}

fn text(chars: &[TextChar]) -> String {
    chars.iter().map(|c| c.ch).collect()
}

/// The box round all of `chars`.
fn around(chars: &[TextChar]) -> (f32, f32, f32, f32) {
    chars
        .iter()
        .filter_map(|c| c.rect)
        .fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |a, b| {
            (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))
        })
}

#[track_caller]
fn assert_near(got: (f32, f32, f32, f32), want: (f32, f32, f32, f32)) {
    // The letters' ink is laid on the word; their boxes reach a little further to either side.
    let wide = (got.0 - want.0).abs().max((got.2 - want.2).abs());
    let high = (got.1 - want.1).abs().max((got.3 - want.3).abs());
    assert!(wide < 2.5 && high < 0.6, "{got:?} for {want:?}");
}

/// Pages of one filled square, each with `extra` in its dictionary, all sharing one resource
/// dictionary. `content` draws them; the last page prints "real" instead.
fn squares(extra: &[&str], content: &str) -> Vec<u8> {
    let count = extra.len();
    let object = |i: usize| count + 3 + i;
    let mut pages: Vec<String> = extra
        .iter()
        .map(|extra| {
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 400] {extra} \
                 /Resources {} 0 R /Contents {} 0 R >>",
                object(0),
                object(1)
            )
        })
        .collect();
    if let Some(last) = pages.last_mut() {
        *last = last.replace(
            &format!("/Contents {} 0 R", object(1)),
            &format!("/Contents {} 0 R", object(2)),
        );
    }
    let stream = |s: &str| format!("<< /Length {} >>\nstream\n{s}\nendstream", s.len());
    build_pdf_with(
        &pages,
        &[
            format!("<< /Font << /F1 {} 0 R >> >>", object(3)),
            stream(content),
            stream("BT /F1 24 Tf 72 300 Td (real) Tj ET"),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Times-Roman >>".into(),
        ],
    )
}

#[test]
fn a_box_is_laid_over_a_leaning_word() {
    let natural = Natural {
        left: 0.0,
        right: 2.0,
        bottom: -0.2,
        top: 0.8,
    };
    let leaning = word("ab", (10.0, 10.0), (50.0, 12.0), (9.5, 20.0));
    let [a, b, c, d, e, f] = fit(&natural, &leaning).expect("a matrix");
    let at = |x: f32, y: f32| (a * x + c * y + e, b * x + d * y + f);
    for (got, want) in [
        (at(0.0, -0.2), leaning.start),
        (at(2.0, -0.2), leaning.end),
        (at(0.0, 0.8), leaning.top),
    ] {
        assert!((got.0 - want.0).abs() < 0.01 && (got.1 - want.1).abs() < 0.01);
    }
    let nothing = word("ab", (10.0, 10.0), (10.0, 10.0), (10.0, 20.0));
    assert_eq!(fit(&natural, &nothing), None);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn words_lie_where_they_were_read_on_every_kind_of_page_and_nothing_looks_different() {
    // The content leaves its scale and place behind, as many scanning programs' does.
    let left_behind = "0.24 0 0 0.24 30 50 cm 0 0 0 rg 100 100 300 300 re f";
    let pages = [
        "",
        "/Rotate 90",
        "/Rotate 180",
        "/Rotate 270",
        "/CropBox [40 60 260 380]",
        "/Rotate 90 /CropBox [40 60 260 380]",
        // In place of the box before it.
        "/MediaBox [0 1000 300 1400]",
        "",
    ];
    let handle = engine();
    let file = write_fixture(&squares(&pages, left_behind));
    let (doc, info) = handle.open(file.path().to_owned()).expect("should open");
    let last = pages.len() as u32 - 1;
    let before: Vec<_> = (0..=last).map(|i| read(&handle, doc, i)).collect();
    assert_eq!(text(&before[last as usize].1), "real");

    let (first, second) = ((20.0, 150.0, 80.0, 162.0), (90.0, 150.0, 130.0, 162.0));
    let words = || vec![level("Hello", first), level("Ägypt’s", second)];
    let layer = TextLayer {
        pages: (0..=last)
            .map(|page_index| PageWords {
                page_index,
                words: words(),
            })
            .collect(),
        progress: Arc::default(),
    };
    for round in 0..2 {
        let change = Change::AddText(layer.clone());
        handle
            .save(doc, file.path().to_owned(), change)
            .expect("should save");
        for (i, (pixels, _)) in (0..).zip(&before) {
            let (now, chars) = read(&handle, doc, i);
            assert!(now == *pixels, "page {i} looks different");
            // Asked, as a double exactly over the first is not read back.
            assert_eq!(handle.scan(doc, i, 100).expect("page"), None, "page {i}");
            if i == last {
                assert_eq!(text(&chars), "real", "a page with text is left alone");
                continue;
            }
            assert_eq!(text(&chars), "Hello Ägypt’s", "page {i}, round {round}");
            assert_near(around(&chars[..5]), first);
            assert_near(around(&chars[6..]), second);
        }
    }
    let (_, again) = handle.open(file.path().to_owned()).expect("should reopen");
    assert_eq!(again.page_sizes, info.page_sizes);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn every_letter_said_to_be_held_comes_back_and_the_others_are_question_marks() {
    let held: Vec<char> = ('!'..='\u{2FFF}').filter(|&c| holds(c)).collect();
    assert!(held.len() > 200);
    let handle = engine();
    let file = write_fixture(&squares(&["", ""], ""));
    let (doc, _) = handle.open(file.path().to_owned()).expect("should open");
    let mut words: Vec<Word> = held
        .chunks(10)
        .zip(0u16..)
        .map(|(letters, i)| {
            let bottom = 380.0 - 14.0 * f32::from(i);
            let letters: String = letters.iter().collect();
            level(&letters, (20.0, bottom, 120.0, bottom + 10.0))
        })
        .collect();
    words.push(level("Erd\u{151}s", (20.0, 5.0, 60.0, 15.0)));
    handle
        .save(
            doc,
            file.path().to_owned(),
            Change::AddText(layer(0, words)),
        )
        .expect("should save");
    let read = text(&read(&handle, doc, 0).1);
    let lost: String = held.iter().filter(|&&c| !read.contains(c)).collect();
    assert_eq!(lost, "");
    assert!(read.ends_with("Erd?s"), "{read}");
    handle.open(file.path().to_owned()).expect("should reopen");
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_cancelled_or_failed_one_leaves_the_file_as_it_was() {
    let handle = engine();
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("scan.pdf");
    let original = squares(&["", "", ""], "");
    std::fs::write(&path, &original).expect("write");
    let (doc, _) = handle.open(path.clone()).expect("should open");
    let words = vec![level("Hello", (20.0, 150.0, 80.0, 162.0))];

    let cancelled = layer(0, words.clone());
    cancelled.progress.cancel.store(true, Ordering::Relaxed);
    let result = handle.save(doc, path.clone(), Change::AddText(cancelled));
    assert!(matches!(result, Err(EngineError::Cancelled)));

    // The second page is not there: the first one must not be written either.
    let mut failing = layer(0, words.clone());
    failing.pages.push(PageWords {
        page_index: 9,
        words,
    });
    assert!(handle
        .save(doc, path.clone(), Change::AddText(failing))
        .is_err());
    assert_eq!(std::fs::read(&path).expect("read"), original);
    let left = std::fs::read_dir(dir.path()).expect("folder").count();
    assert_eq!(left, 1, "nothing left beside it");
    assert_eq!(text(&read(&handle, doc, 0).1), "", "and still in use");
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn pages_are_drawn_while_a_long_one_is_written() {
    let handle = engine();
    let file = write_fixture(&squares(&[""; 201], ""));
    let (doc, _) = handle.open(file.path().to_owned()).expect("should open");
    let words: Vec<Word> = (0..200u16)
        .map(|i| {
            let (x, y) = (f32::from(i % 10) * 28.0, f32::from(i / 10) * 15.0);
            level("word", (x, y, x + 25.0, y + 10.0))
        })
        .collect();
    let layer = TextLayer {
        pages: (0..200)
            .map(|page_index| PageWords {
                page_index,
                words: words.clone(),
            })
            .collect(),
        progress: Arc::default(),
    };
    let progress = layer.progress.clone();
    let (saving, path) = (handle.clone(), file.path().to_owned());
    let save = std::thread::spawn(move || saving.save(doc, path, Change::AddText(layer)));
    while progress.done.load(Ordering::Relaxed) == 0 {
        std::thread::sleep(Duration::from_millis(1));
    }
    let (_, chars) = read(&handle, doc, 200);
    let done = progress.done.load(Ordering::Relaxed);
    assert_eq!(text(&chars), "real");
    assert!(done < 200, "drawn only once all was written");
    // What another program saves meanwhile is not written over.
    let theirs = squares(&["", ""], "");
    std::fs::write(file.path(), &theirs).expect("write");
    let result = save.join().expect("no panic");
    let said = result.expect_err("changed").to_string();
    assert!(said.contains("another program changed"), "{said}");
    assert_eq!(std::fs::read(file.path()).expect("read"), theirs);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn only_pages_without_text_are_drawn_for_reading_and_as_they_are_displayed() {
    let handle = engine();
    let corpus = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus");
    let (doc, _) = handle
        .open(corpus.join("scan_book.pdf"))
        .expect("should open");
    let scan = |page, side| handle.scan(doc, page, side).expect("should draw");
    assert_eq!(scan(3, 10_000), None, "it has text");
    // Page 3 is put right by its /Rotate.
    let page = scan(2, 10_000).expect("a scan");
    assert_eq!((page.width, page.height), (1200, 1800));
    assert_eq!(page.size, (432.0, 648.0));
    assert_eq!(page.grey.len(), 1200 * 1800);
    let dark = |x: usize, y: usize| page.grey[y * 1200 + x] < 128;
    let row = |y| (0..1200).filter(|&x| dark(x, y)).count();
    // Lines of print with white between them, and not columns.
    let white = (0..1800).filter(|&y| row(y) == 0).count();
    assert!((900..1750).contains(&white), "{white} white rows");
    let small = scan(2, 900).expect("a scan");
    assert_eq!((small.width, small.height), (600, 900));
    assert!(handle.scan(doc, 9, 900).is_err());
}
