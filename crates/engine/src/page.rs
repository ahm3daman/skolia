//! What the engine gives back about a document and its pages, as plain data.

use crate::Mark;

/// Basic facts about an opened document: page count and each page's size in PDF points
/// (1/72 inch), so the UI can lay out the scroll area before any page is rendered.
#[derive(Debug, Clone)]
pub struct DocInfo {
    pub page_count: u32,
    pub page_sizes: Vec<(f32, f32)>,
    pub outline: Vec<OutlineNode>,
    /// The title in the document's information, if it has one that is not blank.
    pub title: Option<String>,
}

/// One entry in a document's bookmark tree (the PDF's `/Outlines`).
#[derive(Debug, Clone)]
pub struct OutlineNode {
    pub title: String,
    /// The page it jumps to, if its destination resolved to one (some bookmarks only group
    /// their children and have no destination of their own).
    pub page_index: Option<u32>,
    pub children: Vec<OutlineNode>,
}

/// One rendered page, as straight-alpha RGBA8 pixels.
pub struct RenderedPage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// The page's clickable links to other places in the same document.
    pub links: Vec<PageLink>,
    /// The page's text, for selecting it.
    pub chars: Vec<TextChar>,
    /// The highlights, comments and text boxes already on the page, for working on them.
    pub marks: Vec<Mark>,
}

/// One character of a page and the box it covers, placed like [`SearchHit::rects`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextChar {
    pub ch: char,
    /// `None` for a character that takes no room, such as a line break Pdfium adds.
    pub rect: Option<(f32, f32, f32, f32)>,
}

/// An internal link: its clickable area, placed like [`SearchHit::rects`], and where it goes.
#[derive(Debug, Clone, PartialEq)]
pub struct PageLink {
    pub rect: (f32, f32, f32, f32),
    pub page_index: u32,
    /// The point on that page it names, in points from the bottom-left of the page as
    /// displayed; `None` if it only names the page.
    pub place: Option<(f32, f32)>,
}

/// One match's location: the page it's on, and the rect(s) it covers on the page as displayed
/// (points from its bottom-left, as `(left, bottom, right, top)`) — more than one rect when the
/// match spans a line break.
#[derive(Debug, Clone)]
pub struct SearchHit {
    pub page_index: u32,
    pub rects: Vec<(f32, f32, f32, f32)>,
}

/// One message from a streaming search (performance.md: results stream in, never all at once).
pub enum SearchUpdate {
    Hit(SearchHit),
    /// The search reached the end of the document (or was cancelled).
    Done,
}
