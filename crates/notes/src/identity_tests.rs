use std::path::{Path, PathBuf};

use ink::{Brush, Kind, Sample, Stroke};

use super::*;
use crate::{PlaceMark, Position, SideNote, Status};

const MARK: PlaceMark = PlaceMark {
    letter: 'A',
    page: 4,
    at: (72.0, 500.5),
};

fn side_note() -> SideNote {
    SideNote {
        id: "n".into(),
        page: 1,
        rect: Some((1.0, 2.0, 3.0, 4.0)),
        quote: "these words".into(),
        body: "why?".into(),
        color: Some([9, 8, 7]),
        tags: "proof".into(),
    }
}

struct Folder {
    dir: tempfile::TempDir,
    store: Store,
}

impl Folder {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("test.db")).unwrap();
        Self { dir, store }
    }

    fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.dir.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    fn open(&self, path: &Path) -> Identity {
        self.store.open_document(path).unwrap()
    }

    fn draw(&self, key: &str, id: &str) {
        let sample = Sample {
            x: 1.0,
            y: 2.0,
            pressure: 0.5,
            time: 0.0,
        };
        let stroke = Stroke {
            brush: Brush::new(Kind::Pen, [0; 3]),
            samples: vec![sample],
        };
        self.store.keep_stroke(key, id, 0, &stroke).unwrap();
    }

    fn annotate(&self, key: &str) {
        self.store.keep_note(key, &side_note()).unwrap();
        self.draw(key, "a");
        self.store.ink_saved(key, ["a"], []).unwrap();
        self.store.set_rotation(key, 0, 1).unwrap();
        self.store.set_mark(key, MARK).unwrap();
    }

    fn ink(&self, key: &str) -> Vec<(String, Status)> {
        let strokes = self.store.strokes(key).unwrap();
        strokes.into_iter().map(|s| (s.id, s.status)).collect()
    }

    /// Notes, mark, saved stroke and turned page, as [`annotate`] left them.
    fn has_all(&self, key: &str) -> bool {
        self.store.notes(key).unwrap() == [side_note()]
            && self.store.marks(key).unwrap() == [MARK]
            && self.ink(key).contains(&("a".into(), Status::Saved))
            && self.store.rotations(key).unwrap() == [(0, 1)]
    }

    /// As the app does after writing the file: `added` are the strokes the save put in.
    fn save(&self, path: &Path, old: &str, bytes: &[u8], added: &[&str]) -> String {
        std::fs::write(path, bytes).unwrap();
        let new = doc_key(path).unwrap();
        self.store.carry(old, &new, path, added).unwrap();
        self.store
            .ink_saved(&new, added.iter().copied(), [])
            .unwrap();
        new
    }
}

fn saved(id: &str) -> (String, Status) {
    (id.into(), Status::Saved)
}

#[test]
fn everything_stays_with_a_file_that_is_renamed_or_moved() {
    let folder = Folder::new();
    let path = folder.write("a.pdf", b"one");
    let key = folder.open(&path).key;
    folder.annotate(&key);
    std::fs::create_dir(folder.dir.path().join("sub")).unwrap();
    let moved = folder.dir.path().join("sub").join("renamed.pdf");
    std::fs::rename(&path, &moved).unwrap();
    let found = folder.open(&moved);
    assert_eq!((found.key.as_str(), found.changed_from), (&*key, None));
    assert!(folder.has_all(&key));
    // Another file under the old name is not taken for a new version of the one that left.
    let other = folder.write("a.pdf", b"unrelated");
    assert_eq!(folder.open(&other).changed_from, None);
}

#[test]
fn our_save_moves_everything_to_the_new_content() {
    let folder = Folder::new();
    let path = folder.write("a.pdf", b"one");
    let old = folder.open(&path).key;
    folder.annotate(&old);
    folder.draw(&old, "b");
    let new = folder.save(&path, &old, b"one+b", &["b"]);
    assert!(folder.has_all(&new));
    assert_eq!(folder.ink(&new), [saved("a"), saved("b")]);
    assert_eq!(folder.ink(&old), []);
    assert_eq!(folder.store.notes(&old).unwrap(), []);
    let again = folder.open(&path);
    assert_eq!((again.key, again.changed_from), (new, None));
}

