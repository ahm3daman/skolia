//! Page tiles: their cache key, the render requests for them, and the reader's page turns,
//! which are part of the key.

use std::collections::HashSet;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use eframe::egui::{load::SizedTexture, Color32};
use engine::{DocHandle, RenderedPage};
use theme::PageMode;

use super::{PendingRender, State};
use crate::cache::TileKey;

impl State {
    /// The cache key for `page` at `render_width` in the current page mode.
    pub fn tile_key(&self, page: u32, render_width: u32) -> TileKey {
        (
            page,
            render_width,
            self.page_mode.inverted_levels().is_some(),
            self.turns(page),
            // None is ever drawn without a document.
            self.doc.handle().unwrap_or_default(),
        )
    }

    /// How far the reader has turned `page`, in quarter turns clockwise.
    pub fn turns(&self, page: u32) -> u8 {
        self.doc.rotations.get(&page).copied().unwrap_or(0)
    }

    /// Applies and remembers a pending page rotation.
    pub fn apply_rotation(&mut self) {
        let Some((page, more)) = self.view.rotate_request.take() else {
            return;
        };
        let turns = (self.turns(page) + more) % 4;
        if turns == 0 {
            self.doc.rotations.remove(&page);
        } else {
            self.doc.rotations.insert(page, turns);
        }
        if let Some(doc) = self.doc.kept() {
            self.library.save_rotation(doc, page, turns);
        }
    }

    /// Keeps a finished render: its picture, and what the page holds. The pages and the
    /// thumbnails share the cache, so either one's render has to bring all of it.
    pub fn take_render(&mut self, ctx: &eframe::egui::Context, key: TileKey, page: RenderedPage) {
        let image = eframe::egui::ColorImage::from_rgba_unmultiplied(
            [page.width as usize, page.height as usize],
            &page.rgba,
        );
        self.cache.insert(ctx, key, image);
        self.doc.links.insert(key.0, page.links);
        self.doc.marks.insert(key.0, page.marks);
        self.doc.text.insert(key.0, page.chars);
        self.doc.lines.remove(&key.0);
    }

    /// Asks the engine for `key`'s tile, coloured for the current page mode, without the pen
    /// strokes named in `hide`.
    pub fn request_tile(
        &self,
        doc: DocHandle,
        key: TileKey,
        hide: Arc<HashSet<String>>,
    ) -> PendingRender {
        let invert = self
            .page_mode
            .inverted_levels()
            .map(|(background, foreground)| engine::Inversion {
                background,
                foreground,
            });
        let cancel = Arc::new(AtomicBool::new(false));
        let rx = self.engine.request_render_without(
            doc,
            key.0,
            key.1,
            invert,
            key.3,
            hide,
            cancel.clone(),
        );
        PendingRender { rx, cancel }
    }

    /// `key`'s page as an image tinted for the current mode, if any version of it is cached.
    /// While the right one is still rendering, another width or darkness stands in, so zooming,
    /// resizing or switching mode never blanks the page or flashes it white.
    pub fn page_image(&mut self, key: TileKey) -> Option<eframe::egui::Image<'static>> {
        let (texture, tint) = self.page_texture(key)?;
        Some(eframe::egui::Image::new(texture).tint(tint))
    }

    /// The texture and tint of [`page_image`](Self::page_image).
    pub fn page_texture(&mut self, key: TileKey) -> Option<(SizedTexture, Color32)> {
        let found = self.cache.stand_in(key)?;
        let texture = SizedTexture::from_handle(self.cache.get(found)?);
        // A light tile standing in for a dark one is dimmed, to avoid a bright flash.
        let tint = if key.2 && !found.2 {
            PageMode::Dim.tint()
        } else {
            self.page_mode.tint()
        };
        let [r, g, b] = tint;
        Some((texture, Color32::from_rgb(r, g, b)))
    }
}
