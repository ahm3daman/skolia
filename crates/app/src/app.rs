//! App state and the eframe::App impl. Holds state; panes in `ui/` read it and paint.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::Arc;

use engine::{
    DocHandle, EngineError, EngineHandle, OutlineNode, PageLink, RenderedPage, SearchHit,
    SearchUpdate,
};

use crate::cache::{TileCache, TileKey};
use crate::history::History;
use crate::library::{Library, Opened, Reply};
use crate::ui::quick_open::QuickOpen;
use notes::Position;
use theme::PageMode;

/// A render request in flight: its result arrives on `rx`, and setting `cancel` tells the
/// engine thread to drop the result (or skip the work) if the page scrolls out of view.
pub struct PendingRender {
    pub rx: Receiver<Result<RenderedPage, EngineError>>,
    pub cancel: Arc<AtomicBool>,
}

/// How the current page scale is chosen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ZoomMode {
    /// Scale so the reference page's width fills the viewport.
    FitWidth,
    /// Scale so the reference page's whole height (and no more than its width) fits the
    /// viewport.
    FitPage,
    /// A fixed scale: 1.0 is actual size (one PDF point per logical pixel).
    Custom(f32),
}

pub const ZOOM_STEP: f32 = 1.25;
pub const ZOOM_MIN: f32 = 0.1;
pub const ZOOM_MAX: f32 = 8.0;

impl ZoomMode {
    /// How the zoom is stored: a positive scale, 0 for fit width, -1 for fit page.
    fn to_stored(self) -> f64 {
        match self {
            ZoomMode::FitWidth => 0.0,
            ZoomMode::FitPage => -1.0,
            ZoomMode::Custom(scale) => f64::from(scale),
        }
    }

    fn from_stored(stored: f64) -> Self {
        if stored > 0.0 {
            ZoomMode::Custom((stored as f32).clamp(ZOOM_MIN, ZOOM_MAX))
        } else if stored < 0.0 {
            ZoomMode::FitPage
        } else {
            ZoomMode::FitWidth
        }
    }
}

/// The document opened at startup (if any), and everything the viewer needs to scroll it.
pub struct State {
    pub engine: EngineHandle,
    pub opened: Option<OpenedFile>,
    pub cache: TileCache,
    pub pending: HashMap<TileKey, PendingRender>,
    /// Pages whose last render attempt failed outright (e.g. the engine thread is gone),
    /// so the viewer stops endlessly retrying them.
    pub failed: std::collections::HashSet<TileKey>,
    /// The sidebar's own in-flight thumbnail renders and failures, kept separate from
    /// `pending`/`failed`: the viewer prunes those down to only its own currently-visible
    /// pages every frame, which would otherwise cancel a thumbnail the moment it was requested.
    pub thumb_pending: HashMap<TileKey, PendingRender>,
    pub thumb_failed: std::collections::HashSet<TileKey>,
    pub zoom: ZoomMode,
    /// The scroll area's offset as of the end of the last frame, so a zoom change can anchor
    /// the point under the cursor using where the view actually was.
    pub scroll_offset: eframe::egui::Vec2,
    pub search: SearchState,
    /// The first (partly) visible page as of the end of the last frame, so the outline pane
    /// can highlight the section that contains it.
    pub current_page: u32,
    /// Set by the outline tree or the thumbnail strip to scroll a given page to the top of the
    /// viewport on the next frame.
    pub jump_to_page: Option<u32>,
    /// Set with `jump_to_page` when the jump came from clicking a link in a page.
    pub jump_from_link: bool,
    pub history: History,
    /// The page the last link jump left, shown in the floating "Back to page N" button.
    pub back_to: Option<u32>,
    /// Each rendered page's links, kept after its texture is evicted.
    pub links: HashMap<u32, Vec<PageLink>>,
    /// The page list's visible height as of the last frame.
    pub view_height: f32,
    /// The viewer pane's size last frame, to notice a resize.
    pub last_viewport: Option<eframe::egui::Vec2>,
    /// A scroll offset to apply on the next frame.
    pub scroll_to: Option<eframe::egui::Vec2>,
    pub library: Library,
    /// The open document's identity in the database.
    pub doc_key: Option<String>,
    /// The page to show first in a newly opened document (not a jump: no history).
    pub restore_page: Option<u32>,
    /// The position last sent to be saved.
    saved: Option<Position>,
    pub quick_open: Option<QuickOpen>,
    /// Applies to every document.
    pub page_mode: PageMode,
    /// The open document's turned pages, in quarter turns clockwise.
    pub rotations: HashMap<u32, u8>,
    /// A page to turn further, set by the page's menu and applied on the next frame.
    pub rotate_request: Option<(u32, u8)>,
}

