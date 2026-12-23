use std::path::{Path, PathBuf};

use super::*;
use crate::{doc_key, Position, SideNote};

/// A file with this content, opened as Skolia does: seen, and its position saved.
fn opened(store: &Store, path: &Path, content: &str) -> String {
    std::fs::write(path, content).unwrap();
    let key = store.open_document(path).unwrap().key;
    let position = Position { page: 0, zoom: 0.0 };
    store.save(&key, path, position).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(5));
    key
}

fn note(body: &str, quote: &str, tags: &str, page: u32) -> SideNote {
    SideNote {
        id: format!("{body}{page}"),
        page,
        rect: None,
        quote: quote.into(),
        body: body.into(),
        color: None,
        tags: tags.into(),
    }
}

fn paths(listing: &Listing) -> Vec<&Path> {
    listing.entries.iter().map(|e| e.path.as_path()).collect()
}

fn search(store: &Store, text: &str) -> Listing {
    let query = Query {
        text: text.into(),
        ..Query::default()
    };
    store.library(&query).unwrap()
}

#[test]
fn search_finds_titles_file_names_and_notes_ignoring_case() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("test.db")).unwrap();
    let (a, b) = (dir.path().join("first.pdf"), dir.path().join("second.pdf"));
    let key_a = opened(&store, &a, "a");
    let key_b = opened(&store, &b, "b");
    store.set_title(&key_a, "Équations of Motion").unwrap();
    store
        .keep_note(&key_b, &note("intro\nthe Lemma here", "", "", 3))
        .unwrap();
    store
        .keep_note(&key_b, &note("x", "quoted theorem", "todo", 5))
        .unwrap();

    assert_eq!(paths(&search(&store, "")), [&b, &a], "newest first");
    assert_eq!(paths(&search(&store, "équations")), [&a]);
    assert_eq!(paths(&search(&store, "SECOND")), [&b]);
    let hit = |page, snippet: &str| Hit {
        page,
        snippet: snippet.into(),
    };
    assert_eq!(
        search(&store, "lemma").entries[0].hits,
        [hit(3, "the Lemma here")]
    );
    assert_eq!(
        search(&store, "theorem").entries[0].hits,
        [hit(5, "quoted theorem")]
    );
    assert_eq!(search(&store, "todo").entries[0].hits, [hit(5, "todo")]);
    assert!(search(&store, "nothing like it").entries.is_empty());
}

#[test]
fn folders_tags_and_recent_order_survive_reopening_and_narrow_the_list() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("test.db");
    let store = Store::open(&db).unwrap();
    let (a, b) = (dir.path().join("a.pdf"), dir.path().join("b.pdf"));
    let key_a = opened(&store, &a, "a");
    let key_b = opened(&store, &b, "b");
    store
        .set_labels(&key_a, " Physics ", "read, Optics")
        .unwrap();
    store.set_labels(&key_b, "Maths", "read").unwrap();
    drop(store);

    let store = Store::open(&db).unwrap();
    let all = search(&store, "");
    assert_eq!(paths(&all), [&b, &a]);
    assert_eq!(all.folders, ["Maths", "Physics"]);
    assert_eq!(all.tags, ["Optics", "read"]);
    let narrowed = |folder: Option<&str>, tag: Option<&str>| {
        let query = Query {
            text: String::new(),
            folder: folder.map(Into::into),
            tag: tag.map(Into::into),
        };
        let listing = store.library(&query).unwrap();
        assert_eq!(listing.folders, all.folders, "the lists do not narrow");
        listing.entries.len()
    };
    assert_eq!(narrowed(Some("physics"), None), 1);
    assert_eq!(narrowed(None, Some("READ")), 2);
    assert_eq!(narrowed(Some("Maths"), Some("optics")), 0);
}

#[test]
fn a_missing_file_is_marked_keeps_its_labels_and_can_be_forgotten() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("test.db")).unwrap();
    let old = dir.path().join("old.pdf");
    let key = opened(&store, &old, "same");
    store.set_labels(&key, "F", "t").unwrap();

    let moved = dir.path().join("moved.pdf");
    std::fs::rename(&old, &moved).unwrap();
    let listing = search(&store, "");
    assert!(listing.entries[0].missing);
    assert_eq!(listing.entries[0].folder, "F");

    // Opened where it went: one entry again, with its labels.
    opened(&store, &moved, "same");
    let listing = search(&store, "");
    assert_eq!(paths(&listing), [&moved]);
    assert_eq!(
        (listing.entries[0].missing, &*listing.entries[0].tags),
        (false, "t")
    );

    std::fs::remove_file(&moved).unwrap();
    store.forget(&moved).unwrap();
    assert!(search(&store, "").entries.is_empty());
    assert_eq!(store.recent().unwrap(), Vec::<PathBuf>::new());
    // Back again, it still has them.
    opened(&store, &old, "same");
    assert_eq!(search(&store, "").entries[0].folder, "F");
}

#[test]
fn labels_follow_a_save_and_stay_with_an_unchanged_copy() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("test.db")).unwrap();
    let (a, copy) = (dir.path().join("a.pdf"), dir.path().join("copy.pdf"));
    let old = opened(&store, &a, "old");
    opened(&store, &copy, "old");
    store.set_labels(&old, "F", "t").unwrap();

    std::fs::write(&a, "saved by us").unwrap();
    let new = doc_key(&a).unwrap();
    // The title read from the new content before the labels arrive is kept.
    store.set_title(&new, "New title").unwrap();
    store.carry(&old, &new, &a, &[]).unwrap();

    let listing = search(&store, "");
    let labels = |path: &Path| {
        let entry = listing.entries.iter().find(|e| e.path == path).unwrap();
        (entry.folder.clone(), entry.title.clone())
    };
    assert_eq!(labels(&a), ("F".into(), "New title".into()));
    assert_eq!(labels(&copy), ("F".into(), String::new()));
    // Each path leads to its own content, so that labelling one leaves the other.
    assert_eq!(store.key_at(&a).unwrap(), Some(new));
    assert_eq!(store.key_at(&copy).unwrap(), Some(old));
}

#[test]
fn a_file_another_program_changed_asks_before_losing_its_labels() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("test.db")).unwrap();
    let a = dir.path().join("a.pdf");
    let old = opened(&store, &a, "old");
    store.set_labels(&old, "F", "").unwrap();

    std::fs::write(&a, "someone else's").unwrap();
    let found = store.open_document(&a).unwrap();
    assert_eq!(found.changed_from.as_deref(), Some(old.as_str()));
    store.answer(&found.key, &a, Some(&old)).unwrap();
    assert_eq!(search(&store, "").entries[0].folder, "F");
}