#[test]
fn identical_copies_share_until_one_is_changed_then_each_keeps_its_own() {
    let folder = Folder::new();
    let a = folder.write("a.pdf", b"one");
    let b = folder.write("b.pdf", b"one");
    let shared = folder.open(&a).key;
    folder.annotate(&shared);
    folder.draw(&shared, "gone");
    folder.store.ink_saved(&shared, ["gone"], []).unwrap();
    assert_eq!(folder.open(&b).key, shared);

    // In `a`, one stroke is drawn and another erased, then it is saved.
    folder.draw(&shared, "b");
    folder.store.erase_stroke(&shared, "gone", true).unwrap();
    let new = folder.save(&a, &shared, b"one+b-gone", &["b"]);
    folder.store.ink_saved(&new, [], ["gone"]).unwrap();

    assert!(folder.has_all(&new) && folder.has_all(&shared));
    assert_eq!(folder.ink(&new), [saved("a"), saved("b")]);
    assert_eq!(folder.ink(&shared), [saved("a"), saved("gone")]);
    assert_eq!(folder.open(&b).key, shared);
    // Each on its own from here.
    folder.store.erase_stroke(&shared, "a", true).unwrap();
    assert_eq!(folder.ink(&new)[0], saved("a"));
}

#[test]
fn a_save_leaves_what_waits_to_be_written_into_an_open_twin() {
    let folder = Folder::new();
    let a = folder.write("a.pdf", b"one");
    folder.write("b.pdf", b"one");
    let shared = folder.open(&a).key;
    folder.open(&folder.dir.path().join("b.pdf"));
    folder.draw(&shared, "old");
    folder.store.ink_saved(&shared, ["old"], []).unwrap();
    // Drawn on `a`; drawn on and erased from `b`.
    folder.draw(&shared, "in a");
    folder.draw(&shared, "in b");
    folder.store.erase_stroke(&shared, "old", true).unwrap();

    std::fs::write(&a, b"one+a").unwrap();
    let new = doc_key(&a).unwrap();
    let theirs = ["in b", "old"];
    folder
        .store
        .carry_beside_a_twin(&shared, &new, &a, &["in a"], &theirs)
        .unwrap();
    folder.store.ink_saved(&new, ["in a"], []).unwrap();

    assert_eq!(folder.ink(&new), [saved("old"), saved("in a")]);
    let waiting = [("old".into(), Status::Erased), ("in b".into(), Status::New)];
    assert_eq!(folder.ink(&shared), waiting);
}

#[test]
fn a_copy_on_a_drive_that_is_not_there_keeps_its_data() {
    let folder = Folder::new();
    let a = folder.write("a.pdf", b"one");
    let drive = folder.dir.path().join("drive");
    std::fs::create_dir(&drive).unwrap();
    let b = drive.join("b.pdf");
    std::fs::write(&b, b"one").unwrap();
    let old = folder.open(&a).key;
    folder.open(&b);
    folder.annotate(&old);
    std::fs::remove_dir_all(&drive).unwrap();
    let new = folder.save(&a, &old, b"two", &[]);
    assert!(folder.has_all(&new) && folder.has_all(&old));
}

#[test]
fn a_save_cut_short_survives_a_save_of_its_twin() {
    let folder = Folder::new();
    let a = folder.write("a.pdf", b"one");
    let b = folder.write("b.pdf", b"one");
    let old = folder.open(&a).key;
    folder.open(&b);
    folder.annotate(&old);
    // `a` is replaced and the program dies; `b` is then opened and saved first.
    let next = folder.write("next.tmp", b"one+a");
    folder
        .store
        .note_move(&old, &doc_key(&next).unwrap())
        .unwrap();
    std::fs::rename(&next, &a).unwrap();
    folder.open(&b);
    let next = folder.write("next.tmp", b"one+b");
    let new_b = doc_key(&next).unwrap();
    folder.store.note_move(&old, &new_b).unwrap();
    std::fs::rename(&next, &b).unwrap();
    folder.store.carry(&old, &new_b, &b, &[]).unwrap();

    let found = folder.open(&a);
    assert!(folder.has_all(&found.key) && folder.has_all(&new_b));
}

#[test]
fn large_files_alike_at_both_ends_are_told_apart() {
    let folder = Folder::new();
    let mut bytes = vec![0; 3 * KEY_CHUNK as usize];
    let a = folder.write("a.pdf", &bytes);
    bytes[KEY_CHUNK as usize + 7] = 1;
    let b = folder.write("b.pdf", &bytes);
    assert_eq!(ends_key(&a).unwrap(), ends_key(&b).unwrap());
    let key = folder.open(&a).key;
    folder.annotate(&key);
    let other = folder.open(&b).key;
    assert_ne!(other, key);
    assert_eq!(folder.store.notes(&other).unwrap(), []);
}

#[test]
fn a_large_files_rows_under_its_old_key_are_found() {
    let folder = Folder::new();
    let path = folder.write("big.pdf", &vec![0; 3 * KEY_CHUNK as usize]);
    let old = ends_key(&path).unwrap();
    folder.annotate(&old);
    let found = folder.open(&path);
    assert_ne!(found.key, old);
    assert_eq!(found.changed_from, None);
    assert!(folder.has_all(&found.key));
}