/// A successfully opened document: its handle, each page's size in PDF points, and its
/// bookmark tree (empty if it has none).
pub type DocContents = (DocHandle, Vec<(f32, f32)>, Vec<OutlineNode>);

pub struct OpenedFile {
    pub path: PathBuf,
    pub doc: Result<DocContents, EngineError>,
}

/// Ctrl+F find state: a document-wide text search, its hits streaming in off the UI thread.
pub struct SearchState {
    pub open: bool,
    pub query: String,
    pub hits: Vec<SearchHit>,
    pub current: Option<usize>,
    rx: Option<Receiver<SearchUpdate>>,
    cancel: Arc<AtomicBool>,
    /// Set for one frame after `current` changes, so the viewer scrolls it into view.
    pub jump_to_hit: bool,
    /// Set once a search jump is in the history, so the jumps made while the query is still
    /// being typed add no more. Cleared by next/previous and by closing the bar.
    pub jump_recorded: bool,
    pub request_focus: bool,
}

impl SearchState {
    pub(crate) fn new() -> Self {
        Self {
            open: false,
            query: String::new(),
            hits: Vec::new(),
            current: None,
            rx: None,
            cancel: Arc::new(AtomicBool::new(false)),
            jump_to_hit: false,
            jump_recorded: false,
            request_focus: false,
        }
    }

    /// Closes the find bar and cancels any search still in flight, so results that are no
    /// longer shown stop being streamed and computed. `hits`/`query` are left as they are, so
    /// reopening the bar shows the same results until the query changes again.
    pub fn close(&mut self) {
        self.open = false;
        self.jump_recorded = false;
        self.cancel
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }

    /// Cancels any search in flight and starts a new one for `query` (or just clears
    /// everything, if `query` is empty).
    pub fn start_search(&mut self, engine: &EngineHandle, doc: DocHandle, query: String) {
        self.cancel
            .store(true, std::sync::atomic::Ordering::Relaxed);
        self.hits.clear();
        self.current = None;
        if query.is_empty() {
            self.rx = None;
            return;
        }
        self.cancel = Arc::new(AtomicBool::new(false));
        self.rx = Some(engine.request_search(doc, query, self.cancel.clone()));
    }

    /// Drains whatever search results have arrived since the last frame.
    pub fn poll(&mut self) {
        let Some(rx) = &self.rx else { return };
        loop {
            match rx.try_recv() {
                Ok(SearchUpdate::Hit(hit)) => {
                    let is_first = self.hits.is_empty();
                    self.hits.push(hit);
                    if is_first {
                        self.current = Some(0);
                        self.jump_to_hit = true;
                    }
                }
                Ok(SearchUpdate::Done) => {
                    self.rx = None;
                    break;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.rx = None;
                    break;
                }
            }
        }
    }

    /// Still waiting on more results for the current query.
    pub fn is_searching(&self) -> bool {
        self.rx.is_some()
    }

    pub fn go_next(&mut self) {
        if self.hits.is_empty() {
            return;
        }
        self.current = Some((self.current.unwrap_or(0) + 1) % self.hits.len());
        self.jump_recorded = false;
        self.jump_to_hit = true;
    }

    pub fn go_previous(&mut self) {
        if self.hits.is_empty() {
            return;
        }
        let len = self.hits.len();
        self.current = Some((self.current.unwrap_or(0) + len - 1) % len);
        self.jump_recorded = false;
        self.jump_to_hit = true;
    }
}

