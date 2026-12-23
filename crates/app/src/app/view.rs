//! What belongs to one view of a document: where it is, what is selected in it and what the
//! pointer is doing there.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::Ordering;

use eframe::egui::Vec2;
use engine::{Mark, Rect};

use super::{PendingRender, ZoomMode};
use crate::cache::TileKey;
use crate::history::History;
use crate::notes_state::Place;
use crate::search_state::SearchState;
use crate::selection::Selection;
use crate::ui::link_card::{LinkCard, LinkHover};
use crate::ui::note_boxes::Drag;
use crate::ui::selection_bar::PendingText;
use crate::web_search::Site;

/// One view of a document.
pub struct View {
    pub zoom: ZoomMode,
    /// The scroll area's offset as of the end of the last frame, so a zoom change can anchor
    /// the point under the cursor using where the view actually was.
    pub scroll_offset: Vec2,
    /// A scroll offset to apply on the next frame.
    pub scroll_to: Option<Vec2>,
    /// The page list's visible height as of the last frame.
    pub height: f32,
    /// The viewer pane's size last frame, to notice a resize.
    pub last_viewport: Option<Vec2>,
    /// The first (partly) visible page as of the end of the last frame, so the outline pane
    /// can highlight the section that contains it.
    pub current_page: u32,
    /// The page to show first in a newly opened document (not a jump: no history).
    pub restore_page: Option<u32>,
    /// Set by the outline tree or the thumbnail strip to scroll a given page to the top of the
    /// viewport on the next frame.
    pub jump_to_page: Option<u32>,
    /// Set with `jump_to_page` when the jump came from clicking a link in a page.
    pub jump_from_link: bool,
    /// Set with `jump_to_page` when a link or a lettered mark names a point on that page.
    pub jump_place: Option<(f32, f32)>,
    /// Set by a click on a side note, to scroll there on the next frame.
    pub jump_to_note: Option<Place>,
    pub history: History,
    /// The page the last link jump left, shown in the floating "Back to page N" button.
    pub back_to: Option<u32>,
    pub search: SearchState,
    pub pending: HashMap<TileKey, PendingRender>,
    /// Pages whose last render attempt failed outright (e.g. the engine thread is gone),
    /// so the viewer stops endlessly retrying them.
    pub failed: HashSet<TileKey>,
    /// Set by the page list each frame for the card that shows a link's target.
    pub link_hover: Option<LinkHover>,
    pub link_card: Option<LinkCard>,
    pub selection: Option<Selection>,
    /// Set while the pointer is dragging the selection's end: where the end aims, relative to
    /// the pointer.
    pub selecting: Option<Vec2>,
    /// A copy or search waiting for the text of pages never rendered.
    pub pending_text: Option<PendingText>,
    /// The annotation that was under the last right-click, with its page.
    pub menu_mark: Option<(u32, Mark)>,
    /// The selection, if it was under the last right-click.
    pub menu_selection: Option<Selection>,
    /// Words to look up on a website, set by that menu and taken up in the same frame.
    pub web_request: Option<(Selection, Site)>,
    /// A page to turn further, set by the page's menu and applied on the next frame.
    pub rotate_request: Option<(u32, u8)>,
    /// An area highlight drawn out and waiting for its colour: its page and rectangle.
    pub area: Option<(u32, Rect)>,
    /// The comment or text box being dragged.
    pub drag: Option<Drag>,
    /// A file being opened and the page to show it at, instead of where it was left.
    pub open_at: Option<(PathBuf, u32)>,
    /// Set from picking another file until it is on screen.
    pub opening: bool,
}

impl View {
    pub fn new() -> Self {
        Self {
            zoom: ZoomMode::FitWidth,
            scroll_offset: Vec2::ZERO,
            scroll_to: None,
            height: 0.0,
            last_viewport: None,
            current_page: 0,
            restore_page: None,
            jump_to_page: None,
            jump_from_link: false,
            jump_place: None,
            jump_to_note: None,
            history: History::default(),
            back_to: None,
            search: SearchState::new(),
            pending: HashMap::new(),
            failed: HashSet::new(),
            link_hover: None,
            link_card: None,
            selection: None,
            selecting: None,
            pending_text: None,
            menu_mark: None,
            menu_selection: None,
            web_request: None,
            rotate_request: None,
            area: None,
            drag: None,
            open_at: None,
            opening: false,
        }
    }

    /// Cancels and drops any pending render request for a tile no longer worth rendering, and
    /// forgets any recorded failure for it, as judged by `is_still_wanted`: its page may have
    /// scrolled out of the visible range, or the width it was requested at may be stale (the
    /// viewport resized, the zoom changed, or the display's DPI changed).
    pub fn retain_tiles(&mut self, is_still_wanted: impl Fn(TileKey) -> bool) {
        self.pending.retain(|&key, pending| {
            let keep = is_still_wanted(key);
            if !keep {
                pending.cancel.store(true, Ordering::Relaxed);
            }
            keep
        });
        self.failed.retain(|&key| is_still_wanted(key));
    }
}

impl Drop for View {
    fn drop(&mut self) {
        self.retain_tiles(|_| false);
        self.search.close();
    }
}
