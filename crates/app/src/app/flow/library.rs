//! The library window: filing and tagging a document, finding it again after a restart by its
//! title or a note, and opening it at the note's page.

use notes::{Query, SideNote, Store};

use super::*;

const TITLE: &str = "Entanglement Harvesting: A Test Paper";

fn listed(window: &mut Driven) {
    window.until("the library", |s| {
        s.library_view.as_ref().is_some_and(|v| v.listing.is_some())
    });
    window.rest();
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_document_is_filed_found_again_and_opened_at_a_note() {
    let dir = tempfile::tempdir().expect("temp dir");
    let corpus = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus");
    let copy = |name: &str| {
        let path = dir.path().join(name);
        std::fs::copy(corpus.join(name), &path).expect("copy");
        path
    };
    let (paper, other) = (copy("equations.pdf"), copy("plain.pdf"));
    let db = dir.path().join("test.db");

    drop(open_at(&paper, Some(db.clone())));
    let note = SideNote {
        id: "1".into(),
        page: 1,
        rect: None,
        quote: String::new(),
        body: "a needle in it".into(),
        color: None,
        tags: String::new(),
    };
    let key = notes::doc_key(&paper).expect("key");
    let store = Store::open(&db).expect("database");
    store.keep_note(&key, &note).expect("note");

    let mut window = open_at(&other, Some(db.clone()));
    window.key(Key::L, Modifiers::CTRL);
    listed(&mut window);
    window.press(TITLE);
    window.press("Folder");
    window.type_text("Physics");
    // A brush key typed into a field is only a letter.
    window.key(Key::P, Modifiers::NONE);
    assert_eq!(window.app.state.ink.held, None);
    window.press("Tags, comma separated");
    window.type_text("to read");
    window.key(Key::Escape, Modifiers::NONE);
    assert!(window.app.state.library_view.is_none());
    drop(window);

    let kept = store.library(&Query::default()).expect("list");
    assert_eq!(
        (kept.folders, kept.tags),
        (vec!["Physics".to_owned()], vec!["to read".to_owned()])
    );

    let mut window = open_at(&other, Some(db));
    window.key(Key::L, Modifiers::CTRL);
    listed(&mut window);
    window.type_text("harvesting");
    window.until("the title search", |s| {
        let listing = s.library_view.as_ref().and_then(|v| v.listing.as_ref());
        listing.is_some_and(|l| l.entries.len() == 1)
    });
    window.rest();
    assert!(window.find(TITLE).is_some());
    for _ in 0.."harvesting".len() {
        window.key(Key::Backspace, Modifiers::NONE);
    }
    window.type_text("needle");
    window.until("the note search", |s| {
        let listing = s.library_view.as_ref().and_then(|v| v.listing.as_ref());
        listing.is_some_and(|l| l.entries.iter().any(|e| !e.hits.is_empty()))
    });
    window.press("p. 2  a needle in it");
    window.until("the note's page", |s| {
        let shown = s.doc.opened.as_ref().is_some_and(|o| o.path == paper);
        shown && s.view.restore_page.is_none() && s.view.current_page == 1
    });
    assert!(window.app.state.library_view.is_none());

    // A file that has gone is marked, and can be taken off the list.
    std::fs::remove_file(&other).expect("remove");
    window.key(Key::L, Modifiers::CTRL);
    listed(&mut window);
    assert!(window.find("missing").is_some());
    window.press("plain.pdf");
    window.press("Remove from library");
    window.until("the removal", |s| {
        let listing = s.library_view.as_ref().and_then(|v| v.listing.as_ref());
        listing.is_some_and(|l| l.entries.len() == 1)
    });
}
