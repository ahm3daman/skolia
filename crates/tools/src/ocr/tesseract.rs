//! Tesseract, run as a program of its own, for a Windows without English OCR. It has never read a
//! real page here: its language data is still the owner's to allow (ADR-0017).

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
        Ok(words(&String::from_utf8_lossy(&output.stdout)))
    }
}

/// The words in Tesseract's table: level, page, block, paragraph, line, word, left, top, width,
/// height, confidence, text. Rows that are not words are passed over.
fn words(table: &str) -> Reading {
    let mut reading = Reading::default();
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
            reading.lines.push(Vec::new());
        }
        if let Some(words) = reading.lines.last_mut() {
            words.push(ReadWord {
                text: text.to_owned(),
                rect: [x, y, x + w, y + h],
            });
        }
    }
    reading
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Written by hand after Tesseract's documentation; it has not come from the program.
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
        let reading = words(TABLE);
        let lines: Vec<Vec<&str>> = reading
            .lines
            .iter()
            .map(|line| line.iter().map(|w| w.text.as_str()).collect())
            .collect();
        assert_eq!(lines, [vec!["The", "\"clock\""], vec!["was"], vec!["slow"]]);
        assert_eq!(reading.lines[0][1].rect, [190.0, 52.0, 300.0, 80.0]);
        assert_eq!(words(""), Reading::default());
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
