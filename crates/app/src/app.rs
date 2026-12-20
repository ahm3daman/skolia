//! App state and the eframe::App impl. Holds state; panes in `ui/` read it and paint.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Receiver;
use std::sync::Arc;

use engine::{DocHandle, EngineError, EngineHandle, RenderedPage};

use crate::cache::{TileCache, TileKey};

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

/// The document opened at startup (if any), and everything the viewer needs to scroll it.
pub struct State {
    pub engine: EngineHandle,
    pub opened: Option<OpenedFile>,
    pub cache: TileCache,
    pub pending: HashMap<TileKey, PendingRender>,
    /// Pages whose last render attempt failed outright (e.g. the engine thread is gone),
    /// so the viewer stops endlessly retrying them.
    pub failed: std::collections::HashSet<TileKey>,
    pub zoom: ZoomMode,
    /// The scroll area's offset as of the end of the last frame, so a zoom change can anchor
    /// the point under the cursor using where the view actually was.
    pub scroll_offset: eframe::egui::Vec2,
}

pub struct OpenedFile {
    pub path: PathBuf,
    pub doc: Result<(DocHandle, Vec<(f32, f32)>), EngineError>,
}

impl State {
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
    pub fn new(engine: EngineHandle, opened: Option<OpenedFile>) -> Self {
        Self {
            state: State {
                engine,
                opened,
                cache: TileCache::new(crate::cache::DEFAULT_CAP_BYTES),
                pending: HashMap::new(),
                failed: std::collections::HashSet::new(),
                zoom: ZoomMode::FitWidth,
                scroll_offset: eframe::egui::Vec2::ZERO,
            },
        }
    }
}

impl eframe::App for SkoliaApp {
    fn update(&mut self, ctx: &eframe::egui::Context, _frame: &mut eframe::Frame) {
        eframe::egui::CentralPanel::default().show(ctx, |ui| {
            crate::ui::viewer::show(ui, ctx, &mut self.state);
        });
    }
}
