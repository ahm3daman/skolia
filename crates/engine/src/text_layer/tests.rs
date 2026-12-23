use std::path::PathBuf;
use std::time::Duration;

use super::*;
use crate::test_support::{build_pdf_with, engine, write_fixture};
use crate::{Change, EngineHandle, Rect, SearchUpdate, TextChar};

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

/// The box round all of `rects`.
fn around(rects: impl Iterator<Item = Rect>) -> Rect {
    rects.fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |a, b| {
        (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))
    })
}

#[track_caller]
fn assert_near(got: (f32, f32, f32, f32), want: (f32, f32, f32, f32)) {
    let wide = (got.0 - want.0).abs().max((got.2 - want.2).abs());
    let high = (got.1 - want.1).abs().max((got.3 - want.3).abs());
    assert!(wide < 0.6 && high < 0.6, "{got:?} for {want:?}");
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
fn punctuation_at_the_ends_of_a_word_takes_half_a_letters_room() {
    let cut = |text: &str| -> Vec<(String, f32, f32)> {
        let word = word(text, (10.0, 10.0), (70.0, 16.0), (9.0, 20.0));
        let pieces = pieces(&word);
        for piece in &pieces {
            // They lean as the word does.
            assert!((piece.start.1 - 10.0 - (piece.start.0 - 10.0) / 10.0).abs() < 0.01);
            assert!((piece.top.0 - piece.start.0 + 1.0).abs() < 0.01);
        }
        let whole = pieces.iter().map(|p| p.text.as_str()).collect::<String>();
        assert_eq!(whole, text);
        pieces
            .into_iter()
            .map(|p| (p.text, p.start.0, p.end.0))
            .collect()
    };
    let is = |text: &str, from, to| (text.to_owned(), from, to);
    assert_eq!(
        cut("“You. "),
        [
            is("“", 10.0, 17.5),
            is("You", 17.5, 62.5),
            is(". ", 62.5, 70.0)
        ]
    );
    assert_eq!(cut("don’t "), [is("don’t ", 10.0, 70.0)]);
    assert_eq!(cut("..."), [is("...", 10.0, 70.0)]);
    assert_eq!(cut(""), [is("", 10.0, 70.0)]);
}

#[test]
fn a_box_is_laid_over_a_leaning_word() {
    let leaning = word("ab", (10.0, 10.0), (50.0, 12.0), (9.5, 20.0));
    let [a, b, c, d, e, f] = fit(2.0, &leaning).expect("a matrix");
    let at = |x: f32, y: f32| (a * x + c * y + e, b * x + d * y + f);
    for (got, want) in [
        (at(0.0, 0.0), leaning.start),
        (at(2.0, 0.0), leaning.end),
        (at(0.0, 1.0), leaning.top),
    ] {
        assert!((got.0 - want.0).abs() < 0.01 && (got.1 - want.1).abs() < 0.01);
    }
    let flat = word("ab", (10.0, 10.0), (10.0, 10.0), (10.0, 20.0));
    assert_eq!(fit(2.0, &flat), None);
    assert_eq!(fit(0.0, &leaning), None, "a word without letters");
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
        "/Rotate 180 /CropBox [40 60 260 380]",
        "/Rotate 270 /CropBox [40 60 260 380]",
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
    for (i, size) in (0..last).zip(&info.page_sizes) {
        // The picture that is read is of the page as displayed.
        let scan = handle.scan(doc, i, 10_000).expect("page").expect("no text");
        let (wide, high) = (scan.width as f32 / size.0, scan.height as f32 / size.1);
        assert!(scan.size == *size && (wide - high).abs() < 0.01, "page {i}");
    }

    let (first, second) = ((20.0, 150.0, 80.0, 162.0), (90.0, 150.0, 130.0, 162.0));
    let words = || vec![level("Erdős", first), level("“Łódź.”", second)];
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
            assert_eq!(text(&chars), "Erdős “Łódź.”", "page {i}, round {round}");
            let boxes = |chars: &[TextChar]| around(chars.iter().filter_map(|c| c.rect));
            assert_near(boxes(&chars[..5]), first);
            assert_near(boxes(&chars[6..]), second);
        }
    }
    let (_, again) = handle.open(file.path().to_owned()).expect("should reopen");
    assert_eq!(again.page_sizes, info.page_sizes);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn words_in_any_letters_come_back_and_are_found() {
    let handle = engine();
    let file = write_fixture(&squares(&["", ""], ""));
    let (doc, _) = handle.open(file.path().to_owned()).expect("should open");
    let printed = [
        "Erdős",
        "Łódź",
        "Ägypt’s",
        "“quoted”",
        "π",
        "Ἀθῆναι",
        "α→β",
        "Москва",
        "日本",
        // Two UTF-16 halves.
        "𝔸𝑥",
        "Q≤½€",
    ];
    let words = printed.iter().zip(0u16..).map(|(word, i)| {
        let bottom = 370.0 - 20.0 * f32::from(i);
        level(word, (20.0, bottom, 90.0, bottom + 12.0))
    });
    let change = Change::AddText(layer(0, words.collect()));
    handle
        .save(doc, file.path().to_owned(), change)
        .expect("should save");
    let (_, chars) = read(&handle, doc, 0);
    let read: Vec<String> = text(&chars).split_whitespace().map(Into::into).collect();
    assert_eq!(read, printed);
    for (word, i) in printed.iter().zip(0u16..) {
        let updates = handle.request_search(doc, (*word).to_owned(), Arc::default());
        let hits = updates.iter().filter_map(|update| match update {
            SearchUpdate::Hit(hit) => Some(hit),
            SearchUpdate::Done => None,
        });
        let hits: Vec<_> = hits.collect();
        assert_eq!(hits.len(), 1, "{word}");
        let bottom = 370.0 - 20.0 * f32::from(i);
        // Its punctuation has rects of its own.
        let whole = around(hits[0].rects.iter().copied());
        assert_near(whole, (20.0, bottom, 90.0, bottom + 12.0));
    }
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
