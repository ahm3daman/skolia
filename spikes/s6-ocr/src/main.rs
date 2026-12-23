//! S6 spike: Windows OCR on scanned pages, and its words written back as invisible text.
//! `s6-ocr read|threads|write|letters|big BOOK.pdf TRUTH.pdf OUT_DIR [glyphless|helvetica]`
//! Throwaway code. See docs/spikes/s6-ocr.md.

mod ocr;
mod pdf;

use std::path::Path;
use std::time::Instant;

use ocr::{Line, Reading};
use pdf::{Doc, Font, Grey, Pdf};

type Fallible<T> = Result<T, Box<dyn std::error::Error>>;

/// Edits needed to turn `a` into `b`.
fn distance<T: PartialEq>(a: &[T], b: &[T]) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut corner = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let next = (corner + usize::from(x != y))
                .min(row[j] + 1)
                .min(row[j + 1] + 1);
            corner = std::mem::replace(&mut row[j + 1], next);
        }
    }
    row[b.len()]
}

/// Straight quotes and single spaces, so that only misread letters count.
fn plain(text: &str) -> String {
    let straight = text
        .replace(['\u{201c}', '\u{201d}'], "\"")
        .replace(['\u{2018}', '\u{2019}'], "'");
    straight.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Wrong characters and wrong words, in percent.
fn errors(got: &str, want: &str) -> (f64, f64) {
    let (got, want) = (plain(got), plain(want));
    let chars = |s: &str| s.chars().collect::<Vec<_>>();
    let words = |s: &str| s.split(' ').map(str::to_owned).collect::<Vec<_>>();
    let percent = |wrong: usize, of: usize| 100.0 * wrong as f64 / of.max(1) as f64;
    (
        percent(distance(&chars(&got), &chars(&want)), chars(&want).len()),
        percent(distance(&words(&got), &words(&want)), words(&want).len()),
    )
}

fn read(book: &Doc, truth: &Doc) -> Fallible<()> {
    let engine = ocr::engine()?;
    println!("{}", ocr::about()?);
    ocr::recognise(&engine, &book.page(0)?.render(150.0))?; // the first call loads the engine
    for dpi in [72.0, 100.0, 150.0, 200.0, 300.0, 400.0, 600.0] {
        for page in [0, 1, 2, 4] {
            let start = Instant::now();
            let picture = book.page(page)?.render(dpi);
            let drawn = start.elapsed();
            let mut times = Vec::new();
            let mut reading = None;
            for _ in 0..3 {
                let start = Instant::now();
                reading = Some(ocr::recognise(&engine, &picture)?);
                times.push(start.elapsed());
            }
            times.sort();
            let reading = reading.ok_or("no reading")?;
            let (letters, words) = errors(&reading.text(), &truth.page(page)?.text());
            println!(
                "{dpi:3} dpi page {}: draw {:3} ms, read {:3} ms, angle {:?}, wrong letters {letters:.2}%, words {words:.2}%",
                page + 1,
                drawn.as_millis(),
                times[1].as_millis(),
                reading.angle,
            );
            if dpi == 300.0 {
                show_wrong(&reading.text(), &truth.page(page)?.text());
            }
        }
    }
    println!("-- page 3 without /Rotate, turned by the given quarters clockwise before reading");
    let page = book.page(2)?;
    page.set_rotation(0);
    let mut picture = page.render(200.0);
    let want = truth.page(2)?.text();
    for quarters in 0..4 {
        let start = Instant::now();
        let reading = ocr::recognise(&engine, &picture)?;
        let took = start.elapsed().as_millis();
        let text = reading.text();
        let (letters, _) = errors(&text, &want);
        let words: Vec<&str> = text.split_whitespace().collect();
        let long = words
            .iter()
            .filter(|w| w.len() > 3 && w.chars().all(char::is_alphabetic))
            .count();
        println!(
            "{quarters} quarters: {took} ms, {} lines, {} words, {long} of over 3 letters, angle {:?}, wrong letters {letters:.1}%; {:?}",
            reading.lines.len(),
            words.len(),
            reading.angle,
            text.chars().take(60).collect::<String>()
        );
        picture = picture.turned();
    }
    Ok(())
}

fn show_wrong(got: &str, want: &str) {
    let (got, want) = (plain(got), plain(want));
    let want: Vec<&str> = want.split(' ').collect();
    let got: Vec<&str> = got.split(' ').collect();
    let extra: Vec<_> = got.iter().filter(|w| !want.contains(w)).collect();
    let missing: Vec<_> = want.iter().filter(|w| !got.contains(w)).collect();
    println!("    read {extra:?} for {missing:?}");
}

/// Reads the pages without text at `dpi`: their number, picture size and lines.
fn read_all(book: &Doc, dpi: f32) -> Fallible<Vec<(usize, Grey, Reading)>> {
    let engine = ocr::engine()?;
    let mut out = Vec::new();
    for i in 0..book.pages() {
        let page = book.page(i)?;
        if page.count_chars() == 0 {
            let picture = page.render(dpi);
            let reading = ocr::recognise(&engine, &picture)?;
            out.push((i, picture, reading));
        }
    }
    Ok(out)
}

fn write(pdf: &Pdf, path: &Path, truth: &Doc, out: &Path, font: &str) -> Fallible<()> {
    let bytes = std::fs::read(path)?;
    let dpi = 200.0;
    let book = pdf.open(&bytes)?;
    let readings = read_all(&book, dpi)?;
    let before: Vec<Grey> = (0..book.pages())
        .map(|i| Ok(book.page(i)?.render(150.0)))
        .collect::<Fallible<_>>()?;

    let start = Instant::now();
    let face = Font::load(&book, font)?;
    let mut words = 0;
    for (i, picture, reading) in &readings {
        let page = book.page(*i)?;
        for line in &reading.lines {
            words += page.write_line(&face, line, reading.angle, picture, dpi)?;
        }
        page.generate()?;
    }
    let written = start.elapsed();
    let start = Instant::now();
    let saved = book.save()?;
    println!(
        "{font}: {words} words written in {} ms, saved in {} ms; {} -> {} bytes ({:+}, {:.0} a word)",
        written.as_millis(),
        start.elapsed().as_millis(),
        bytes.len(),
        saved.len(),
        saved.len() as i64 - bytes.len() as i64,
        (saved.len() as f64 - bytes.len() as f64) / words as f64
    );
    println!(
        "saved unchanged it would be {} bytes",
        pdf.open(&bytes)?.save()?.len()
    );
    let name = out.join(format!("{font}.pdf"));
    std::fs::write(&name, &saved)?;

    let again = pdf.open(&saved)?;
    for (i, before) in before.iter().enumerate() {
        let after = again.page(i)?.render(150.0);
        let off = before
            .pixels
            .iter()
            .zip(&after.pixels)
            .filter(|(a, b)| a != b);
        println!("page {}: {} pixels differ", i + 1, off.count());
    }
    let mut all: Vec<[f64; 3]> = Vec::new();
    for (i, _, _) in &readings {
        // Page 2 was turned by 1.5 degrees anticlockwise about its centre.
        let tilt = if *i == 1 { 1.5f64 } else { 0.0 };
        let (page, wanted) = (again.page(*i)?, truth.page(*i)?);
        let (mut found, mut lost) = (Vec::new(), Vec::new());
        for (word, rect) in wanted.words() {
            let place = pdf::tilted(rect, tilt, (216.0, 324.0));
            let near = page
                .find(&word, true)
                .into_iter()
                .map(|hit| {
                    let middle = |a: f64, b: f64| (a + b) / 2.0;
                    [
                        hit[0] - place[0],
                        hit[2] - place[2],
                        middle(hit[1], hit[3]) - middle(place[1], place[3]),
                    ]
                })
                .min_by(|a, b| size(a).total_cmp(&size(b)));
            match near {
                Some(off) if size(&off) < 20.0 => found.push(off),
                _ => lost.push(word),
            }
        }
        println!(
            "page {}: found {} of {} words; {}; lost {lost:?}",
            i + 1,
            found.len(),
            found.len() + lost.len(),
            spread(&found)
        );
        all.extend(found);
    }
    println!("all pages: {}", spread(&all));
    for (page, phrase) in [
        (0, "clock every evening"),
        (0, "evening at half past six, just before the lamp"),
        (1, "It rose and fell with the moon"),
        (2, "through a quarter circle"),
        (3, "both clocks agree"),
        (4, "bent curve, brown with age"),
    ] {
        println!(
            "{phrase:?}: {} hits",
            again.page(page)?.find(phrase, false).len()
        );
    }
    Ok(())
}

fn size(off: &[f64; 3]) -> f64 {
    off.iter().map(|v| v.abs()).sum()
}

fn spread(off: &[[f64; 3]]) -> String {
    let of = |k: usize| {
        let mut v: Vec<f64> = off.iter().map(|o| o[k].abs()).collect();
        v.sort_by(f64::total_cmp);
        let at = |p: usize| {
            v.get(v.len() * p / 100)
                .or(v.last())
                .copied()
                .unwrap_or(0.0)
        };
        format!("{:.2}/{:.2}/{:.2}", at(50), at(95), at(100))
    };
    format!(
        "off by (median/95%/worst, pt) left {}, right {}, middle height {}",
        of(0),
        of(1),
        of(2)
    )
}

/// Letters outside Latin-1, written by hand as if read, then read back.
fn letters(pdf: &Pdf, out: &Path, font: &str) -> Fallible<()> {
    let doc = pdf.new_doc()?;
    let page = doc.new_page(300.0, 400.0)?;
    let face = Font::load(&doc, font)?;
    let words = [
        "cafe",
        "na\u{ef}ve",
        "\u{201c}quote\u{201d}",
        "Erd\u{151}s",
        "\u{141}\u{f3}d\u{17a}",
        "\u{3c0}",
        "\u{3b1}\u{2192}\u{3b2}",
        "\u{fb01}nd",
        "\u{65e5}\u{672c}",
        "\u{1d538}",
    ];
    let blank = page.render(72.0);
    for (i, word) in words.iter().enumerate() {
        let top = 20.0 + 30.0 * i as f64;
        let line = Line {
            words: vec![(word.to_string(), [40.0, top, 120.0, top + 12.0])],
        };
        page.write_line(&face, &line, 0.0, &blank, 72.0)?;
    }
    page.generate()?;
    let saved = doc.save()?;
    std::fs::write(out.join(format!("letters-{font}.pdf")), &saved)?;
    let again = pdf.open(&saved)?;
    let page = again.page(0)?;
    let text = page.text();
    println!("{font}: {} bytes, {text:?}", saved.len());
    for word in words {
        println!(
            "  {word}: in text {}, found {}",
            text.contains(word),
            page.find(word, false).len()
        );
    }
    Ok(())
}

/// The same five pages a hundred times over.
fn big(pdf: &Pdf, path: &Path, out: &Path, font: &str) -> Fallible<()> {
    let bytes = std::fs::read(path)?;
    let source = pdf.open(&bytes)?;
    let readings = read_all(&source, 200.0)?;
    let book = pdf.new_doc()?;
    for _ in 0..100 {
        book.import(&source)?;
    }
    let plain = book.save()?;
    drop(book);
    let book = pdf.open(&plain)?;
    let start = Instant::now();
    let face = Font::load(&book, font)?;
    let mut words = 0;
    for copy in 0..100 {
        for (i, picture, reading) in &readings {
            let page = book.page(copy * 5 + i)?;
            for line in &reading.lines {
                words += page.write_line(&face, line, reading.angle, picture, 200.0)?;
            }
            page.generate()?;
        }
    }
    let written = start.elapsed();
    let start = Instant::now();
    let saved = book.save()?;
    let took = start.elapsed();
    let start = Instant::now();
    std::fs::write(out.join(format!("big-{font}.pdf")), &saved)?;
    println!(
        "{font}, {} pages: {words} words written in {} ms, saved in {} ms, to disk in {} ms; {} -> {} bytes",
        book.pages(),
        written.as_millis(),
        took.as_millis(),
        start.elapsed().as_millis(),
        plain.len(),
        saved.len()
    );
    Ok(())
}

fn main() -> Fallible<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [what, book, truth, out, rest @ ..] = &args[..] else {
        return Err(
            "usage: read|threads|write|letters|big BOOK.pdf TRUTH.pdf OUT_DIR [FONT]".into(),
        );
    };
    let pdf = Pdf::load()?;
    let font = rest.first().map_or("glyphless", String::as_str);
    let (path, out) = (Path::new(book), Path::new(out));
    let truth = std::fs::read(truth)?;
    let truth = pdf.open(&truth)?;
    let bytes = std::fs::read(path)?;
    match what.as_str() {
        "read" => read(&pdf.open(&bytes)?, &truth),
        "threads" => ocr::threads(&pdf.open(&bytes)?.page(0)?.render(300.0)),
        "write" => write(&pdf, path, &truth, out, font),
        "letters" => letters(&pdf, out, font),
        "big" => big(&pdf, path, out, font),
        _ => Err("unknown command".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_count_letters_and_words() {
        assert_eq!(distance(b"kitten", b"sitting"), 3);
        assert_eq!(errors("\u{201c}a  b\u{201d}", "\"a b\""), (0.0, 0.0));
        assert_eq!(errors("a x", "a b"), (100.0 / 3.0, 50.0));
    }
}
