//! App state and the eframe::App impl. Holds state; panes in `ui/` read it and paint.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Receiver;
use std::sync::Arc;

use engine::{
    DocHandle, EngineError, EngineHandle, Mark, MarkKind, OutlineNode, PageLink, RenderedPage,
    TextChar,
};

use crate::cache::{TileCache, TileKey};
use crate::history::History;
use crate::ink_state::InkState;
use crate::library::Library;
use crate::notes_state::NotesState;
use crate::search_state::SearchState;
use crate::selection::Selection;
use crate::ui::library::LibraryView;
use crate::ui::link_card::{LinkCard, LinkHover};
use crate::ui::note_boxes::Drag;
use crate::ui::note_editor::Editor;
use crate::ui::place_marks::PlaceMarks;
use crate::ui::quick_open::QuickOpen;
use crate::ui::selection_bar::PendingText;
use crate::web_search::Site;
use notes::{PaletteColor, Position};
use theme::PageMode;

mod document;
mod ink_saving;
mod tiles;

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
    /// Set with `jump_to_page` when a link or a lettered mark names a point on that page.
    pub jump_place: Option<(f32, f32)>,
    /// The lettered marks, and the key that waits for a letter.
    pub place_marks: PlaceMarks,
    /// Set by the page list each frame for the card that shows a link's target.
    pub link_hover: Option<LinkHover>,
    pub link_card: Option<LinkCard>,
    pub history: History,
    /// The page the last link jump left, shown in the floating "Back to page N" button.
    pub back_to: Option<u32>,
    /// Each rendered page's links, kept after its texture is evicted.
    pub links: HashMap<u32, Vec<PageLink>>,
    /// Each rendered page's characters, kept like `links`.
    // shortcut: never evicted and re-read with every render (about 24 bytes a character); move
    // to a request of its own if a long book makes that noticeable.
    pub text: HashMap<u32, Vec<TextChar>>,
    pub selection: Option<Selection>,
    /// Set while the pointer is dragging the selection's end: where the end aims, relative to
    /// the pointer.
    pub selecting: Option<eframe::egui::Vec2>,
    /// A copy or search waiting for the text of pages never rendered.
    pub pending_text: Option<PendingText>,
    /// The highlight colours, in key order.
    pub palette: Vec<PaletteColor>,
    /// The selection of a highlight being written.
    pub saving: Option<Selection>,
    /// Whether a change to what is on a page, or an area highlight, is being written.
    pub changing: bool,
    /// Each rendered page's highlights, comments and text boxes, kept like `links`.
    pub marks: HashMap<u32, Vec<Mark>>,
    /// The annotation that was under the last right-click, with its page.
    pub menu_mark: Option<(u32, Mark)>,
    /// The selection, if it was under the last right-click.
    pub menu_selection: Option<Selection>,
    /// Words to look up on a website, set by that menu and taken up in the same frame.
    pub web_request: Option<(Selection, Site)>,
    /// What the next click or drag on a page makes: a text box or an area highlight.
    pub tool: Option<MarkKind>,
    /// The brush in hand and the ink drawn so far.
    pub ink: InkState,
    /// An area highlight drawn out and waiting for its colour: its page and rectangle.
    pub area: Option<(u32, engine::Rect)>,
    /// Whether the pane of bookmarks and thumbnails shows.
    pub sidebar_open: bool,
    /// The open comment or text box editor.
    pub editor: Option<Editor>,
    /// The side notes and the panel they show in.
    pub notes: NotesState,
    /// The comment or text box being dragged.
    pub drag: Option<Drag>,
    /// Why the last change was not written, until dismissed.
    pub save_error: Option<String>,
    /// The page list's visible height as of the last frame.
    pub view_height: f32,
    /// The viewer pane's size last frame, to notice a resize.
    pub last_viewport: Option<eframe::egui::Vec2>,
    /// A scroll offset to apply on the next frame.
    pub scroll_to: Option<eframe::egui::Vec2>,
    /// The part of the window the brush card floats over this frame.
    pub brush_area: Option<eframe::egui::Rect>,
    pub library: Library,
    /// The open document's identity in the database.
    pub doc_key: Option<String>,
    /// The open file's old identity, while the reader is asked whether to bring its notes.
    pub bring: Option<String>,
    /// The page to show first in a newly opened document (not a jump: no history).
    pub restore_page: Option<u32>,
    /// The position last sent to be saved.
    saved: Option<Position>,
    pub quick_open: Option<QuickOpen>,
    pub library_view: Option<LibraryView>,
    /// A file being opened and the page to show it at, instead of where it was left.
    pub open_at: Option<(PathBuf, u32)>,
    /// Set from picking another file until it is on screen.
    pub opening: bool,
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