impl State {
    /// The cache key for `page` at `render_width` in the current page mode.
    pub fn tile_key(&self, page: u32, render_width: u32) -> TileKey {
        (
            page,
            render_width,
            self.page_mode.inverted_levels().is_some(),
            self.turns(page),
        )
    }

    /// How far the reader has turned `page`, in quarter turns clockwise.
    pub fn turns(&self, page: u32) -> u8 {
        self.rotations.get(&page).copied().unwrap_or(0)
    }

    /// Applies and remembers a pending page rotation; returns whether there was one.
    pub fn apply_rotation(&mut self) -> bool {
        let Some((page, more)) = self.rotate_request.take() else {
            return false;
        };
        let turns = (self.turns(page) + more) % 4;
        if turns == 0 {
            self.rotations.remove(&page);
        } else {
            self.rotations.insert(page, turns);
        }
        if let Some(key) = &self.doc_key {
            self.library.save_rotation(key.clone(), page, turns);
        }
        true
    }

    /// Asks the engine for `key`'s tile, coloured for the current page mode.
    pub fn request_tile(&self, doc: DocHandle, key: TileKey) -> PendingRender {
        let invert = self
            .page_mode
            .inverted_levels()
            .map(|(background, foreground)| engine::Inversion {
                background,
                foreground,
            });
        let cancel = Arc::new(AtomicBool::new(false));
        let rx = self
            .engine
            .request_render(doc, key.0, key.1, invert, key.3, cancel.clone());
        PendingRender { rx, cancel }
    }

    /// `key`'s page as an image tinted for the current mode, if any version of it is cached.
    /// While the right one is still rendering, another width or darkness stands in, so zooming,
    /// resizing or switching mode never blanks the page or flashes it white.
    pub fn page_image(&mut self, key: TileKey) -> Option<eframe::egui::Image<'static>> {
        let found = self.cache.stand_in(key)?;
        let texture = self.cache.get(found)?;
        // A light tile standing in for a dark one is dimmed, to avoid a bright flash.
        let tint = if key.2 && !found.2 {
            PageMode::Dim.tint()
        } else {
            self.page_mode.tint()
        };
        let [r, g, b] = tint;
        Some(
            eframe::egui::Image::new(eframe::egui::load::SizedTexture::from_handle(texture))
                .tint(eframe::egui::Color32::from_rgb(r, g, b)),
        )
    }

    /// Replaces the document on screen, dropping everything that belonged to the old one.
    fn show_document(&mut self, opened: Opened) {
        if let Some(Ok((old, ..))) = self.opened.as_ref().map(|o| &o.doc) {
            self.engine.close(*old);
        }
        self.retain_tiles(|_| false);
        for (_, pending) in self.thumb_pending.drain() {
            pending
                .cancel
                .store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.thumb_failed.clear();
        self.cache = TileCache::new(crate::cache::DEFAULT_CAP_BYTES);
        self.search.close();
        self.search = SearchState::new();
        self.history = History::default();
        self.links.clear();
        self.back_to = None;
        self.jump_to_page = None;
        self.jump_from_link = false;
        self.scroll_to = None;
        self.scroll_offset = eframe::egui::Vec2::ZERO;
        self.view_height = 0.0;
        self.last_viewport = None;
        self.current_page = 0;
        self.zoom = opened
            .position
            .map_or(ZoomMode::FitWidth, |p| ZoomMode::from_stored(p.zoom));
        self.restore_page = Some(opened.position.map_or(0, |p| p.page));
        self.saved = None;
        self.rotations = opened.rotations.into_iter().collect();
        self.rotate_request = None;
        self.doc_key = opened.key;
        self.opened = Some(OpenedFile {
            path: opened.path,
            doc: opened.doc,
        });
    }

    fn poll_library(&mut self) {
        while let Some(reply) = self.library.poll() {
            match reply {
                Reply::Opened(opened) => self.show_document(*opened),
                Reply::Recent(files) => {
                    if let Some(palette) = &mut self.quick_open {
                        palette.files = Some(files);
                    }
                }
            }
        }
    }

    /// Sends the current page and zoom to be saved, if either has changed.
    fn save_position(&mut self) {
        let (Some(key), Some(opened)) = (&self.doc_key, &self.opened) else {
            return;
        };
        // Until the viewer has applied the restored page, `current_page` is not yet real.
        if opened.doc.is_err() || self.restore_page.is_some() {
            return;
        }
        let position = Position {
            page: self.current_page,
            zoom: self.zoom.to_stored(),
        };
        if self.saved != Some(position) {
            self.saved = Some(position);
            self.library
                .save(key.clone(), opened.path.clone(), position);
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
                pending
                    .cancel
                    .store(true, std::sync::atomic::Ordering::Relaxed);
            }
            keep
        });
        self.failed.retain(|&key| is_still_wanted(key));
    }
}

