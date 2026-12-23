//! LRU cache of rendered page textures, capped by estimated GPU memory.
//! performance.md: tile cache capped (default 512 MB), LRU eviction.

use std::collections::{HashMap, HashSet, VecDeque};

use eframe::egui::{self, TextureHandle};
use engine::DocHandle;

/// Default cap from `performance.md`.
pub const DEFAULT_CAP_BYTES: usize = 512 * 1024 * 1024;

/// A cached tile's key: page index, the device-pixel width it was rendered at (so a window
/// resize or a DPI change invalidates the old tile instead of stretching it), whether it was
/// rendered dark, the reader's quarter turns, and the document it is a page of.
pub type TileKey = (u32, u32, bool, u8, DocHandle);

/// One page's cached texture plus the memory it counts for against the cap.
struct Entry {
    texture: TextureHandle,
    bytes: usize,
}

/// Caches decoded page textures by [`TileKey`], evicting the least-recently-used entry once
/// `cap_bytes` is exceeded.
pub struct TileCache {
    cap_bytes: usize,
    used_bytes: usize,
    entries: HashMap<TileKey, Entry>,
    recency: VecDeque<TileKey>, // least-recently-used at the front
    /// Tiles of a page the file has since changed: shown until their new render arrives.
    stale: HashSet<TileKey>,
}

impl TileCache {
    pub fn new(cap_bytes: usize) -> Self {
        Self {
            cap_bytes,
            used_bytes: 0,
            entries: HashMap::new(),
            recency: VecDeque::new(),
            stale: HashSet::new(),
        }
    }

    /// Whether `key` needs no render: it is cached and its page has not changed since.
    pub fn is_fresh(&self, key: TileKey) -> bool {
        self.entries.contains_key(&key) && !self.stale.contains(&key)
    }

    /// Marks every cached tile of `doc`'s `page` as out of date.
    pub fn mark_stale(&mut self, doc: DocHandle, page: u32) {
        let old = self.entries.keys();
        let old = old.filter(|key| key.0 == page && key.4 == doc);
        self.stale.extend(old.copied());
    }

    /// Drops every tile of `doc`, which is closed.
    pub fn forget(&mut self, doc: DocHandle) {
        self.recency.retain(|key| key.4 != doc);
        self.stale.retain(|key| key.4 != doc);
        let used = &mut self.used_bytes;
        self.entries.retain(|key, entry| {
            let keep = key.4 != doc;
            if !keep {
                *used = used.saturating_sub(entry.bytes);
            }
            keep
        });
    }

    /// The texture for `key`, if cached. Marks it most-recently-used.
    pub fn get(&mut self, key: TileKey) -> Option<&TextureHandle> {
        if self.entries.contains_key(&key) {
            self.touch(key);
        }
        self.entries.get(&key).map(|e| &e.texture)
    }

    /// The best cached tile to stretch into `key`'s place while it renders: the same page and
    /// turn, in the same darkness if possible, at the closest width.
    pub fn stand_in(&self, (page, width, dark, turns, doc): TileKey) -> Option<TileKey> {
        self.entries
            .keys()
            .filter(|k| k.0 == page && k.3 == turns && k.4 == doc)
            .min_by_key(|k| (k.2 != dark, k.1.abs_diff(width), k.1))
            .copied()
    }

    /// Uploads `image` as the texture for `key`, evicting older entries if needed.
    pub fn insert(&mut self, ctx: &egui::Context, key: TileKey, image: egui::ColorImage) {
        let bytes = image.width() * image.height() * 4;
        let options = egui::TextureOptions::LINEAR;
        if let Some(entry) = self.entries.get_mut(&key) {
            // Not a new texture: the other view of the document may have painted this one
            // already in this frame, and it must not go before the frame is drawn.
            entry.texture.set(image, options);
            self.used_bytes = self.used_bytes.saturating_sub(entry.bytes);
            entry.bytes = bytes;
        } else {
            let name = format!("page-{}-{}-{}-{}", key.0, key.1, key.2, key.3);
            let texture = ctx.load_texture(name, image, options);
            self.entries.insert(key, Entry { texture, bytes });
        }
        self.used_bytes += bytes;
        self.stale.remove(&key);
        self.touch(key);
        self.evict_over_cap();
    }

