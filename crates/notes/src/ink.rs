//! The raw ink: every sample of every stroke, and how far each has got into its PDF.

use std::path::Path;

use ink::{Brush, Kind, Sample, Stroke};
use rusqlite::{params, OptionalExtension};

use crate::{NotesError, Store};

/// How far a kept stroke has got into the PDF.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Not written yet.
    New,
    /// Written.
    Saved,
    /// Erased, and still to be taken out of the file.
    Erased,
}

/// One stroke as kept.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredStroke {
    pub id: String,
    pub page: u32,
    pub stroke: Stroke,
    pub status: Status,
}

/// x, y and pressure as `f32`, time as `f64`, all little-endian.
const SAMPLE_BYTES: usize = 20;

fn pack(samples: &[Sample]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(samples.len() * SAMPLE_BYTES);
    for s in samples {
        for value in [s.x, s.y, s.pressure] {
            bytes.extend(value.to_le_bytes());
        }
        bytes.extend(s.time.to_le_bytes());
    }
    bytes
}

/// Far beyond any page, even one over PDF's 14400 points a side: a stroke much farther out would
/// take forever to draw.
const FARTHEST: f32 = 200_000.0;
/// Wider than any brush, for the same reason.
const WIDEST: f32 = 1000.0;

/// What [`pack`] wrote; a sample that is cut short, not a number or off any page is left out.
fn unpack(bytes: &[u8]) -> Vec<Sample> {
    let (whole, _) = bytes.as_chunks::<SAMPLE_BYTES>();
    whole
        .iter()
        .map(|b| {
            let float = |at: usize| f32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
            let mut time = [0; 8];
            time.copy_from_slice(&b[12..]);
            Sample {
                x: float(0),
                y: float(4),
                pressure: float(8),
                time: f64::from_le_bytes(time),
            }
        })
        .filter(|s| s.x.abs() <= FARTHEST && s.y.abs() <= FARTHEST && s.pressure.is_finite())
        .collect()
}