pub struct SkoliaApp {
    state: State,
}

impl SkoliaApp {
    pub fn new(engine: EngineHandle, library: Library) -> Self {
        Self {
            state: State {
                engine,
                opened: None,
                library,
                doc_key: None,
                restore_page: None,
                saved: None,
                quick_open: None,
                page_mode: PageMode::default(),
                rotations: HashMap::new(),
                rotate_request: None,
                cache: TileCache::new(crate::cache::DEFAULT_CAP_BYTES),
                pending: HashMap::new(),
                failed: std::collections::HashSet::new(),
                thumb_pending: HashMap::new(),
                thumb_failed: std::collections::HashSet::new(),
                zoom: ZoomMode::FitWidth,
                scroll_offset: eframe::egui::Vec2::ZERO,
                search: SearchState::new(),
                current_page: 0,
                jump_to_page: None,
                jump_from_link: false,
                history: History::default(),
                back_to: None,
                links: HashMap::new(),
                view_height: 0.0,
                last_viewport: None,
                scroll_to: None,
            },
        }
    }
}

impl eframe::App for SkoliaApp {
    fn raw_input_hook(&mut self, ctx: &eframe::egui::Context, input: &mut eframe::egui::RawInput) {
        let points_per_line = ctx.options(|o| o.line_scroll_speed);
        crate::touchpad::apply_directly(&mut input.events, points_per_line);
    }

    fn update(&mut self, ctx: &eframe::egui::Context, _frame: &mut eframe::Frame) {
        self.state.poll_library();
        crate::ui::quick_open::show(ctx, &mut self.state);
        let doc = match self.state.opened.as_ref().map(|o| &o.doc) {
            Some(Ok((doc, ..))) => Some(*doc),
            _ => None,
        };
        eframe::egui::SidePanel::left("sidebar")
            .default_width(220.0)
            .show(ctx, |ui| {
                // Scroll positions and open bookmarks are per document.
                ui.push_id(doc, |ui| {
                    crate::ui::sidebar::show(ui, ctx, &mut self.state);
                });
            });
        eframe::egui::CentralPanel::default().show(ctx, |ui| {
            crate::ui::viewer::show(ui, ctx, &mut self.state);
        });
        self.state.save_position();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn search_with_hits(count: usize) -> SearchState {
        let mut search = SearchState::new();
        for i in 0..count {
            search.hits.push(SearchHit {
                page_index: i as u32,
                rects: Vec::new(),
            });
        }
        search
    }

    #[test]
    fn zoom_survives_being_stored() {
        for zoom in [ZoomMode::FitWidth, ZoomMode::FitPage, ZoomMode::Custom(1.5)] {
            assert_eq!(ZoomMode::from_stored(zoom.to_stored()), zoom);
        }
        assert_eq!(ZoomMode::from_stored(f64::NAN), ZoomMode::FitWidth);
    }

    #[test]
    fn go_next_wraps_around_to_the_first_hit() {
        let mut search = search_with_hits(3);
        search.current = Some(2);
        search.go_next();
        assert_eq!(search.current, Some(0));
        assert!(search.jump_to_hit);
    }

    #[test]
    fn go_previous_wraps_around_to_the_last_hit() {
        let mut search = search_with_hits(3);
        search.current = Some(0);
        search.go_previous();
        assert_eq!(search.current, Some(2));
    }

    #[test]
    fn go_next_on_no_hits_does_nothing() {
        let mut search = SearchState::new();
        search.go_next();
        assert_eq!(search.current, None);
        assert!(!search.jump_to_hit);
    }
}
