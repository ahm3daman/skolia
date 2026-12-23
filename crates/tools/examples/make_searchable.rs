//! Makes a PDF searchable in place, as the app does, and says how long each part took:
//! `cargo run --release -p tools --example make_searchable -- <a copy.pdf>`

use std::error::Error;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use engine::{Change, EngineHandle, Progress, TextLayer};

fn main() -> Result<(), Box<dyn Error>> {
    let path = std::env::args_os().nth(1).ok_or("which PDF?")?;
    let path = std::path::absolute(path)?;
    let vendor = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor");
    let engine = EngineHandle::spawn(&vendor.join("pdfium/bin/pdfium.dll"))?;
    let (doc, info) = engine.open(path.clone())?;

    let start = Instant::now();
    let (progress, tesseract) = (Progress::default(), vendor.join("tesseract"));
    let found = tools::ocr::read_document(&engine, doc, info.page_count, &tesseract, &progress)?;
    println!(
        "{} pages read in {:.1?}",
        found.pages.len(),
        start.elapsed()
    );
    if found.pages.is_empty() {
        return Ok(());
    }

    let layer = TextLayer {
        pages: found.pages,
        progress: Arc::default(),
    };
    // A page asked for all the while, as one on screen would be.
    let (writing, slowest) = (Arc::new(()), Instant::now());
    let still = Arc::downgrade(&writing);
    let looking = engine.clone();
    let looker = std::thread::spawn(move || {
        let mut slowest = Duration::ZERO;
        while still.strong_count() > 0 {
            let asked = Instant::now();
            let page = looking.request_render(doc, 0, 900, None, 0, Default::default());
            let _ = page.recv();
            slowest = slowest.max(asked.elapsed());
        }
        slowest
    });
    engine.save(doc, path, Change::AddText(layer))?;
    println!("written in {:.1?}", slowest.elapsed());
    drop(writing);
    let slowest = looker.join().map_err(|_| "drawing failed")?;
    println!("slowest page drawn meanwhile: {slowest:.1?}");
    Ok(())
}
