use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use super::*;
use crate::library::tests::engine;

/// `text` from `(x, y)`, its baseline, in a font of `size`.
fn write(chars: &mut Vec<TextChar>, text: &str, x: f32, y: f32, size: f32) {
    chars.extend(text.chars().enumerate().map(|(i, ch)| {
        let left = x + i as f32 * size * 0.5;
        let rect = (left, y - size * 0.2, left + size * 0.5, y + size * 0.7);
        TextChar {
            ch,
            rect: Some(rect),
        }
    }));
}

/// The characters of `page` of a corpus file, as the engine gives them.
fn read(name: &str, page: u32) -> Vec<TextChar> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus");
    let engine = engine();
    let (doc, _) = engine.open(path.join(name)).expect("opens");
    let never = Arc::new(AtomicBool::new(false));
    let pages = engine.request_text(doc, vec![page], never).recv();
    pages.expect("a reply").remove(0).1
}

/// The lines of `chars` on a page that a sheet of letter paper fits on either way up.
fn on_page(chars: &[TextChar]) -> Lines {
    Lines::of(chars, (792.0, 792.0))
}

#[test]
fn text_cropped_off_the_page_is_not_a_line_to_step_to() {
    let mut chars = Vec::new();
    write(&mut chars, "a header above the crop", 72.0, 805.0, 10.0);
    write(&mut chars, "what shows", 72.0, 700.0, 10.0);
    write(&mut chars, "a footer below it", 72.0, -20.0, 10.0);
    write(&mut chars, "the other half", 800.0, 700.0, 10.0);
    assert_eq!(texts(&chars), ["what shows"]);
}

/// The text in the band of each line of `chars`.
fn texts(chars: &[TextChar]) -> Vec<String> {
    let lines = on_page(chars);
    let within = |i: usize| {
        let (left, bottom, right, top) = lines.band(i).expect("a line");
        let inside = chars.iter().filter(move |c| {
            c.rect.is_some_and(|r| {
                let (x, y) = ((r.0 + r.2) / 2.0, (r.1 + r.3) / 2.0);
                left < x && x < right && bottom < y && y < top
            })
        });
        inside.map(|c| c.ch).collect::<String>()
    };
    (0..lines.len()).map(within).collect()
}

#[test]
fn a_formula_is_one_line_with_all_its_parts() {
    let mut chars = Vec::new();
    write(
        &mut chars,
        "as we now show for the energy",
        72.0,
        700.0,
        10.0,
    );
    // A sum with limits, and a fraction, and the number far to the right.
    write(&mut chars, "S =", 150.0, 670.0, 10.0);
    write(&mut chars, "n", 171.0, 678.5, 6.0);
    write(&mut chars, "∑", 170.0, 670.0, 10.0);
    write(&mut chars, "i=1", 168.0, 661.5, 6.0);
    write(&mut chars, "a + b", 180.0, 676.8, 10.0);
    write(&mut chars, "c", 190.0, 663.1, 10.0);
    write(&mut chars, "(1)", 300.0, 670.0, 10.0);
    write(&mut chars, "where m", 72.0, 645.0, 10.0);
    write(&mut chars, "2", 108.0, 649.0, 6.0);
    write(&mut chars, " is squared and x", 112.0, 645.0, 10.0);
    write(&mut chars, "i", 198.0, 643.0, 6.0);
    write(&mut chars, " is not", 201.0, 645.0, 10.0);
    write(&mut chars, "the next line", 72.0, 633.0, 10.0);
    write(&mut chars, "A Heading", 72.0, 600.0, 18.0);
    write(&mut chars, "and text", 72.0, 580.0, 10.0);
    let formula = "S =n∑i=1a + bc(1)";
    let below = "where m2 is squared and xi is not";
    assert_eq!(
        texts(&chars),
        [
            "as we now show for the energy",
            formula,
            below,
            "the next line",
            "A Heading",
            "and text"
        ]
    );
}

