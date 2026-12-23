//! Tesseract, run as a program of its own, for a Windows without English OCR (ADR-0017).

use std::io::{ErrorKind, Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use engine::{Progress, Scan};

use super::{ReadWord, Reader, Reading};

/// `CREATE_NO_WINDOW`: no console flashes up for every page.
const NO_WINDOW: u32 = 0x0800_0000;
/// For one picture. A page takes about half a second; one at the largest size took 8.
const LONGEST: Duration = Duration::from_secs(120);
const PROGRAM: &str = "tesseract.exe";
const DATA: &str = "tessdata";

/// The program and its language data, both in one folder.
pub(super) struct Tesseract {
    folder: PathBuf,
}

impl Tesseract {
    /// Or which part of it is missing from `folder`.
    pub(super) fn new(folder: &Path) -> Result<Self, String> {
        if !folder.join(PROGRAM).is_file() {
            return Err(format!("{PROGRAM} is not installed with Skolia"));
        }
        if !folder.join(DATA).join("eng.traineddata").is_file() {
            return Err("its English data, eng.traineddata, is missing".into());
        }
        let folder = folder.to_owned();
        Ok(Self { folder })
    }
}

impl Reader for Tesseract {
    fn largest_side(&self) -> u32 {
        // It takes up to 32,767; more than this only takes longer.
        10_000
    }

    fn read(&self, picture: &Scan, progress: &Progress) -> Result<Reading, String> {
        let mut command = Command::new(self.folder.join(PROGRAM));
        command
            .args(["stdin", "stdout", "-l", "eng", "--dpi", "200"])
            // It stops in a folder with letters outside the system's code page, as that of the PDF
            // may be.
            .current_dir(&self.folder)
            .args(["--tessdata-dir", DATA])
            .args(["-c", "tessedit_create_tsv=1", "-c", "debug_file=NUL"]);
        let table = run(&mut command, picture, progress, LONGEST).map_err(|why| {
            if self.folder.as_os_str().is_ascii() || progress.cancelled() {
                return why;
            }
            let folder = self.folder.display();
            format!("{why}. It may not run in {folder}: move Skolia to a folder with a plain name")
        })?;
        let middle = (picture.width as f32 / 2.0, picture.height as f32 / 2.0);
        let mut lines = lines(&String::from_utf8_lossy(&table));
        lines.retain(|line| !runs_down(line));
        Ok(straightened(lines, middle))
    }
}

fn failed(e: std::io::Error) -> String {
    format!("Tesseract could not be run: {e}")
}

/// Gives `picture` to the program and returns what it writes. Ends it when `progress` is
/// cancelled, or once it has taken `longest`.
fn run(
    command: &mut Command,
    picture: &Scan,
    progress: &Progress,
    longest: Duration,
) -> Result<Vec<u8>, String> {
    let piped = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = piped.creation_flags(NO_WINDOW).spawn().map_err(failed)?;
    let (stdin, stdout, stderr) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
    // Each pipe on a thread of its own, as a full or an empty one would hold us up for ever.
    std::thread::scope(|scope| {
        let sent = scope.spawn(|| {
            let mut stdin = stdin.ok_or(ErrorKind::BrokenPipe)?;
            write!(stdin, "P5\n{} {}\n255\n", picture.width, picture.height)?;
            stdin.write_all(&picture.grey)
        });
        let written = scope.spawn(|| all_of(stdout));
        let said = scope.spawn(|| all_of(stderr));
        let status = wait(&mut child, progress, longest)?;
        let ended = |_| "Tesseract could not be listened to".to_owned();
        let said = said.join().map_err(ended)?.map_err(failed)?;
        // If it gives up early, what it says is worth more than the broken pipe.
        if !status.success() {
            let said = String::from_utf8_lossy(&said);
            return Err(format!("Tesseract failed: {}", said.trim()));
        }
        sent.join().map_err(ended)?.map_err(failed)?;
        written.join().map_err(ended)?.map_err(failed)
    })
}

/// Everything that comes out of `pipe`.
fn all_of(pipe: Option<impl Read>) -> std::io::Result<Vec<u8>> {
    let mut all = Vec::new();
    if let Some(mut pipe) = pipe {
        pipe.read_to_end(&mut all)?;
    }
    Ok(all)
}

/// Waits for `child` to end by itself; if it is not to go on, ends it and says why.
fn wait(child: &mut Child, progress: &Progress, longest: Duration) -> Result<ExitStatus, String> {
    let start = Instant::now();
    let why = loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) if progress.cancelled() => break "cancelled".into(),
            Ok(None) if start.elapsed() > longest => {
                break format!("Tesseract took more than {} seconds", longest.as_secs());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            Err(e) => break failed(e),
        }
    };
    let _ = child.kill();
    let _ = child.wait();
    Err(why)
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
    use std::sync::atomic::Ordering;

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
        assert!(broken.read(&blank(1), &Progress::default()).is_err());
    }

    fn blank(side: usize) -> Scan {
        Scan {
            width: side,
            height: side,
            grey: vec![255; side * side],
            size: (1.0, 1.0),
        }
    }

    #[test]
    fn a_program_that_hangs_is_ended() {
        // Takes a minute, and never the picture, which is more than a pipe holds.
        let hang = |progress: &Progress, longest| {
            let start = Instant::now();
            let mut command = Command::new("ping");
            command.args(["-n", "60", "127.0.0.1"]);
            let read = run(&mut command, &blank(1000), progress, longest);
            assert!(start.elapsed() < Duration::from_secs(20));
            read.expect_err("no table")
        };
        let second = Duration::from_secs(1);
        let late = hang(&Progress::default(), second);
        assert_eq!(late, "Tesseract took more than 1 seconds");

        let progress = Progress::default();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(second);
                progress.cancel.store(true, Ordering::Relaxed);
            });
            assert_eq!(hang(&progress, LONGEST), "cancelled");
        });
    }
}
