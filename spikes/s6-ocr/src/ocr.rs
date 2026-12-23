//! Windows.Media.Ocr.

use std::sync::mpsc;
use std::time::{Duration, Instant};

use windows::core::HSTRING;
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::Win32::System::WinRT::{
    RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED, RO_INIT_SINGLETHREADED,
};

use crate::pdf::Grey;
use crate::Fallible;

/// Words with their boxes in the picture: left, top, right, bottom in pixels.
pub struct Line {
    pub words: Vec<(String, [f64; 4])>,
}

pub struct Reading {
    /// Clockwise turn of the text, in degrees. The boxes are given as if it were put right.
    pub angle: f64,
    pub lines: Vec<Line>,
}

impl Reading {
    pub fn text(&self) -> String {
        let words = self.lines.iter().flat_map(|l| &l.words);
        words.map(|w| w.0.as_str()).collect::<Vec<_>>().join(" ")
    }
}

pub fn engine() -> Fallible<OcrEngine> {
    let english = Language::CreateLanguage(&HSTRING::from("en-US"))?;
    Ok(OcrEngine::TryCreateFromLanguage(&english)?)
}

pub fn about() -> Fallible<String> {
    let tags: Vec<String> = OcrEngine::AvailableRecognizerLanguages()?
        .into_iter()
        .map(|l| Ok(l.LanguageTag()?.to_string_lossy()))
        .collect::<windows::core::Result<_>>()?;
    let largest = OcrEngine::MaxImageDimension()?;
    Ok(format!("languages {tags:?}, largest side {largest} px"))
}

fn bitmap(picture: &Grey) -> Fallible<SoftwareBitmap> {
    let writer = DataWriter::new()?;
    writer.WriteBytes(&picture.pixels)?;
    let buffer = writer.DetachBuffer()?;
    let (width, height) = (picture.width as i32, picture.height as i32);
    Ok(SoftwareBitmap::CreateCopyFromBuffer(
        &buffer,
        BitmapPixelFormat::Gray8,
        width,
        height,
    )?)
}

pub fn recognise(engine: &OcrEngine, picture: &Grey) -> Fallible<Reading> {
    let result = engine.RecognizeAsync(&bitmap(picture)?)?.join()?;
    let mut lines = Vec::new();
    for line in result.Lines()? {
        let mut words = Vec::new();
        for word in line.Words()? {
            let r = word.BoundingRect()?;
            let (x, y) = (r.X as f64, r.Y as f64);
            let rect = [x, y, x + r.Width as f64, y + r.Height as f64];
            words.push((word.Text()?.to_string_lossy(), rect));
        }
        lines.push(Line { words });
    }
    // No angle is given when no text is found.
    let angle = result.TextAngle().and_then(|a| a.Value()).unwrap_or(0.0);
    Ok(Reading { angle, lines })
}

/// Reading from each kind of thread, several at once, and cancelling.
pub fn threads(picture: &Grey) -> Fallible<()> {
    for (name, kind) in [
        ("no RoInitialize", None),
        ("multithreaded apartment", Some(RO_INIT_MULTITHREADED)),
        ("single-threaded apartment", Some(RO_INIT_SINGLETHREADED)),
    ] {
        let (send, receive) = mpsc::channel();
        let picture = picture.clone();
        std::thread::spawn(move || {
            // SAFETY: balanced by RoUninitialize below, after every WinRT object is dropped.
            let ready = kind.map(|k| unsafe { RoInitialize(k) });
            let start = Instant::now();
            let said = engine().and_then(|e| recognise(&e, &picture));
            let said = said.map(|r| r.text().len()).map_err(|e| e.to_string());
            let _ = send.send(format!(
                "{ready:?}: {said:?} letters in {:?}",
                start.elapsed()
            ));
            if kind.is_some() {
                unsafe { RoUninitialize() };
            }
        });
        let said = receive.recv_timeout(Duration::from_secs(15));
        println!("{name}: {said:?}");
    }

    for workers in [1, 2, 4, 8] {
        let start = Instant::now();
        std::thread::scope(|s| {
            for _ in 0..workers {
                s.spawn(|| {
                    let engine = engine().expect("engine");
                    for _ in 0..4 {
                        recognise(&engine, picture).expect("reading");
                    }
                });
            }
        });
        let pages = workers * 4;
        println!(
            "{workers} threads: {:.0} ms a page",
            start.elapsed().as_millis() as f64 / pages as f64
        );
    }

    let engine = engine()?;
    recognise(&engine, picture)?;
    for wait in [0, 5, 20, 40] {
        let bitmap = bitmap(picture)?;
        let start = Instant::now();
        let job = engine.RecognizeAsync(&bitmap)?;
        std::thread::sleep(Duration::from_millis(wait));
        let asked = start.elapsed();
        job.Cancel()?;
        let returned = start.elapsed();
        let status = job.Status()?;
        let end = job.join().map(|r| r.Text().map(|t| t.len()));
        println!(
            "cancelled at {asked:?}: Cancel returned at {returned:?} with {status:?}, over at {:?}: {end:?}",
            start.elapsed()
        );
        // The engine stays busy with the job it was told to drop.
        let start = Instant::now();
        let mut refused = 0;
        let next = loop {
            match recognise(&engine, picture) {
                Ok(reading) => break reading.text().len(),
                Err(_) if refused < 5000 => refused += 1,
                Err(e) => return Err(e),
            }
            std::thread::sleep(Duration::from_millis(1));
        };
        println!(
            "  the next one: refused {refused} times, {next} letters after {:?}",
            start.elapsed()
        );
        let start = Instant::now();
        recognise(&self::engine()?, picture)?;
        println!("  on a new engine: {:?}", start.elapsed());
    }
    Ok(())
}
