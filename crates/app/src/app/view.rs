//! What belongs to one view of a document: where it is, what is selected in it and what the
//! pointer is doing there.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use eframe::egui::{self, Vec2};
use engine::{Mark, Rect};

use super::{PendingRender, ZoomMode};
use crate::cache::TileKey;
use crate::history::History;
use crate::notes_state::Place;
use crate::search_state::SearchState;
use crate::selection::Selection;
use crate::ui::link_card::{LinkCard, LinkHover};
use crate::ui::note_boxes::Drag;
use crate::ui::ruler::Ruler;
use crate::ui::selection_bar::PendingText;
use crate::web_search::Site;

/// One view of a document.
pub struct View {
    /// Its own, whatever document it shows; never used again.
    pub id: u64,
    pub zoom: ZoomMode,
    /// The scale the pages were last shown at.
    pub scale: f32,
    /// A zoom asked for by the toolbar over a split window, for the next time it is painted.
    pub zoom_request: Option<ZoomMode>,
    /// Where on screen it was last painted; `None` while a tab in front hides it.
    pub shown: Option<egui::Rect>,
    /// The pane it was last painted in, to notice being moved to another.
    pub pane: Option<egui::Id>,
    /// The page turns it was last laid out with, to notice one made in the other view.
    pub turned: Option<HashMap<u32, u8>>,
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
    /// Where the reading ruler is.
    pub ruler: Ruler,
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
    /// Set with `opening` when it was the other view that asked for their file to be read again.
    pub rereading: bool,
}

impl View {
    pub fn new() -> Self {
        static MADE: AtomicU64 = AtomicU64::new(0);
        Self {
            id: MADE.fetch_add(1, Ordering::Relaxed),
            zoom: ZoomMode::FitWidth,
            scale: 1.0,
            zoom_request: None,
            shown: None,
            pane: None,
            turned: None,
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
            ruler: Ruler::default(),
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
            rereading: false,
        }
    }

    /// Another view at the same place and zoom, with nothing else of this one.
    pub fn at_same_place(&self) -> Self {
        let mut view = Self::new();
        view.zoom = self.zoom;
        view.scale = self.scale;
        view.scroll_offset = self.scroll_offset;
        view.last_viewport = self.last_viewport;
        view.height = self.height;
        view.turned = self.turned.clone();
        view.current_page = self.current_page;
        view.restore_page = self.restore_page;
        view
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
