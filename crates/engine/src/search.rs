//! Streaming text search over an open document.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;

use pdfium_render::prelude::*;

use crate::{geometry, DocHandle, SearchHit, SearchUpdate};

/// Searches every page of `doc` for `query`, sending each hit as it's found and then `Done`.
/// Stops early if `cancel` is set or the receiving end has gone away.
///
/// shortcut: runs to completion (or cancellation) on the engine thread before the next queued
/// request (e.g. a render for the page the first hit just jumped to) is served, so a search on
/// a very large document can delay rendering until it finishes; the UI thread itself never
/// blocks. Upgrade by having the engine thread poll for waiting render requests between pages,
/// if a document large enough to make this noticeable shows up.
pub(crate) fn search_document(
    documents: &HashMap<DocHandle, PdfDocument>,
    doc: DocHandle,
    query: &str,
    cancel: &AtomicBool,
    reply: &Sender<SearchUpdate>,
) {
    let Some(document) = documents.get(&doc) else {
        let _ = reply.send(SearchUpdate::Done);
        return;
    };
    if query.is_empty() {
        let _ = reply.send(SearchUpdate::Done);
        return;
    }

    let options = PdfSearchOptions::new();
    for (page_index, page) in document.pages().iter().enumerate() {
        // No `Done` is sent on a cancelled return: dropping `reply` closes the channel, and
        // `SearchState::poll`'s `Disconnected` arm treats that the same as a cancel-ack.
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        let Ok(text) = page.text() else { continue };
        let Ok(search) = text.search(query, &options) else {
            continue;
        };
        for segments in search.iter(PdfSearchDirection::SearchForward) {
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            let rects = segments
                .iter()
                .filter_map(|segment| geometry::shown_rect(&page, segment.bounds()))
                .collect();
            let hit = SearchHit {
                page_index: page_index as u32,
                rects,
            };
            if reply.send(SearchUpdate::Hit(hit)).is_err() {
                return;
            }
        }
    }
    let _ = reply.send(SearchUpdate::Done);
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;
    use std::time::Duration;

    use crate::test_support::{engine, text_pdf, text_pdf_rotated, try_engine, write_fixture};
    use crate::{DocHandle, SearchUpdate};

    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
    fn search_finds_text_and_reports_its_page_and_rect() {
        let handle = engine();
        let file = write_fixture(&text_pdf());
        let (doc, _info) = handle.open(file.path().to_owned()).expect("should open");

        let cancel = Arc::new(AtomicBool::new(false));
        let rx = handle.request_search(doc, "world".to_string(), cancel);

        let mut hits = Vec::new();
        while let SearchUpdate::Hit(hit) = rx
            .recv_timeout(Duration::from_secs(60))
            .expect("should receive a search update")
        {
            hits.push(hit);
        }

        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].page_index, 0);
        assert_eq!(hits[0].rects.len(), 1);
        let (left, bottom, right, top) = hits[0].rects[0];
        assert!(right > left, "match should have positive width");
        assert!(top > bottom, "match should have positive height");
        // The content stream places the baseline at y=700 with `BT /F1 24 Tf 72 700 Td`, and
        // "world" starts only after "hello " (about 57pt at 24pt Helvetica), so a correct rect
        // sits close to that baseline and well clear of the left margin.
        assert!(
            (680.0..=715.0).contains(&bottom),
            "bottom {bottom} should be near the y=700 baseline"
        );
        assert!(
            left > 72.0 + 40.0,
            "left {left} should start after \"hello \", not at the line's own left margin"
        );
    }

    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
    fn search_hit_rect_on_a_rotated_page_is_where_the_text_is_displayed() {
        let handle = engine();
        let unrotated = write_fixture(&text_pdf_rotated(0));
        let rotated = write_fixture(&text_pdf_rotated(90));

        let (doc_a, _) = handle
            .open(unrotated.path().to_owned())
            .expect("should open");
        let (doc_b, _) = handle.open(rotated.path().to_owned()).expect("should open");

        let find = |doc: DocHandle| {
            let cancel = Arc::new(AtomicBool::new(false));
            let rx = handle.request_search(doc, "world".to_string(), cancel);
            let mut hits = Vec::new();
            while let SearchUpdate::Hit(hit) = rx
                .recv_timeout(Duration::from_secs(60))
                .expect("should receive a search update")
            {
                hits.push(hit);
            }
            hits
        };

        let unrotated_hits = find(doc_a);
        let rotated_hits = find(doc_b);

        assert_eq!(unrotated_hits.len(), 1);
        assert_eq!(rotated_hits.len(), 1);
        // /Rotate 90 turns the 612x792 page clockwise, so what ran along the top of the page
        // now runs down its right side.
        let (l, bottom, r, top) = unrotated_hits[0].rects[0];
        let expected = [bottom, 612.0 - r, top, 612.0 - l];
        let (l, bottom, r, top) = rotated_hits[0].rects[0];
        for (got, want) in [l, bottom, r, top].into_iter().zip(expected) {
            assert!((got - want).abs() < 0.3, "{got} vs {want}");
        }
    }

    #[test]
    fn search_on_an_unknown_document_sends_done_immediately() {
        let Some(handle) = try_engine() else { return };
        let cancel = Arc::new(AtomicBool::new(false));
        let rx = handle.request_search(999, "anything".to_string(), cancel); // never opened
        let update = rx
            .recv_timeout(Duration::from_secs(60))
            .expect("should reply");
        assert!(matches!(update, SearchUpdate::Done));
    }
}
