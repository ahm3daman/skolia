//! The worker's part in the notebook's pictures: rendering and cutting them, and the database.

use std::collections::HashSet;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use engine::{DocHandle, EngineHandle};
use notes::Store;

use crate::clips::{self, Clip, Picture};

/// Pixels a document point is rendered at, and the widest render asked for.
const SHARPNESS: f32 = 3.0;
const WIDEST: f32 = 4096.0;

/// A box on a page to be made into a picture.
pub struct Cut {
    pub doc: DocHandle,
    pub key: String,
    /// The page's size in points and the box on it, both as the reader sees them, turned by
    /// `turns` quarters.
    pub page_size: (f32, f32),
    pub shown: (f32, f32, f32, f32),
    pub turns: u8,
    /// Where it goes and where it is from; its `png` is filled in here.
    pub clip: Clip,
}

pub(super) fn cut(
    engine: &EngineHandle,
    store: Option<&Store>,
    cut: Cut,
    key: &str,
) -> Result<Picture, String> {
    let store = store.ok_or("Picture not kept: there is no database.")?;
    let width = (cut.page_size.0 * SHARPNESS).clamp(1.0, WIDEST) as u32;
    let page = engine
        .request_render_without(
            cut.doc,
            cut.clip.source_page,
            width,
            None,
            cut.turns,
            Arc::new(HashSet::new()),
            Arc::new(AtomicBool::new(false)),
        )
        .recv()
        .map_err(|_| "Picture not kept: the page was not drawn.".to_owned())?
        .map_err(|e| format!("Picture not kept: {e}"))?;
    let size = (page.width, page.height);
    let image = clips::crop(&page.rgba, size, cut.page_size, cut.shown)
        .ok_or("Picture not kept: nothing is inside the box.")?;
    let mut clip = cut.clip;
    clip.png = clips::encode(&image).map_err(|e| format!("Picture not kept: {e}"))?;
    store
        .keep_clip(key, &clip)
        .map_err(|e| format!("Picture not kept: {e}"))?;
    Ok(Picture::new(clip, image))
}

/// The document's pictures; one that cannot be read is left out.
pub(super) fn load(store: &Store, key: &str) -> Vec<Picture> {
    let clips = store.clips(key).unwrap_or_else(|e| {
        eprintln!("could not read the notebook's pictures: {e}");
        Vec::new()
    });
    let pictures = clips.into_iter().filter_map(|clip| {
        let image = clips::decode(&clip.png)?;
        Some(Picture::new(clip, image))
    });
    pictures.collect()
}
