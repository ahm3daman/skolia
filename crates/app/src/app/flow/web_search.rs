//! Looking the selected words up on a website, from the right-click menu. The address is only asked
//! for: nothing in a test hands it to a browser.

use super::links::{on_screen, window, EQUATION};
use super::*;

const SITES: [&str; 4] = [
    "Search arXiv",
    "Search Google Scholar",
    "Search Wikipedia",
    "Search Google",
];

/// Drags over "The energy is given by Eq. (1)", whose last words are a link.
fn select_first_sentence(window: &mut Driven) {
    let (from, to) = ((73.0, 683.0), (227.0, 683.0));
    let (from, to) = (on_screen(window, from), on_screen(window, to));
    window.drag(from, to);
    window.rest();
    assert!(window.app.state.view.selection.is_some());
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_click_asks_for_exactly_the_address_of_the_selected_words() {
    let (_dir, mut window) = window();
    let words = on_screen(&window, (100.0, 683.0));
    select_first_sentence(&mut window);
    let query = "The%20energy%20is%20given%20by%20Eq.%20%281%29";
    let addresses = [
        "https://arxiv.org/search/?searchtype=all&query=",
        "https://scholar.google.com/scholar?q=",
        "https://en.wikipedia.org/w/index.php?search=",
        "https://www.google.com/search?q=",
    ];
    for (site, address) in SITES.into_iter().zip(addresses) {
        window.secondary_click(words);
        assert!(window.find("Rotate page right").is_some());
        assert!(window.opened_urls.is_empty(), "only a click asks");
        window.press(site);
        let asked = std::mem::take(&mut window.opened_urls);
        assert_eq!(asked, [format!("{address}{query}")]);
        assert_eq!(window.find(site), None, "the menu closes");
    }
    assert!(
        window.app.state.view.selection.is_some(),
        "it stays selected"
    );

    // Off the selection, the menu is the page's alone.
    let blank = on_screen(&window, (100.0, 500.0));
    window.secondary_click(blank);
    assert!(window.find("Rotate page right").is_some());
    assert!(SITES.iter().all(|site| window.find(site).is_none()));
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn over_a_link_or_a_highlight_their_own_entries_stay() {
    let (_dir, mut window) = window();
    let link = on_screen(&window, EQUATION);
    let words = on_screen(&window, (100.0, 683.0));
    select_first_sentence(&mut window);
    window.secondary_click(link);
    assert!(window.find("Link preview: page 2").is_some(), "the card");
    window.press("Search Wikipedia");
    assert_eq!(window.opened_urls.len(), 1);
    assert!(
        window.app.state.view.back_to.is_none(),
        "the link is not followed"
    );

    window.key(Key::Num1, Modifiers::NONE);
    window.until("the highlight", |s| {
        s.doc.saving.is_none() && s.doc.marks.get(&0).is_some_and(|m| !m.is_empty())
    });
    select_first_sentence(&mut window);
    window.secondary_click(words);
    assert!(SITES.iter().all(|site| window.find(site).is_some()));
    window.press("Remove highlight");
    window.until("the removal", |s| {
        !s.doc.changing && rendered(s) && s.doc.marks[&0].is_empty()
    });
    assert_eq!(window.opened_urls.len(), 1);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_selection_onto_pages_never_shown_waits_for_their_words() {
    let (_dir, mut window) = window();
    let title = on_screen(&window, (100.0, 723.0));
    window.app.state.view.selection = Some(Selection {
        anchor: (0, 0),
        head: (4, 3),
    });
    // As in a long book: the thumbnails of this short one have read every page.
    window.app.state.doc.text.remove(&4);
    window.secondary_click(title);
    window.press("Search arXiv");
    window.until("the words", |s| {
        s.view.pending_text.is_none() && s.doc.text.contains_key(&4)
    });
    assert_eq!(window.opened_urls.len(), 1);
    let url = &window.opened_urls[0];
    assert!(
        url.contains("query=1.%20Introduction%20The%20energy"),
        "{url}"
    );
}

/// Pdfium marks a hyphen that ends a line in its own way, so this takes a real page.
#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn words_split_at_the_end_of_a_line_are_put_together() {
    let content = "BT /F1 24 Tf 28 TL 72 700 Td (the gravi-) Tj T* (tational Navier-) Tj T* \
                   (Stokes and COVID-) Tj T* (19 waves) Tj ET";
    // No table of offsets: Pdfium finds the objects by itself.
    let pdf = format!(
        "%PDF-1.4\n1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n\
         2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n\
         3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R \
         /Resources << /Font << /F1 << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> >> >> \
         >>\nendobj\n4 0 obj\n<< /Length {} >>\nstream\n{content}\nendstream\nendobj\n\
         trailer\n<< /Size 5 /Root 1 0 R >>\n%%EOF",
        content.len()
    );
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("hyphens.pdf");
    std::fs::write(&path, pdf).expect("write");
    let window = open_at(&path, None);
    let text = &window.app.state.doc.text;
    let all = Selection {
        anchor: (0, 0),
        head: (0, text[&0].len() - 1),
    };
    let words = crate::selection::selected_text(all, text);
    assert_eq!(
        crate::web_search::Site::Scholar.url(&words).as_deref(),
        Some(
            "https://scholar.google.com/scholar?q=\
             the%20gravitational%20Navier-Stokes%20and%20COVID-19%20waves"
        ),
        "{words:?}"
    );
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_selection_without_words_says_so_and_asks_for_nothing() {
    let (_dir, mut window) = window();
    // The space after "1.".
    window.app.state.view.selection = Some(Selection {
        anchor: (0, 2),
        head: (0, 2),
    });
    let space = on_screen(&window, (82.5, 723.0));
    window.secondary_click(space);
    let site = window.find("Search arXiv").expect("the entry");
    window.click(site);
    assert!(window.find("No words to search for").is_some());
    assert!(window.opened_urls.is_empty());
}
