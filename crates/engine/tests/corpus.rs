//! The Phase 5 corpus files are what `tests/corpus/README.md` says they are.

use std::path::{Path, PathBuf};

use engine::EngineHandle;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// One test for both PDFs: Pdfium can only be initialised once per process.
#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn links_and_scans_open_as_described() {
    let engine = EngineHandle::spawn(&root().join("vendor/pdfium/bin/pdfium.dll")).expect("starts");
    let corpus = root().join("tests/corpus");

    let (doc, info) = engine.open(corpus.join("links.pdf")).expect("opens");
    assert_eq!(info.page_count, 5);
    assert_eq!(info.page_sizes[1], (612.0, 792.0));
    assert_eq!(info.page_sizes[2], (792.0, 612.0), "shown on its side");
    let targets = |page| -> Vec<(u32, Option<(f32, f32)>)> {
        let rendered = engine.request_render(doc, page, 100, None, 0, Default::default());
        let links = rendered.recv().expect("a reply").expect("renders").links;
        links.iter().map(|l| (l.page_index, l.place)).collect()
    };
    // The points `tests/corpus/gen` put them at, the turned page's as it is displayed.
    let expected = [
        (1, Some((72.0, 400.0))),
        (2, Some((200.0, 420.0))),
        (3, Some((72.0, 372.0))),
        (4, None),
    ];
    assert_eq!(targets(0), expected);
    assert_eq!(targets(2), [(1, Some((72.0, 400.0)))]);

    let (doc, info) = engine.open(corpus.join("scan_book.pdf")).expect("opens");
    assert_eq!(info.page_sizes, [(432.0, 648.0); 5]);
    let book = std::fs::read_to_string(corpus.join("scan_book.txt")).expect("its text");
    let chapters: Vec<&str> = book.split("Chapter ").skip(1).collect();
    assert_eq!(chapters.len(), 5);
    let pages = engine.request_text(doc, (0..5).collect(), Default::default());
    for (page, chars) in pages.recv().expect("a reply") {
        let text: String = chars.iter().map(|c| c.ch).collect();
        if page == 3 {
            let words = |s: &str| s.split_whitespace().map(str::to_owned).collect::<Vec<_>>();
            assert_eq!(words(&text)[1..], words(chapters[3]));
        } else {
            assert_eq!(text, "", "page {page} is only a picture");
        }
    }
}

#[test]
fn every_equation_has_a_clean_and_a_scanned_picture() {
    let folder = root().join("tests/corpus/equation_images");
    let mut equations = 0;
    for entry in std::fs::read_dir(folder).expect("the folder") {
        let path = entry.expect("an entry").path();
        if path.extension().is_some_and(|e| e == "tex") {
            equations += 1;
            let name = path.file_stem().expect("a name").to_string_lossy();
            assert!(path.with_extension("png").exists(), "{name}");
            assert!(path.with_file_name(format!("{name}_scan.png")).exists());
        }
    }
    assert_eq!(equations, 6);
}