impl Store {
    /// Keeps a stroke just drawn, not yet in the file.
    pub fn keep_stroke(
        &self,
        doc: &str,
        id: &str,
        page: u32,
        stroke: &Stroke,
    ) -> Result<(), NotesError> {
        let brush = stroke.brush;
        let [r, g, b] = brush.color;
        self.conn.execute(
            "INSERT OR REPLACE INTO ink
               (id, doc_hash, page, kind, color, width, opacity, curve, samples, status)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0)",
            params![
                id,
                doc,
                page,
                brush.kind as u8,
                u32::from_be_bytes([0, r, g, b]),
                brush.width,
                brush.opacity,
                brush.curve,
                pack(&stroke.samples),
            ],
        )?;
        Ok(())
    }

    /// Records that a stroke was erased; `in_file` if the PDF has it or may be getting it, in
    /// which case it is remembered until taken out.
    pub fn erase_stroke(&self, doc: &str, id: &str, in_file: bool) -> Result<(), NotesError> {
        let sql = if in_file {
            "UPDATE ink SET status = 2 WHERE doc_hash = ?1 AND id = ?2"
        } else {
            "DELETE FROM ink WHERE doc_hash = ?1 AND id = ?2"
        };
        self.conn.execute(sql, [doc, id])?;
        Ok(())
    }

    /// A save has put the strokes `added` in the file, now known as `doc`, and taken `removed`
    /// out of it.
    pub fn ink_saved<'a>(
        &self,
        doc: &str,
        added: impl IntoIterator<Item = &'a str>,
        removed: impl IntoIterator<Item = &'a str>,
    ) -> Result<(), NotesError> {
        let tx = self.conn.unchecked_transaction()?;
        for id in added {
            // One erased while the save ran stays to be taken out.
            tx.execute(
                "UPDATE ink SET status = 1 WHERE doc_hash = ?1 AND id = ?2 AND status = 0",
                [doc, id],
            )?;
        }
        for id in removed {
            // Whatever its status says: if recording the erasing failed, the stroke must not
            // come back. Names are never used again.
            tx.execute("DELETE FROM ink WHERE doc_hash = ?1 AND id = ?2", [doc, id])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// A document's strokes, in the order drawn. One of an unknown kind or with damaged values is
    /// left out.
    pub fn strokes(&self, doc: &str) -> Result<Vec<StoredStroke>, NotesError> {
        let mut statement = self.conn.prepare(
            "SELECT id, page, kind, color, width, opacity, curve, samples, status
             FROM ink WHERE doc_hash = ?1 ORDER BY rowid",
        )?;
        let rows = statement.query_map([doc], |row| {
            let kind: u32 = row.get(2)?;
            let color: u32 = row.get(3)?;
            let [_, r, g, b] = color.to_be_bytes();
            let samples: Vec<u8> = row.get(7)?;
            let status = match row.get(8)? {
                1 => Status::Saved,
                2 => Status::Erased,
                _ => Status::New,
            };
            let width: f32 = row.get(4)?;
            let kind = Kind::ALL.get(kind as usize);
            let Some(&kind) = kind.filter(|_| (0.0..=WIDEST).contains(&width)) else {
                return Ok(None);
            };
            Ok(Some(StoredStroke {
                id: row.get(0)?,
                page: row.get(1)?,
                stroke: Stroke {
                    brush: Brush {
                        kind,
                        color: [r, g, b],
                        width,
                        opacity: row.get(5)?,
                        curve: row.get(6)?,
                    },
                    samples: unpack(&samples),
                },
                status,
            }))
        })?;
        let mut strokes = Vec::new();
        for row in rows {
            match row {
                Ok(stroke) => strokes.extend(stroke),
                // A value of the wrong type or out of range costs its own stroke only.
                Err(
                    rusqlite::Error::InvalidColumnType(..)
                    | rusqlite::Error::IntegralValueOutOfRange(..)
                    | rusqlite::Error::FromSqlConversionFailure(..),
                ) => {}
                Err(e) => return Err(e.into()),
            }
        }
        Ok(strokes)
    }

    /// Notes that the file with key `old` is about to be replaced by one with key `new`.
    /// [`carry`](Store::carry) forgets it.
    pub fn note_move(&self, old: &str, new: &str) -> Result<(), NotesError> {
        self.conn.execute(
            "INSERT OR REPLACE INTO moves (old_hash, new_hash) VALUES (?1, ?2)",
            [old, new],
        )?;
        Ok(())
    }

    /// Finishes a move that was noted but never made, as after a crash, for the file at `path`
    /// now found to have `key`.
    pub fn recover_move(&self, key: &str, path: &Path) -> Result<(), NotesError> {
        let old: Option<String> = self
            .conn
            .query_row(
                "SELECT old_hash FROM moves WHERE new_hash = ?1",
                [key],
                |row| row.get(0),
            )
            .optional()?;
        match old {
            Some(old) => self.carry(&old, key, path, &[]),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stroke() -> Stroke {
        let sample = |x, pressure, time| Sample {
            x,
            y: 2.5,
            pressure,
            time,
        };
        Stroke {
            brush: Brush {
                curve: 1.5,
                ..Brush::new(Kind::Marker, [255, 214, 10])
            },
            samples: vec![sample(1.0, 0.25, 7.125), sample(1.5, 0.75, 7.25)],
        }
    }

    fn statuses(store: &Store, doc: &str) -> Vec<(String, Status)> {
        let strokes = store.strokes(doc).unwrap();
        strokes.into_iter().map(|s| (s.id, s.status)).collect()
    }

    #[test]
    fn a_stroke_comes_back_with_every_sample_and_setting() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("test.db");
        Store::open(&db)
            .unwrap()
            .keep_stroke("doc", "a", 3, &stroke())
            .unwrap();
        // As after a crash: only what is on disk.
        let kept = Store::open(&db).unwrap().strokes("doc").unwrap();
        assert_eq!(
            kept,
            [StoredStroke {
                id: "a".into(),
                page: 3,
                stroke: stroke(),
                status: Status::New,
            }]
        );
    }

    #[test]
    fn a_stroke_goes_from_new_to_saved_to_erased_to_gone() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("test.db")).unwrap();
        for id in ["a", "b", "c"] {
            store.keep_stroke("doc", id, 0, &stroke()).unwrap();
        }
        // Never in the file: nothing to remember.
        store.erase_stroke("doc", "a", false).unwrap();
        // Erased while the save that adds it runs.
        store.erase_stroke("doc", "c", true).unwrap();
        store.ink_saved("doc", ["b", "c"], []).unwrap();
        let expected = [("b".into(), Status::Saved), ("c".into(), Status::Erased)];
        assert_eq!(statuses(&store, "doc"), expected);
        store.erase_stroke("doc", "b", true).unwrap();
        store.ink_saved("doc", [], ["b", "c"]).unwrap();
        assert_eq!(statuses(&store, "doc"), []);
    }

    #[test]
    fn a_move_cut_short_is_finished_when_the_new_file_is_met() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("test.db")).unwrap();
        store.keep_stroke("old", "a", 0, &stroke()).unwrap();
        store.note_move("old", "new").unwrap();
        // A file that is not the one written leaves the ink alone.
        let path = dir.path().join("a.pdf");
        store.recover_move("other", &path).unwrap();
        assert_eq!(statuses(&store, "old").len(), 1);
        store.recover_move("new", &path).unwrap();
        assert_eq!(statuses(&store, "new").len(), 1);
        assert_eq!(statuses(&store, "old"), []);
        // Forgotten once made.
        store.keep_stroke("old", "b", 0, &stroke()).unwrap();
        store.recover_move("new", &path).unwrap();
        assert_eq!(statuses(&store, "old").len(), 1);
    }

    #[test]
    fn a_damaged_stroke_or_sample_is_left_out_alone() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("test.db")).unwrap();
        for id in ["words", "color", "wide", "far"] {
            store.keep_stroke("doc", id, 0, &stroke()).unwrap();
        }
        let mut far = stroke();
        far.samples[0].x = 1e30;
        store.keep_stroke("doc", "far", 0, &far).unwrap();
        let damage = [
            "UPDATE ink SET width = 'thick' WHERE id = 'words'",
            "UPDATE ink SET color = -1 WHERE id = 'color'",
            "UPDATE ink SET width = 1e30 WHERE id = 'wide'",
        ];
        for sql in damage {
            store.conn.execute(sql, []).unwrap();
        }
        let kept = store.strokes("doc").unwrap();
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].id, "far");
        assert_eq!(kept[0].stroke.samples, stroke().samples[1..]);
    }

    #[test]
    fn a_cut_or_garbled_sample_is_left_out() {
        let mut bytes = pack(&stroke().samples);
        bytes[..4].copy_from_slice(&f32::NAN.to_le_bytes());
        bytes.push(0);
        assert_eq!(unpack(&bytes), stroke().samples[1..]);
    }
}
