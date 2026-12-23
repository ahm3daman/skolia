//! Tesseract, run as a program of its own, for a Windows without English OCR (ADR-0017).

use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use engine::Scan;

use super::{ReadWord, Reader, Reading};

/// `CREATE_NO_WINDOW`: no console flashes up for every page.
const NO_WINDOW: u32 = 0x0800_0000;

/// The program and its language data, both in one folder.
pub(super) struct Tesseract {
    program: PathBuf,
    data: PathBuf,
}

impl Tesseract {
    /// Or which part of it is missing from `folder`.
    pub(super) fn new(folder: &Path) -> Result<Self, String> {
        let program = folder.join("tesseract.exe");
        let data = folder.join("tessdata");
        if !program.is_file() {
            return Err("tesseract.exe is not installed with Skolia".into());
        }
        if !data.join("eng.traineddata").is_file() {
            return Err("its English data, eng.traineddata, is missing".into());
        }
        Ok(Self { program, data })
    }
}

impl Reader for Tesseract {
    fn largest_side(&self) -> u32 {
        // It takes up to 32,767; more than this only takes longer.
        10_000
    }

    fn read(&self, picture: &Scan) -> Result<Reading, String> {
        let failed = |e: std::io::Error| format!("Tesseract could not be run: {e}");
        let mut child = Command::new(&self.program)
            .args(["stdin", "stdout", "-l", "eng", "--dpi", "200"])
            .arg("--tessdata-dir")
            .arg(&self.data)
            // Its remarks go nowhere: nobody reads them while the picture is sent, and a full pipe
            // would hold it up for ever.
            .args(["-c", "tessedit_create_tsv=1", "-c", "debug_file=NUL"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(NO_WINDOW)
            .spawn()
            .map_err(failed)?;
        // It reads the whole picture before it writes a word. If it gives up sooner, what it says
        // is worth more than the broken pipe.
        let sent = child.stdin.take().map(|mut stdin| {
            write!(stdin, "P5\n{} {}\n255\n", picture.width, picture.height)
                .and_then(|()| stdin.write_all(&picture.grey))
        });
        let output = child.wait_with_output().map_err(failed)?;
        if !output.status.success() {
            let said = String::from_utf8_lossy(&output.stderr);
            return Err(format!("Tesseract failed: {}", said.trim()));
        }
        sent.transpose().map_err(failed)?;
        let middle = (picture.width as f32 / 2.0, picture.height as f32 / 2.0);
        let mut lines = lines(&String::from_utf8_lossy(&output.stdout));
        lines.retain(|line| !runs_down(line));
        Ok(straightened(lines, middle))
    }
}

/// Whether `line` is printed along the side. Tesseract reads one way of these too, but its words'
/// boxes would be taken for upright ones. Without them a page on its side has no words, and is
/// turned and read again.
fn runs_down(line: &[ReadWord]) -> bool {
    let side = |i: usize, start: f32, pick: fn(f32, f32) -> f32| {
        line.iter().map(|word| word.rect[i]).fold(start, pick)
    };
    let wide = side(2, f32::MIN, f32::max) - side(0, f32::MAX, f32::min);
    let high = side(3, f32::MIN, f32::max) - side(1, f32::MAX, f32::min);
    let letters: usize = line.iter().map(|word| word.text.chars().count()).sum();
    // One or two upright letters can be higher than wide.
    letters > 2 && high > 1.5 * wide
}

/// Tesseract gives upright boxes even where the lines lean, which are then too high and reach into
/// the lines above and below. This finds the lean and gives the boxes as [`Reading`] wants them.
fn straightened(mut lines: Vec<Vec<ReadWord>>, middle: (f32, f32)) -> Reading {
    let lean = lean(&lines);
    let (sin, cos) = lean.sin_cos();
    for ReadWord { rect, .. } in lines.iter_mut().flatten() {
        let [left, top, right, bottom] = *rect;
        let (dx, dy) = (
            (left + right) / 2.0 - middle.0,
            (top + bottom) / 2.0 - middle.1,
        );
        let (x, y) = (
            middle.0 + dx * cos + dy * sin,
            middle.1 - dx * sin + dy * cos,
        );
        // The box that fits into this one when it leans.
        let (wide, high) = (right - left, bottom - top);
        let squared = cos * cos - sin * sin;
        // Never turned inside out, as a long thin dash would be.
        let w = ((wide * cos - high * sin.abs()) / squared).max(1.0) / 2.0;
        let h = ((high * cos - wide * sin.abs()) / squared).max(1.0) / 2.0;
        *rect = [x - w, y - h, x + w, y + h];
    }
    Reading {
        lean: lean.to_degrees(),
        lines,
    }
}

/// How far the lines lean clockwise, in radians: the middle one of the longer lines, as letters
/// that reach up or down make each a little wrong. None if there are too few to tell, or if it
/// is more than a crooked page.
fn lean(lines: &[Vec<ReadWord>]) -> f32 {
    let across = |line: &Vec<ReadWord>| {
        let middle = |r: &[f32; 4]| ((r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0);
        let (first, last) = (middle(&line.first()?.rect), middle(&line.last()?.rect));
        Some((last.0 - first.0, last.1 - first.1))
    };
    let mut spans: Vec<(f32, f32)> = lines.iter().filter_map(across).collect();
    let longest = spans.iter().map(|span| span.0).fold(0.0, f32::max);
    spans.retain(|span| span.0 > longest / 2.0);
    let mut leans: Vec<f32> = spans.iter().map(|(x, y)| (y / x).atan()).collect();
    leans.sort_by(f32::total_cmp);
    let lean = leans.get(leans.len() / 2).copied().unwrap_or(0.0);
    if leans.len() < 3 || lean.abs() > 0.2 {
        return 0.0;
    }
    lean
}

/// The words in Tesseract's table: level, page, block, paragraph, line, word, left, top, width,
/// height, confidence, text. Rows that are not words are passed over.
fn lines(table: &str) -> Vec<Vec<ReadWord>> {
    let mut lines = Vec::new();
    let mut last = None;
    for row in table.lines() {
        let columns: Vec<&str> = row.splitn(12, '\t').collect();
        let [level, _, block, paragraph, line, _, left, top, width, height, _, text] = columns[..]
        else {
            continue;
        };
        let text = text.trim();
        let number = |s: &str| s.parse::<f32>().ok();
        let place = (number(left), number(top), number(width), number(height));
        let (Some(x), Some(y), Some(w), Some(h)) = place else {
            continue;
        };
        if level != "5" || text.is_empty() {
            continue;
        }
        if last.replace((block, paragraph, line)) != Some((block, paragraph, line)) {
            lines.push(Vec::new());
        }
        if let Some(words) = lines.last_mut() {
            words.push(ReadWord {
                text: text.to_owned(),
                rect: [x, y, x + w, y + h],
            });
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Written by hand, for what the corpus does not bring up.
    const TABLE: &str = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\r\n\
        1\t1\t0\t0\t0\t0\t0\t0\t1200\t1800\t-1\t\r\n\
        4\t1\t1\t1\t1\t0\t100\t50\t300\t30\t-1\t\r\n\
        5\t1\t1\t1\t1\t1\t100\t50\t80\t30\t96.5\tThe\r\n\
        5\t1\t1\t1\t1\t2\t190\t52\t110\t28\t91\t\"clock\"\r\n\
        5\t1\t1\t1\t1\t3\t310\t52\t10\t28\t95\t \r\n\
        5\t1\t1\t1\t2\t1\t100\t90\t60\t30\t90\twas\r\n\
        5\t1\t2\t1\t2\t1\t100\t290\t60\t30\t90\tslow\r\n\
        5\t1\t2\t1\t2\r\n";

    #[test]
    fn the_table_becomes_lines_of_words_with_their_boxes() {
        let read = lines(TABLE);
        let texts: Vec<Vec<&str>> = read
            .iter()
            .map(|line| line.iter().map(|w| w.text.as_str()).collect())
            .collect();
        assert_eq!(texts, [vec!["The", "\"clock\""], vec!["was"], vec!["slow"]]);
        assert_eq!(read[0][1].rect, [190.0, 52.0, 300.0, 80.0]);
        assert!(lines("").is_empty());
    }

    /// The first and last words of three lines of `scan_book.pdf`'s page 2, which leans by 1.5
    /// degrees anticlockwise, as Tesseract 5.5.6 gave them.
    const LEANING: &str = "5\t1\t2\t1\t1\t1\t135\t262\t48\t23\t96.597931\tThe\r\n\
         5\t1\t2\t1\t1\t13\t855\t249\t78\t19\t96.736809\tmoon,\r\n\
         5\t1\t3\t1\t1\t1\t141\t485\t21\t22\t93.569443\tA\r\n\
         5\t1\t3\t1\t1\t13\t869\t463\t73\t25\t96.681831\tisland\r\n\
         5\t1\t4\t1\t2\t1\t147\t751\t38\t23\t97.001320\tthe\r\n\
         5\t1\t4\t1\t2\t14\t860\t731\t80\t24\t96.764305\tclocks\r\n";

    #[test]
    fn the_boxes_of_a_crooked_page_are_put_right() {
        let reading = straightened(lines(LEANING), (600.0, 900.0));
        assert!((reading.lean + 1.5).abs() < 0.2, "{}", reading.lean);
        for line in &reading.lines {
            let middle = |i: usize| (line[i].rect[1] + line[i].rect[3]) / 2.0;
            assert!((middle(0) - middle(1)).abs() < 5.0, "one line: {line:?}");
        }
        let island = reading.lines[1][1].rect;
        assert!((22.0..24.0).contains(&(island[3] - island[1])));

        // Too few lines to tell by, and a dash that would have no height left.
        let two = lines(&LEANING.lines().take(4).collect::<Vec<_>>().join("\n"));
        assert_eq!(straightened(two.clone(), (600.0, 900.0)).lines, two);
        let mut dashed = lines(LEANING);
        dashed[0][0].rect = [135.0, 270.0, 235.0, 272.0];
        let dash = &straightened(dashed, (600.0, 900.0)).lines[0][0];
        assert!(dash.rect[3] > dash.rect[1]);
    }

    #[test]
    fn lines_printed_along_the_side_are_left_out() {
        // Page 3 lying on its side, as Tesseract 5.5.6 gave it, and one word standing up.
        let table = "5\t1\t1\t1\t1\t1\t1601\t151\t38\t146\t96.674355\tChapter\r\n\
                     5\t1\t1\t1\t1\t2\t1610\t308\t29\t30\t96.906044\t3.\r\n\
                     5\t1\t2\t1\t1\t1\t1527\t151\t22\t43\t96.883652\tFor\r\n\
                     5\t1\t3\t1\t1\t1\t100\t100\t9\t30\t96\tI\r\n";
        let down: Vec<bool> = lines(table).iter().map(|line| runs_down(line)).collect();
        assert_eq!(down, [true, true, false]);
    }

    #[test]
    fn what_is_missing_is_said() {
        let folder = tempfile::tempdir().expect("temp dir");
        let missing = || Tesseract::new(folder.path()).err().unwrap_or_default();
        assert!(missing().contains("tesseract.exe"));
        std::fs::write(folder.path().join("tesseract.exe"), "").expect("write");
        assert!(missing().contains("eng.traineddata"));
        std::fs::create_dir(folder.path().join("tessdata")).expect("folder");
        std::fs::write(folder.path().join("tessdata/eng.traineddata"), "").expect("write");
        assert_eq!(missing(), "");

        // Not a program at all: an error, no panic.
        let broken = Tesseract::new(folder.path()).expect("all there");
        let picture = Scan {
            width: 1,
            height: 1,
            grey: vec![255],
            size: (1.0, 1.0),
        };
        assert!(broken.read(&picture).is_err());
    }
}