#[test]
fn a_file_another_program_changed_is_asked_about_until_answered() {
    for bring in [true, false] {
        let folder = Folder::new();
        let path = folder.write("a.pdf", b"one");
        let old = folder.open(&path).key;
        folder.annotate(&old);
        std::fs::write(&path, b"changed elsewhere").unwrap();
        let asked = folder.open(&path);
        assert_eq!(asked.changed_from.as_deref(), Some(old.as_str()));
        // Nothing done before the answer counts as one: not reading, turning a page, drawing,
        // or the save that drawing brings.
        let at = Position { page: 0, zoom: 0.0 };
        folder.store.save(&asked.key, &path, at).unwrap();
        folder.store.set_rotation(&asked.key, 5, 2).unwrap();
        folder.draw(&asked.key, "early");
        assert_eq!(folder.open(&path), asked);
        let now = folder.save(&path, &asked.key, b"changed+early", &["early"]);
        let asked = folder.open(&path);
        assert_eq!(asked.key, now);
        assert_eq!(asked.changed_from.as_deref(), Some(old.as_str()));

        let from = bring.then_some(old.as_str());
        folder.store.answer(&now, &path, from).unwrap();
        assert_eq!(folder.open(&path).changed_from, None);
        // Brought ink is to be written again; the changed file may not hold it.
        let new = |id: &str| (id.to_owned(), Status::New);
        assert_eq!(folder.ink(&now).contains(&new("a")), bring);
        let early = if bring { new("early") } else { saved("early") };
        assert!(folder.ink(&now).contains(&early));
        assert!(folder.store.rotations(&now).unwrap().contains(&(5, 2)));
        assert_eq!(folder.has_all(&old), !bring);
    }
}

#[test]
fn marks_alone_are_asked_about_and_a_brought_one_wins_over_a_new_one() {
    let folder = Folder::new();
    let path = folder.write("a.pdf", b"one");
    let old = folder.open(&path).key;
    folder.store.set_mark(&old, MARK).unwrap();
    std::fs::write(&path, b"changed elsewhere").unwrap();
    let asked = folder.open(&path);
    assert_eq!(asked.changed_from.as_deref(), Some(old.as_str()));
    let early = |letter| PlaceMark {
        letter,
        page: 0,
        at: (1.0, 2.0),
    };
    for letter in ['A', 'B'] {
        folder.store.set_mark(&asked.key, early(letter)).unwrap();
    }
    // Marks of its own do not withdraw the question.
    assert_eq!(folder.open(&path), asked);
    folder.store.answer(&asked.key, &path, Some(&old)).unwrap();
    assert_eq!(folder.store.marks(&asked.key).unwrap(), [MARK, early('B')]);
}

#[test]
fn a_save_cut_short_by_a_crash_is_finished_at_the_next_open() {
    let folder = Folder::new();
    let path = folder.write("a.pdf", b"one");
    let old = folder.open(&path).key;
    folder.annotate(&old);
    let next = folder.write("next.tmp", b"one+ink");
    let new = doc_key(&next).unwrap();
    folder.store.note_move(&old, &new).unwrap();
    // Replaced, and then the program died.
    std::fs::rename(&next, &path).unwrap();
    let found = folder.open(&path);
    assert_eq!((found.key.as_str(), found.changed_from), (&*new, None));
    assert!(folder.has_all(&new));
}

#[test]
fn an_older_database_loses_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("old.db");
    let path = dir.path().join("a.pdf");
    std::fs::write(&path, b"one").unwrap();
    let key = doc_key(&path).unwrap();
    // The database as version 5 left it.
    let old = rusqlite::Connection::open(&db).unwrap();
    for sql in &crate::MIGRATIONS[..5] {
        old.execute_batch(sql).unwrap();
    }
    old.pragma_update(None, "user_version", 5).unwrap();
    old.execute(
        "INSERT INTO positions (doc_hash, page, zoom, path) VALUES (?1, 3, 1.5, ?2)",
        params![key, path.to_string_lossy()],
    )
    .unwrap();
    old.execute("INSERT INTO rotations VALUES (?1, 2, 1)", [&key])
        .unwrap();
    for id in ["z", "a"] {
        old.execute(
            "INSERT INTO ink VALUES (?1, ?2, 0, 0, 0, 2.0, 1.0, 1.0, x'', 1)",
            [id, &key],
        )
        .unwrap();
    }
    drop(old);

    let store = Store::open(&db).unwrap();
    assert_eq!(
        store.position(&key).unwrap(),
        Some(Position { page: 3, zoom: 1.5 })
    );
    assert_eq!(store.rotations(&key).unwrap(), [(2, 1)]);
    let ids: Vec<_> = store
        .strokes(&key)
        .unwrap()
        .into_iter()
        .map(|s| s.id)
        .collect();
    assert_eq!(ids, ["z", "a"], "in the order drawn");
    // The path it was seen at is known: another program's change there is noticed.
    std::fs::write(&path, b"two").unwrap();
    assert_eq!(store.open_document(&path).unwrap().changed_from, Some(key));
}