pub struct SkoliaApp {
    state: State,
    /// How the document and the notebook are laid out.
    panes: egui_dock::DockState<crate::ui::dock::Pane>,
}

impl SkoliaApp {
    pub fn new(engine: EngineHandle, library: Library) -> Self {
        library.request_palette();
        Self {
            panes: crate::ui::dock::closed(),
            state: State {
                engine,
                opened: None,
                library,
                doc_key: None,
                bring: None,
                restore_page: None,
                saved: None,
                quick_open: None,
                library_view: None,
                open_at: None,
                opening: false,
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
                jump_place: None,
                place_marks: PlaceMarks::default(),
                link_hover: None,
                link_card: None,
                history: History::default(),
                back_to: None,
                links: HashMap::new(),
                text: HashMap::new(),
                selection: None,
                selecting: None,
                pending_text: None,
                palette: crate::ui::palette::default_palette(),
                saving: None,
                changing: false,
                marks: HashMap::new(),
                menu_mark: None,
                menu_selection: None,
                web_request: None,
                tool: None,
                ink: InkState::new(),
                area: None,
                sidebar_open: true,
                editor: None,
                notes: NotesState::default(),
                drag: None,
                save_error: None,
                view_height: 0.0,
                last_viewport: None,
                scroll_to: None,
                brush_area: None,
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
        self.frame(ctx);
    }

    fn on_exit(&mut self) {
        // The worker writes it before the program ends.
        self.state.flush_ink();
        self.state.commit_note();
    }
}

impl SkoliaApp {
    /// One frame of the whole window; apart from `eframe` so that tests can drive it.
    fn frame(&mut self, ctx: &eframe::egui::Context) {
        self.state.poll_library();
        crate::ui::dock::keep_focus(ctx);
        // Before everything else that takes keys: an awaited letter is for the mark alone.
        crate::ui::place_marks::show(ctx, &mut self.state);
        crate::ui::quick_open::show(ctx, &mut self.state);
        crate::ui::library::show(ctx, &mut self.state);
        // Before the notebook and the pages, which both take the pen.
        let typing = ctx.wants_keyboard_input() || self.state.library_view.is_some();
        let menu_open = ctx.is_context_menu_open();
        let ink = &mut self.state.ink;
        ink.pen.window = ctx.viewport_id();
        ctx.input(|i| ink.sense(&i.events, typing, i.time, menu_open));
        // Before the comment popup and the pages, so a note being typed takes Esc and
        // Ctrl+Enter first.
        crate::ui::notes_panel::show(ctx, &mut self.state);
        crate::ui::note_editor::show(ctx, &mut self.state);
        crate::ui::bring_notes::show(ctx, &mut self.state);
        let doc = match self.state.opened.as_ref().map(|o| &o.doc) {
            Some(Ok((doc, ..))) => Some(*doc),
            _ => None,
        };
        eframe::egui::SidePanel::left("sidebar")
            .default_width(220.0)
            .width_range(130.0..=420.0)
            .show_animated(ctx, self.state.sidebar_open, |ui| {
                // Or the panel would shrink to whatever it holds, which now follows its width.
                ui.set_min_width(ui.available_width());
                // Scroll positions and open bookmarks are per document.
                ui.push_id(doc, |ui| {
                    crate::ui::sidebar::show(ui, ctx, &mut self.state);
                });
            });
        // Out here, as either pane may be the only one showing.
        crate::ui::brush_panel::keys(ctx, &mut self.state);
        self.state.brush_area = None;
        crate::ui::dock::show(ctx, &mut self.panes, &mut self.state);
        if let Some(area) = self.state.brush_area {
            crate::ui::brush_panel::show(ctx, &mut self.state, area);
        }
        // A drag let go of where its page no longer is, or in another window: nothing moves.
        if !ctx.input(|i| i.pointer.primary_down() && i.focused) {
            self.state.drag = None;
        }
        // Likewise a stroke, which is kept as far as it got.
        crate::ui::notebook_window::release(ctx, &mut self.state, false);
        crate::ui::notebook_window::show(ctx, &mut self.state);
        self.state.keep_ink(ctx);
        self.state.save_position();
    }
}

#[cfg(test)]
mod flow;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_survives_being_stored() {
        for zoom in [ZoomMode::FitWidth, ZoomMode::FitPage, ZoomMode::Custom(1.5)] {
            assert_eq!(ZoomMode::from_stored(zoom.to_stored()), zoom);
        }
        assert_eq!(ZoomMode::from_stored(f64::NAN), ZoomMode::FitWidth);
    }
}
