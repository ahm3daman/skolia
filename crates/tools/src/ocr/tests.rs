//! A scanned book read by Windows and written back, against its known text.

use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Instant;

use engine::{Change, RenderedPage, TextLayer};

use super::*;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Pdfium can only be initialised once per process.
fn engine() -> EngineHandle {
    static ENGINE: OnceLock<EngineHandle> = OnceLock::new();
    let dll = root().join("vendor/pdfium/bin/pdfium.dll");
    ENGINE
        .get_or_init(|| EngineHandle::spawn(&dll).expect("starts"))
        .clone()
}

/// The chapters of the scanned book, one a page.
fn chapters() -> Vec<String> {
    let text = std::fs::read_to_string(root().join("tests/corpus/scan_book.txt")).expect("text");
    let chapters = text.split("Chapter ").skip(1);
    chapters.map(|c| format!("Chapter {c}")).collect()
}

/// Straight quotes and single spaces, so that only misread letters count.
fn plain(text: &str) -> String {
    let straight = text
        .replace(['\u{201c}', '\u{201d}'], "\"")
        .replace(['\u{2018}', '\u{2019}'], "'");
    straight.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The letters to change in `got` to make it `want`, in percent of `want`.
fn wrong(got: &str, want: &str) -> f64 {
    let (got, want) = (plain(got), plain(want));
    let want: Vec<char> = want.chars().collect();
    let mut row: Vec<usize> = (0..=want.len()).collect();
    for (i, a) in got.chars().enumerate() {
        let mut corner = std::mem::replace(&mut row[0], i + 1);
        for (j, b) in want.iter().enumerate() {
            let next = (corner + usize::from(a != *b))
                .min(row[j] + 1)
                .min(row[j + 1] + 1);
            corner = std::mem::replace(&mut row[j + 1], next);
        }
    }
    100.0 * row[want.len()] as f64 / want.len() as f64
}

fn render(engine: &EngineHandle, doc: DocHandle, page: u32) -> RenderedPage {
    let page = engine.request_render(doc, page, 1200, None, 0, Default::default());
    page.recv().expect("a reply").expect("renders")
}

fn text(page: &RenderedPage) -> String {
    page.chars.iter().map(|c| c.ch).collect()
}

/// How much of the page's ink lies in the boxes of its letters, and how much of the boxes'
/// width is of letters with ink under them, in percent.
fn covered(page: &RenderedPage, points_wide: f32) -> (f32, f32) {
    let (width, height) = (page.width as usize, page.height as usize);
    let scale = page.width as f32 / points_wide;
    let mut boxed = vec![false; width * height];
    let dark = |i: usize| page.rgba[i * 4] < 110;
    let (mut inked, mut letters) = (0, 0);
    for (l, b, r, t) in page
        .chars
        .iter()
        .filter(|c| !c.ch.is_whitespace())
        .filter_map(|c| c.rect)
    {
        let columns = (l * scale) as usize..((r * scale).ceil() as usize).min(width);
        let down = |y: f32| (height as f32 - y * scale).clamp(0.0, height as f32);
        let mut any = false;
        for y in down(t) as usize..down(b).ceil() as usize {
            for x in columns.clone() {
                boxed[y * width + x] = true;
                any |= dark(y * width + x);
            }
        }
        letters += 1;
        inked += usize::from(any);
    }
    let ink: Vec<usize> = (0..width * height).filter(|&i| dark(i)).collect();
    let inside = ink.iter().filter(|&&i| boxed[i]).count();
    let percent = |part: usize, whole: usize| 100.0 * part as f32 / whole.max(1) as f32;
    (percent(inside, ink.len()), percent(inked, letters))
}

/// What this Windows reads with; Tesseract, if it has no OCR of its own.
fn usual() -> Box<dyn Reader> {
    reader(&root().join("vendor/tesseract")).expect("a reader")
}

/// Reads the PDF `bytes`, writes the words into a copy, and returns its pages before and after.
fn made_searchable(
    reader: &dyn Reader,
    bytes: &[u8],
) -> (Found, Vec<(RenderedPage, RenderedPage)>) {
    let engine = engine();
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("book.pdf");
    std::fs::write(&path, bytes).expect("write");
    let (doc, info) = engine.open(path.clone()).expect("opens");
    let before: Vec<_> = (0..info.page_count)
        .map(|i| render(&engine, doc, i))
        .collect();
    let read = |progress: &Progress| read_with(reader, &engine, doc, info.page_count, progress);
    let progress = Progress::default();
    let start = Instant::now();
    let found = read(&progress).expect("read");
    println!(
        "{} pages read in {:.2?}",
        found.pages.len(),
        start.elapsed()
    );
    assert_eq!(progress.done.load(Ordering::Relaxed), info.page_count);
    let layer = TextLayer {
        pages: found.pages.clone(),
        progress: Default::default(),
    };
    engine
        .save(doc, path, Change::AddText(layer))
        .expect("saves");
    let again = read(&Progress::default()).expect("read again");
    assert!(again.pages.is_empty(), "nothing is left to read");
    let after = (0..info.page_count).map(|i| render(&engine, doc, i));
    let pages = before.into_iter().zip(after).collect();
    engine.close(doc);
    (found, pages)
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_scanned_book_gets_its_words_where_they_are_printed() {
    reads_the_book(&*usual());
}

#[test]
#[ignore = "needs vendor/tesseract/tessdata/eng.traineddata, the program beside it, and Pdfium"]
fn tesseract_reads_the_book_too() {
    let tesseract = tesseract::Tesseract::new(&root().join("vendor/tesseract"));
    reads_the_book(&tesseract.expect("all of Tesseract"));
}

fn reads_the_book(reader: &dyn Reader) {
    let book = std::fs::read(root().join("tests/corpus/scan_book.pdf")).expect("the book");
    let (found, pages) = made_searchable(reader, &book);
    assert_eq!((found.pages.len(), found.had_text, found.empty), (4, 1, 0));
    for (i, ((before, after), want)) in pages.iter().zip(chapters()).enumerate() {
        assert!(before.rgba == after.rgba, "page {} looks different", i + 1);
        let letters = wrong(&text(after), &want);
        let (ink, boxes) = covered(after, 432.0);
        println!(
            "page {}: {letters:.2}% wrong letters, {ink:.1}% of the ink in boxes, {boxes:.1}% of the boxes on ink",
            i + 1
        );
        assert!(letters < 1.0, "page {}: {:?}", i + 1, text(after));
        assert!(ink > 98.0 && boxes > 98.0, "page {}", i + 1);
        // The lines are 16 points apart; a higher box would reach into the next one.
        let boxes = after.chars.iter().filter_map(|c| c.rect);
        let highest = boxes.map(|(_, b, _, t)| t - b).fold(0.0, f32::max);
        println!("  highest box {highest:.1} pt");
        let already_text = i == 3;
        assert!(already_text || highest < 16.0, "page {}: {highest}", i + 1);
    }
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_page_lying_on_its_side_or_its_head_is_read_all_the_same() {
    reads_page_3_any_way_up(&*usual());
}

#[test]
#[ignore = "needs vendor/tesseract/tessdata/eng.traineddata, the program beside it, and Pdfium"]
fn tesseract_reads_a_page_on_its_side_or_its_head_too() {
    let tesseract = tesseract::Tesseract::new(&root().join("vendor/tesseract"));
    reads_page_3_any_way_up(&tesseract.expect("all of Tesseract"));
}

fn reads_page_3_any_way_up(reader: &dyn Reader) {
    let book = std::fs::read(root().join("tests/corpus/scan_book.pdf")).expect("the book");
    let at = book
        .windows(10)
        .position(|w| w == b"/Rotate 90")
        .expect("page 3's turn");
    let want = &chapters()[2];
    // Pdfium finds its way again when the number is a digit longer.
    for turn in ["0", "180", "270"] {
        let mut lying = book.clone();
        lying.splice(at + 8..at + 10, turn.bytes());
        let (found, pages) = made_searchable(reader, &lying);
        assert_eq!(found.pages.len(), 4, "{turn}");
        let words = found.pages.iter().find(|p| p.page_index == 2);
        let words = &words.expect("page 3").words;
        let read: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
        assert!(wrong(&read.join(" "), want) < 1.0, "{turn}: {read:?}");
        let (before, after) = &pages[2];
        assert!(before.rgba == after.rgba, "{turn}: looks different");
        let points_wide = if turn == "270" { 432.0 } else { 648.0 };
        let (ink, boxes) = covered(after, points_wide);
        println!(
            "{turn}: {ink:.1}% {boxes:.1}%, selected as {:.2}% wrong",
            wrong(&text(after), want)
        );
        assert!(ink > 98.0 && boxes > 98.0, "{turn}: {ink} {boxes}");
        // Upside down, Pdfium gives the words of each line from the left, so backwards.
        let in_order = turn != "270";
        assert!(!in_order || wrong(&text(after), want) < 1.0, "{turn}");
    }
}

/// Fails, or is cancelled, on the page after the first.
struct Stops<'a>(std::cell::Cell<u32>, Option<&'a Progress>);

impl Reader for Stops<'_> {
    fn largest_side(&self) -> u32 {
        500
    }

    fn read(&self, _: &Scan, _: &Progress) -> Result<Reading, String> {
        self.0.set(self.0.get() + 1);
        match self.1 {
            Some(progress) => progress.cancel.store(true, Ordering::Relaxed),
            None if self.0.get() > 4 => return Err("no more".into()),
            None => {}
        }
        Ok(Reading::default())
    }
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_failure_names_its_page_and_a_cancel_stops_at_once() {
    let engine = engine();
    let path = root().join("tests/corpus/scan_book.pdf");
    let (doc, info) = engine.open(path).expect("opens");
    let progress = Progress::default();
    let failing = Stops(Default::default(), None);
    let failed = read_with(&failing, &engine, doc, info.page_count, &progress);
    // The first page is read four times, once each way up.
    assert_eq!(failed.unwrap_err().to_string(), "page 2: no more");

    let cancelled = Stops(Default::default(), Some(&progress));
    let result = read_with(&cancelled, &engine, doc, info.page_count, &progress);
    assert!(matches!(result, Err(OcrError::Cancelled)));
    assert_eq!(cancelled.0.get(), 1);

    engine.close(doc);
    let gone = read_with(&failing, &engine, doc, 1, &Progress::default());
    assert!(gone.is_err(), "a closed document");
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn pages_of_any_size_can_be_read() {
    let Ok(reader) = windows_ocr::WindowsOcr::new() else {
        panic!("Windows has no English OCR here");
    };
    reads_blanks_of_any_size(&reader);
}

#[test]
#[ignore = "needs vendor/tesseract/tessdata/eng.traineddata and the program beside it"]
fn tesseract_reads_pages_of_any_size() {
    let tesseract = tesseract::Tesseract::new(&root().join("vendor/tesseract"));
    reads_blanks_of_any_size(&tesseract.expect("all of Tesseract"));
}

#[test]
#[ignore = "needs vendor/tesseract/tessdata/eng.traineddata and the program beside it"]
fn tesseract_in_a_folder_it_cannot_run_in_says_what_to_do() {
    let from = root().join("vendor/tesseract");
    // Beside the original, as a file cannot be linked to from another drive.
    let dir = tempfile::tempdir_in(root().join("target")).expect("temp dir");
    let folder = dir.path().join("Őrült Ωμέγα книги");
    std::fs::create_dir_all(folder.join("tessdata")).expect("folder");
    for part in ["", "tessdata"] {
        for file in std::fs::read_dir(from.join(part)).expect("a folder") {
            let file = file.expect("a file");
            if file.path().is_file() {
                let to = folder.join(part).join(file.file_name());
                std::fs::hard_link(file.path(), to).expect("links");
            }
        }
    }
    let tesseract = tesseract::Tesseract::new(&folder).expect("all of Tesseract");
    let blank = Scan {
        width: 30,
        height: 30,
        grey: vec![255; 900],
        size: (30.0, 30.0),
    };
    // A Windows set to UTF-8 can.
    if let Err(why) = tesseract.read(&blank, &Progress::default()) {
        assert!(why.contains("move Skolia to a folder"), "{why}");
    }
}

fn reads_blanks_of_any_size(reader: &dyn Reader) {
    let limit = reader.largest_side() as usize;
    for (width, height) in [(1, 1), (30, 30), (3, 500), (limit, 40), (0, 0)] {
        let scan = Scan {
            width,
            height,
            grey: vec![255; width * height],
            size: (width as f32, height as f32),
        };
        let read = reader.read(&scan, &Progress::default());
        let read = read.map(|r| r.lines.len());
        println!("{width} x {height}: {read:?}");
        assert!(read == Ok(0) || width == 0, "{width} x {height}: {read:?}");
    }
}
