//! One page: which way up it is, and where its words are on it.

use engine::{Progress, Scan, Word};

use super::{ReadWord, Reader, Reading};

/// Fewer long words than this may be a page lying on its side, which reads as next to nothing.
const FEW: usize = 10;
/// In any English text of some length; not in what comes of reading one upside down.
const COMMON: [&str; 12] = [
    "the", "of", "and", "to", "in", "is", "that", "for", "with", "was", "are", "this",
];

/// The words of the page `scan`, placed on it. Stops early, with whatever it has, once `progress`
/// is cancelled.
pub(super) fn read(
    reader: &dyn Reader,
    scan: Scan,
    progress: &Progress,
) -> Result<Vec<Word>, String> {
    let mut best = (0, reader.read(&scan, progress)?);
    if doubtful(&best.1) {
        let mut turned = scan.clone();
        for turns in 1..4 {
            if progress.cancelled() {
                break;
            }
            turned = quarter_turn(&turned);
            let reading = reader.read(&turned, progress)?;
            if long_words(&reading) > long_words(&best.1) {
                best = (turns, reading);
            }
        }
    }
    let (turns, reading) = best;
    Ok(place(&reading, turns, &scan))
}

fn words(reading: &Reading) -> impl Iterator<Item = &str> {
    reading.lines.iter().flatten().map(|w| w.text.as_str())
}

fn long_words(reading: &Reading) -> usize {
    let long = |w: &&str| w.chars().count() > 3 && w.chars().all(char::is_alphabetic);
    words(reading).filter(long).count()
}

/// Whether the page may be another way up.
fn doubtful(reading: &Reading) -> bool {
    let common = |w: &str| COMMON.iter().any(|c| c.eq_ignore_ascii_case(w));
    long_words(reading) < FEW || !words(reading).any(common)
}

/// The picture turned a quarter clockwise.
fn quarter_turn(scan: &Scan) -> Scan {
    let (w, h) = (scan.width, scan.height);
    let mut grey = Vec::with_capacity(scan.grey.len());
    for x in 0..w {
        grey.extend((0..h).rev().map(|y| scan.grey[y * w + x]));
    }
    Scan {
        width: h,
        height: w,
        grey,
        size: (scan.size.1, scan.size.0),
    }
}

