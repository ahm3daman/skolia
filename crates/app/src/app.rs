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

/// The document opened at startup (if any), and everything the viewer needs to scroll it.
pub struct State {
    pub engine: EngineHandle,
    pub opened: Option<OpenedFile>,
    pub cache: TileCache,
    pub pending: HashMap<TileKey, PendingRender>,
    /// Pages whose last render attempt failed outright (e.g. the engine thread is gone),
    /// so the viewer stops endlessly retrying them.
    pub failed: std::collections::HashSet<TileKey>,
}

pub struct OpenedFile {
    pub path: PathBuf,
    pub doc: Result<(DocHandle, Vec<(f32, f32)>), EngineError>,
}

impl State {
    /// Cancels and drops any pending render request for a tile no longer worth rendering:
    /// its page has scrolled out of the visible range, or the width it was requested at is
    /// stale (the viewport resized or the display's DPI changed).
    pub fn cancel_outside(&mut self, visible: std::ops::Range<u32>, current_width: u32) {
        self.pending.retain(|&(page, width), pending| {
            let keep = visible.contains(&page) && width == current_width;
            if !keep {
                pending
                    .cancel
                    .store(true, std::sync::atomic::Ordering::Relaxed);
            }
            keep
        });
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
