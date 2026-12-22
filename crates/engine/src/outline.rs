//! Walking a PDF's bookmark tree (`/Outlines`) into [`crate::OutlineNode`]s.

use std::collections::HashSet;

use pdfium_render::prelude::*;

use crate::OutlineNode;

/// Outline trees are shallow in practice (a handful of levels); this is just a backstop against
/// a pathologically deep one, same spirit as the `visited` cycle guard below.
const MAX_OUTLINE_DEPTH: u32 = 64;

pub(crate) fn build_outline(first: Option<PdfBookmark>) -> Vec<OutlineNode> {
    let mut visited = HashSet::new();
    build_outline_level(first, &mut visited, 0)
}

/// Walks one bookmark level (`first` plus its `next_sibling()` chain), recursing into each
/// node's children. `visited` is shared across the *whole* walk (not just one level), and
/// `depth` is capped, so a cyclic or pathologically deep bookmark graph (seen in some malformed
/// PDFs) can't recurse forever — `PdfBookmark` is just an opaque, cheaply-compared handle, so
/// checking it costs nothing a real reader wouldn't already pay for next_sibling()/first_child().
fn build_outline_level<'a>(
    first: Option<PdfBookmark<'a>>,
    visited: &mut HashSet<PdfBookmark<'a>>,
    depth: u32,
) -> Vec<OutlineNode> {
    if depth >= MAX_OUTLINE_DEPTH {
        return Vec::new();
    }
    let mut nodes = Vec::new();
    let mut next = first;
    while let Some(bookmark) = next {
        if !visited.insert(bookmark.clone()) {
            break;
        }
        let title = bookmark.title().unwrap_or_default();
        // A bookmark's target is either a direct /Dest, or (per FPDFBookmark_GetDest's own doc
        // comment) a /GoTo action's /D, checked first since a bookmark with an action has no
        // /Dest of its own.
        let action_page_index = bookmark.action().and_then(|action| {
            action
                .as_local_destination_action()
                .and_then(|a| a.destination().ok())
                .and_then(|dest| dest.page_index().ok())
        });
        let page_index = action_page_index
            .or_else(|| {
                bookmark
                    .destination()
                    .and_then(|dest| dest.page_index().ok())
            })
            .and_then(|idx| u32::try_from(idx).ok());
        let children = build_outline_level(bookmark.first_child(), visited, depth + 1);
        next = bookmark.next_sibling();
        nodes.push(OutlineNode {
            title,
            page_index,
            children,
        });
    }
    nodes
}

#[cfg(test)]
mod tests {
    use crate::test_support::{engine, write_fixture};

    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
    fn a_cyclic_bookmark_graph_does_not_hang_or_overflow() {
        let handle = engine();
        let file = write_fixture(&crate::test_support::cyclic_outline_pdf());
        // If build_outline's cycle guard didn't cover the whole walk (just one level's
        // siblings), this would recurse forever and the test would hang rather than fail.
        let (_doc, info) = handle.open(file.path().to_owned()).expect("should open");
        assert_eq!(info.outline.len(), 1);
        assert_eq!(info.outline[0].title, "Chapter A");
    }

    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
    fn a_document_with_no_bookmarks_reports_an_empty_outline() {
        let handle = engine();
        let file = write_fixture(&crate::test_support::minimal_pdf(2));
        let (_doc, info) = handle.open(file.path().to_owned()).expect("should open");
        assert!(info.outline.is_empty());
    }

    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
    fn outline_reports_titles_pages_and_nesting() {
        let handle = engine();
        let file = write_fixture(&crate::test_support::outline_pdf());
        let (_doc, info) = handle.open(file.path().to_owned()).expect("should open");

        assert_eq!(info.outline.len(), 2, "two top-level chapters");

        let chapter1 = &info.outline[0];
        assert_eq!(chapter1.title, "Chapter 1");
        assert_eq!(chapter1.page_index, Some(0));
        assert_eq!(chapter1.children.len(), 1);
        assert_eq!(chapter1.children[0].title, "Section 1.1");
        assert_eq!(chapter1.children[0].page_index, Some(1));
        assert!(chapter1.children[0].children.is_empty());

        let chapter2 = &info.outline[1];
        assert_eq!(chapter2.title, "Chapter 2");
        // Reached via a /GoTo action rather than a direct /Dest, same as a real reader resolves.
        assert_eq!(chapter2.page_index, Some(2));
        assert!(chapter2.children.is_empty());
    }
}
