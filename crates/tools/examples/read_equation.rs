//! `read_equation FILE.pdf PAGE LEFT BOTTOM RIGHT TOP`: reads the equation in a box, in points, on
//! a page counted from 1, and times it: loading the model, then five readings.

use std::error::Error;
use std::path::{absolute, Path};
use std::sync::atomic::Ordering;
use std::time::Instant;

use engine::{EngineHandle, Progress};
use tools::latex::{Model, Pix2Text};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [path, page, rect @ ..] = &args[..] else {
        return Err("which PDF, page and box?".into());
    };
    let rect: Vec<f32> = rect.iter().map(|v| v.parse()).collect::<Result<_, _>>()?;
    let [left, bottom, right, top] = rect[..] else {
        return Err("a box has four sides".into());
    };
    let page = page.parse::<u32>()?.checked_sub(1).ok_or("from page 1")?;
    let vendor = absolute(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor"))?;
    let engine = EngineHandle::spawn(&vendor.join("pdfium/bin/pdfium.dll"))?;
    let (doc, _) = engine.open(absolute(path)?)?;

    let start = Instant::now();
    let runtime = vendor.join("onnxruntime/onnxruntime.dll");
    let mut model = Pix2Text::load(&runtime, &vendor.join("models/pix2text-mfr-1.5"))?;
    println!("model loaded in {:.2?}", start.elapsed());
    for _ in 0..5 {
        let (start, progress) = (Instant::now(), Progress::default());
        let picture = engine.scan_box(doc, page, (left, bottom, right, top), 0)?;
        let drawn = start.elapsed();
        let latex = model.read(&picture, &progress)?;
        let tokens = progress.done.load(Ordering::Relaxed);
        let all = start.elapsed();
        println!("{all:.2?}, {drawn:.2?} of it drawing; {tokens} tokens: {latex}");
    }
    Ok(())
}
