//! App state and the eframe::App impl. Holds state; panes in `ui/` read it and paint. What
//! belongs to one view is in [`View`], what belongs to the file in [`Document`], and the rest,
//! which is the whole app's, in [`State`] itself.

use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Receiver;
use std::sync::Arc;

use engine::{EngineError, EngineHandle, MarkKind, RenderedPage};

use crate::cache::TileCache;
use crate::equation::Equations;
use crate::ink_state::InkState;
use crate::library::Library;
use crate::notes_state::NotesPanel;
use crate::ui::library::LibraryView;
use crate::ui::place_marks::PlaceKeys;
use crate::ui::quick_open::QuickOpen;
use notes::PaletteColor;
use theme::PageMode;

mod document;
mod ink_saving;
mod sides;
mod tiles;
mod view;

pub use document::{DocContents, Document};
pub use sides::{Other, SideAsk};
pub use view::View;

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

/// Everything the panes read and change.
pub struct State {
    pub engine: EngineHandle,
    pub library: Library,
    /// The document on screen; of two, the one of the side in use.
    pub doc: Document,
    /// The view of it.
    pub view: View,
    /// The other side while the window is split.
    pub other: Option<Other>,
    /// Whether `doc` and `view` are just now the side not in use, taken in hand by
    /// [`State::with_other`]: keys and the pen are not for it.
    pub away: bool,
    pub side_ask: Option<SideAsk>,
    /// The pages of every document, under one cap.
    pub cache: TileCache,
    /// Applies to every document.
    pub page_mode: PageMode,
    /// The highlight colours, in key order.
    pub palette: Vec<PaletteColor>,
    /// What the next click or drag on a page makes: a text box or an area highlight.
    pub tool: Option<MarkKind>,
    /// The brush in hand, the pen and the stroke being drawn.
    pub ink: InkState,
    /// The key that waits for a mark's letter.
    pub place_keys: PlaceKeys,
    /// The panel of notes and the notebook.
    pub panel: NotesPanel,
    /// The equation being read to LaTeX.
    pub equations: Equations,
    /// Whether the pane of bookmarks and thumbnails shows.
    pub sidebar_open: bool,
    /// Whether the reading ruler shows, in the view in use.
    pub ruler: bool,
    pub quick_open: Option<QuickOpen>,
    pub library_view: Option<LibraryView>,
    /// Why the last change was not written, until dismissed.
    pub save_error: Option<String>,
    /// The part of the window the brush card floats over this frame.
    pub brush_area: Option<eframe::egui::Rect>,
}

pub struct SkoliaApp {
    state: State,
    /// How the document and the notebook are laid out.
    panes: egui_dock::DockState<crate::ui::dock::Pane>,
    /// Every texture there was when the frame began, held until the next one begins.
    held: Vec<eframe::egui::TextureId>,
}

impl SkoliaApp {
    pub fn new(engine: EngineHandle, library: Library) -> Self {
        library.request_palette();
        let view = View::new();
        Self {
            panes: crate::ui::dock::only(view.id),
            held: Vec::new(),
            state: State {
                engine,
                library,
                doc: Document::default(),
                view,
                other: None,
                away: false,
                side_ask: None,
                cache: TileCache::new(crate::cache::DEFAULT_CAP_BYTES),
                page_mode: PageMode::default(),
                palette: crate::ui::palette::default_palette(),
                tool: None,
                ink: InkState::new(),
                place_keys: PlaceKeys::default(),
                panel: NotesPanel::default(),
                equations: Equations::default(),
                sidebar_open: true,
                ruler: false,
                quick_open: None,
                library_view: None,
                save_error: None,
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
        self.state.each_document(|state| {
            state.flush_ink();
            state.commit_note();
            crate::searchable::leave(state);
        });
    }
}

impl SkoliaApp {
    /// Lets no texture go in a frame that may already have painted it: a card dismissed, a page
    /// drawn anew. The graphics card forgets textures before it draws the frame, not after, and
    /// painting one that is gone stops the program. One made in the frame itself is not held.
    fn hold_textures(&mut self, ctx: &eframe::egui::Context) {
        let textures = ctx.tex_manager();
        let mut textures = textures.write();
        for id in self.held.drain(..) {
            textures.free(id);
        }
        self.held.extend(textures.allocated().map(|(&id, _)| id));
        for &id in &self.held {
            textures.retain(id);
        }
    }

    /// One frame of the whole window; apart from `eframe` so that tests can drive it.
    fn frame(&mut self, ctx: &eframe::egui::Context) {
        self.hold_textures(ctx);
        self.state.poll_library();
        self.state.each_document(crate::searchable::poll);
        crate::ui::dock::keep_focus(ctx);
        // Before everything else that takes keys: an awaited letter is for the mark alone.
        crate::ui::place_marks::show(ctx, &mut self.state);
        crate::ui::quick_open::show(ctx, &mut self.state);
        crate::ui::equation_card::take_key(ctx, &mut self.state);
        crate::ui::library::show(ctx, &mut self.state);
        // Before the notebook and the pages, which both take the pen.
        let typing = ctx.wants_keyboard_input() || self.state.library_view.is_some();
        self.state.sense_pen(ctx, typing);
        // From here on this frame's keys and pointer are for the side in use.
        crate::ui::dock::choose_side(ctx, &mut self.panes, &mut self.state);
        // Before the comment popup and the pages, so a note being typed takes Esc and
        // Ctrl+Enter first.
        crate::ui::notes_panel::show(ctx, &mut self.state);
        crate::ui::note_editor::show(ctx, &mut self.state);
        crate::ui::bring_notes::show(ctx, &mut self.state);
        let doc = self.state.doc.handle();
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
            self.state.view.drag = None;
        }
        // Likewise a stroke, which is kept as far as it got.
        crate::ui::notebook_window::release(ctx, &mut self.state, false);
        crate::ui::notebook_window::show(ctx, &mut self.state);
        crate::ui::equation_card::show(ctx, &mut self.state);
        // Two views of one document keep the place of the one in use.
        self.state.each_document(|state| {
            state.keep_ink(ctx);
            state.save_position();
        });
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