    #[cfg(test)]
    pub fn contains(&self, key: TileKey) -> bool {
        self.entries.contains_key(&key)
    }

    fn touch(&mut self, key: TileKey) {
        self.recency.retain(|&k| k != key);
        self.recency.push_back(key);
    }

    fn evict_over_cap(&mut self) {
        while self.used_bytes > self.cap_bytes {
            let Some(oldest) = self.recency.pop_front() else {
                break;
            };
            if let Some(entry) = self.entries.remove(&oldest) {
                self.used_bytes = self.used_bytes.saturating_sub(entry.bytes);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(size: usize) -> egui::ColorImage {
        egui::ColorImage::new([size, size], egui::Color32::BLACK)
    }

    #[test]
    fn a_stand_in_is_the_same_page_at_the_closest_width() {
        let ctx = egui::Context::default();
        let mut cache = TileCache::new(DEFAULT_CAP_BYTES);
        assert_eq!(cache.stand_in((0, 500, false, 0, 7)), None);
        for key in [
            (0, 150, false, 0, 7),
            (0, 400, false, 0, 7),
            (0, 500, true, 0, 7),
            (0, 500, false, 1, 7),
            (1, 500, false, 0, 7),
            // Another document's.
            (0, 500, false, 0, 8),
        ] {
            cache.insert(&ctx, key, image(1));
        }
        let stand_in = |page, dark| cache.stand_in((page, 500, dark, 0, 7));
        assert_eq!(stand_in(0, false), Some((0, 400, false, 0, 7)));
        assert_eq!(stand_in(0, true), Some((0, 500, true, 0, 7)));
        assert_eq!(stand_in(2, false), None);
    }

    #[test]
    fn two_documents_share_the_cap_and_closing_one_frees_only_its_own() {
        let ctx = egui::Context::default();
        // Each 10x10 image is 400 bytes; the cap fits two.
        let mut cache = TileCache::new(800);
        let (first, second) = ((0, 400, false, 0, 7), (0, 400, false, 0, 8));
        cache.insert(&ctx, first, image(10));
        cache.insert(&ctx, second, image(10));
        cache.mark_stale(8, 0);
        assert!(cache.is_fresh(first) && !cache.is_fresh(second));
        cache.insert(&ctx, (1, 400, false, 0, 8), image(10));
        assert!(!cache.contains(first) && cache.contains(second));
        assert_eq!(cache.used_bytes, 800);

        cache.insert(&ctx, first, image(10));
        cache.forget(8);
        assert!(cache.contains(first) && !cache.contains(second));
        assert_eq!((cache.used_bytes, cache.recency.len()), (400, 1));
    }

    #[test]
    fn a_changed_page_keeps_its_picture_until_rendered_again() {
        let ctx = egui::Context::default();
        let mut cache = TileCache::new(DEFAULT_CAP_BYTES);
        let (changed, other) = ((0, 400, false, 0, 7), (1, 400, false, 0, 7));
        cache.insert(&ctx, changed, image(1));
        cache.insert(&ctx, other, image(1));
        cache.mark_stale(7, 0);
        assert!(!cache.is_fresh(changed) && cache.is_fresh(other));
        assert!(cache.get(changed).is_some());
        cache.insert(&ctx, changed, image(1));
        assert!(cache.is_fresh(changed));
    }

    #[test]
    fn evicts_the_least_recently_used_page_once_over_the_cap() {
        let ctx = egui::Context::default();
        // Each 10x10 image is 400 bytes; cap fits two.
        let mut cache = TileCache::new(800);

        cache.insert(&ctx, (0, 400, false, 0, 7), image(10));
        cache.insert(&ctx, (1, 400, false, 0, 7), image(10));
        assert!(cache.contains((0, 400, false, 0, 7)));
        assert!(cache.contains((1, 400, false, 0, 7)));

        // Touch page 0 so page 1 becomes the least recently used.
        cache.get((0, 400, false, 0, 7));
        cache.insert(&ctx, (2, 400, false, 0, 7), image(10));

        assert!(
            cache.contains((0, 400, false, 0, 7)),
            "recently touched page should survive eviction"
        );
        assert!(
            !cache.contains((1, 400, false, 0, 7)),
            "least-recently-used page should be evicted"
        );
        assert!(cache.contains((2, 400, false, 0, 7)));
    }
}