#[test]
fn a_band_keeps_to_its_column_and_a_title_to_both() {
    let mut chars = Vec::new();
    write(
        &mut chars,
        "A title that runs over the two columns",
        80.0,
        740.0,
        16.0,
    );
    let column = |chars: &mut Vec<TextChar>, x: f32, lines: usize| {
        for i in 0..lines {
            let y = 700.0 - 12.0 * i as f32;
            write(chars, "twenty-eight letters of text", x, y, 10.0);
        }
        // The end of a paragraph.
        write(chars, "end.", x, 700.0 - 12.0 * lines as f32, 10.0);
    };
    column(&mut chars, 72.0, 10);
    column(&mut chars, 230.0, 6);
    let lines = on_page(&chars);
    assert_eq!(lines.len(), 1 + 11 + 7);
    let across = |i: usize| {
        let band = lines.band(i).expect("a line");
        (band.0.round(), band.2.round())
    };
    // The title is as wide as its own words; the end of a paragraph as wide as the rest.
    assert!(across(0).0 < 80.0 && across(0).1 > 380.0);
    assert_eq!((across(1), across(11)), ((71.0, 213.0), (71.0, 213.0)));
    assert_eq!((across(12), across(18)), ((229.0, 371.0), (229.0, 371.0)));

    // The nearest line is in the pointer's own column, even past its end.
    assert_eq!(lines.at((100.0, 690.0)), Some(2));
    assert_eq!(lines.at((240.0, 690.0)), Some(13));
    assert_eq!(lines.at((235.0, 585.0)), Some(18));
    // What follows a point is never the line it is in the space of.
    assert_eq!(lines.after((72.0, 697.0)), Some(2));
    assert_eq!(lines.after((72.0, 10.0)), Some(11));
}

#[test]
fn a_formula_clear_of_the_text_above_it_is_still_in_its_column() {
    let mut chars = Vec::new();
    write(&mut chars, "a short line", 72.0, 700.0, 10.0);
    write(&mut chars, "E = m", 200.0, 670.0, 10.0);
    write(&mut chars, "and another", 72.0, 640.0, 10.0);
    let lines = on_page(&chars);
    let left = |i: usize| lines.band(i).map(|band| band.0);
    assert_eq!((left(0), left(1)), (left(2), left(2)));
    // The place a link to it names, at the margin and above it.
    assert_eq!(lines.after((72.0, 690.0)), Some(1));
}

#[test]
fn a_stamp_up_the_margin_and_an_empty_page_have_no_lines() {
    assert_eq!(on_page(&[]).len(), 0);
    assert_eq!(on_page(&[]).at((1.0, 1.0)), None);
    let mut chars = Vec::new();
    write(&mut chars, "the text of a paper", 72.0, 700.0, 10.0);
    let level = chars.clone();
    let stamp = (0..8).map(|i| {
        let y = 300.0 + 8.0 * i as f32;
        TextChar {
            ch: 'x',
            rect: Some((20.0, y, 34.0, y + 8.0)),
        }
    });
    chars.extend(stamp);
    assert_eq!(texts(&chars), texts(&level));
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn two_columns_read_down_one_and_then_the_other() {
    let chars = read("two_column.pdf", 0);
    let lines = texts(&chars);
    assert_eq!(lines.len(), 70);
    for (i, line) in lines.iter().enumerate() {
        let side = if i < 35 { "Left" } else { "Right" };
        let want = format!("{side} column line {} with reading-order text.", i % 35 + 1);
        assert_eq!(line.trim(), want);
    }
    let bands = on_page(&chars);
    let (left, right) = (bands.band(0).expect("left"), bands.band(35).expect("right"));
    assert!(left.2 < right.0, "{left:?} {right:?}");
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn an_equation_and_its_number_are_one_line() {
    let lines = texts(&read("equations.pdf", 0));
    let words: Vec<_> = lines.iter().map(|l| l.replace(' ', "")).collect();
    assert_eq!(
        words,
        ["Section1.Twoequationsfollow.", "E=mc^2(1)", "F=GmM/r^2(2)"]
    );
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_line_on_a_turned_page_runs_the_way_its_text_does() {
    for page in 0..4 {
        let chars = read("rotated.pdf", page);
        let words = format!(
            "Page meant to be read after a {} degree rotation",
            page * 90
        );
        assert_eq!(texts(&chars), [words]);
        let (left, bottom, right, top) = on_page(&chars).band(0).expect("a line");
        let (across, up) = (right - left, top - bottom);
        assert_eq!(up > across * 5.0, page % 2 == 1, "{across} by {up}");
        assert_eq!(across > up * 5.0, page % 2 == 0, "{across} by {up}");
    }
}