/// The words of `reading`, made of `scan` after `turns` quarter turns clockwise, in points on the
/// page. Each is as high as its line, so that a selection is one even band.
fn place(reading: &Reading, turns: u8, scan: &Scan) -> Vec<Word> {
    let (width, height) = (scan.width as f32, scan.height as f32);
    let (wide, high) = if turns % 2 == 1 {
        (height, width)
    } else {
        (width, height)
    };
    let (sin, cos) = reading.lean.to_radians().sin_cos();
    let point = |x: f32, y: f32| {
        // Leaning again, as it was printed.
        let (dx, dy) = (x - wide / 2.0, y - high / 2.0);
        let x = wide / 2.0 + dx * cos - dy * sin;
        let y = high / 2.0 + dx * sin + dy * cos;
        // Back to the way up the page has.
        let (x, y) = match turns {
            0 => (x, y),
            1 => (y, height - x),
            2 => (width - x, height - y),
            _ => (width - y, x),
        };
        (x * scan.size.0 / width, (height - y) * scan.size.1 / height)
    };
    let mut placed = Vec::new();
    for line in &reading.lines {
        let top = line.iter().map(|w| w.rect[1]).fold(f32::MAX, f32::min);
        let bottom = line.iter().map(|w| w.rect[3]).fold(f32::MIN, f32::max);
        for (i, ReadWord { text, rect }) in line.iter().enumerate() {
            let space = if i + 1 < line.len() { " " } else { "" };
            placed.push(Word {
                text: format!("{text}{space}"),
                start: point(rect[0], bottom),
                end: point(rect[2], bottom),
                top: point(rect[0], top),
            });
        }
    }
    placed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(text: &str, rect: [f32; 4]) -> ReadWord {
        ReadWord {
            text: text.into(),
            rect,
        }
    }

    fn blank(width: usize, height: usize) -> Scan {
        Scan {
            width,
            height,
            grey: vec![255; width * height],
            size: (width as f32 / 2.0, height as f32 / 2.0),
        }
    }

    #[track_caller]
    fn near(got: (f32, f32), want: (f32, f32)) {
        let off = (got.0 - want.0).abs().max((got.1 - want.1).abs());
        assert!(off < 0.01, "{got:?} for {want:?}");
    }

    #[test]
    fn a_word_is_as_high_as_its_line_and_leans_with_it() {
        let line = vec![
            word("ace", [20.0, 30.0, 40.0, 40.0]),
            word("Ally", [50.0, 20.0, 80.0, 44.0]),
        ];
        let straight = Reading {
            lean: 0.0,
            lines: vec![line.clone()],
        };
        let words = place(&straight, 0, &blank(200, 100));
        near(words[0].start, (10.0, 28.0));
        near(words[0].end, (20.0, 28.0));
        near(words[0].top, (10.0, 40.0));

        // A quarter turn clockwise about the middle, (100, 50) in pixels.
        let leaning = Reading {
            lean: 90.0,
            lines: vec![line],
        };
        let words = place(&leaning, 0, &blank(200, 100));
        near(words[0].start, (53.0, 65.0));
        near(words[0].end, (53.0, 55.0));
    }

    #[test]
    fn a_place_in_a_turned_picture_is_found_on_the_page() {
        // One dark pixel, followed through each turn.
        let mut page = blank(5, 3);
        page.grey[5 + 3] = 0;
        let mut turned = page.clone();
        for turns in 0..4 {
            let at = turned.grey.iter().position(|&g| g == 0).expect("the pixel");
            let (x, y) = ((at % turned.width) as f32, (at / turned.width) as f32);
            let reading = Reading {
                lean: 0.0,
                lines: vec![vec![word("x", [x, y, x + 1.0, y + 1.0])]],
            };
            let found = &place(&reading, turns, &page)[0];
            // Its middle, whichever corner comes first.
            let middle = (
                (found.end.0 + found.top.0) / 2.0,
                (found.end.1 + found.top.1) / 2.0,
            );
            near(middle, (1.75, 0.75));
            turned = quarter_turn(&turned);
        }
        assert_eq!(turned, page);
    }

    /// Reads its text only from pictures that have a dark top left corner.
    struct Upright(&'static str, &'static str);

    impl Reader for Upright {
        fn largest_side(&self) -> u32 {
            100
        }

        fn read(&self, picture: &Scan, _: &Progress) -> Result<Reading, String> {
            let text = if picture.grey[0] == 0 { self.0 } else { self.1 };
            let words = text.split_whitespace();
            Ok(Reading {
                lean: 0.0,
                lines: vec![words.map(|w| word(w, [0.0, 0.0, 1.0, 1.0])).collect()],
            })
        }
    }

    #[test]
    fn a_page_the_wrong_way_up_is_read_the_right_way() {
        const GOOD: &str = "The keeper wound the clock every evening just before lamps were \
                            lit and nobody knew better clocks than those";
        const BAD: &str = "Kaeqou punom aqi yaoja Ruana Buruana isnf aojaq sdwel aram xvii \
                           jidd pneq noun";
        for nonsense in [BAD, "", "I l"] {
            for dark in [0, 4, 10, 14] {
                let mut page = blank(5, 3);
                page.grey[dark] = 0;
                let read = read(&Upright(GOOD, nonsense), page, &Progress::default());
                let first = read.expect("words").first().map(|w| w.text.clone());
                assert_eq!(first.as_deref(), Some("The "), "{nonsense:?}, {dark}");
            }
        }
        let title = read(
            &Upright("", "Two Pendulums"),
            blank(5, 3),
            &Progress::default(),
        );
        assert_eq!(
            title.expect("words").len(),
            2,
            "a short page stays as it is"
        );
    }
}
