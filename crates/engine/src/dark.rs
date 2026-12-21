//! The dark page mode's pixel pass, run on the engine thread after rendering.

use pdfium_render::prelude::*;

/// The grey levels a dark page is mapped onto: what white becomes, and what black becomes.
#[derive(Debug, Clone, Copy)]
pub struct Inversion {
    pub background: u8,
    pub foreground: u8,
}

/// Images covering more of the page than this, together, are a scan of the page itself (one
/// picture or many strips), so they are inverted like any other page content.
const SCAN_COVERAGE: f32 = 0.8;

/// Flips the lightness of an RGBA page bitmap, keeping hues, and leaving the pixels of the
/// page's pictures alone.
pub(crate) fn invert(
    page: &PdfPage,
    config: &PdfRenderConfig,
    rgba: &mut [u8],
    width: usize,
    levels: Inversion,
) {
    let height = rgba.len() / 4 / width.max(1);
    let spared = image_mask(page, config, width, height);
    let range = i32::from(levels.foreground) - i32::from(levels.background);
    for (pixel, spared) in rgba.as_chunks_mut::<4>().0.iter_mut().zip(spared) {
        if spared {
            continue;
        }
        let [r, g, b] = [pixel[0], pixel[1], pixel[2]].map(i32::from);
        let flip = 255 - r.max(g).max(b) - r.min(g).min(b);
        for (out, c) in pixel.iter_mut().zip([r, g, b]) {
            *out = (i32::from(levels.background) + (c + flip) * range / 255).clamp(0, 255) as u8;
        }
    }
}

/// Which bitmap pixels belong to a picture.
///
/// shortcut: only images placed directly on the page are found, not ones inside form objects.
/// A slanted, clipped or transparent image spares its whole bounding box, and a scan with wide
/// margins counts as a picture. Recurse into forms, or read clip paths, if real documents
/// show it.
fn image_mask(page: &PdfPage, config: &PdfRenderConfig, width: usize, height: usize) -> Vec<bool> {
    let mut mask = vec![false; width * height];
    for object in page.objects().iter() {
        if object.object_type() != PdfPageObjectType::Image {
            continue;
        }
        let Ok(bounds) = object.bounds() else {
            continue;
        };
        let corner = |x, y| page.points_to_pixels(x, y, config).ok();
        let (Some(a), Some(b)) = (
            corner(bounds.left(), bounds.bottom()),
            corner(bounds.right(), bounds.top()),
        ) else {
            continue;
        };
        let span = |p: i32, q: i32, max: usize| {
            let clamp = |v: i32| (v.max(0) as usize).min(max);
            clamp(p.min(q))..clamp(p.max(q))
        };
        let (xs, ys) = (span(a.0, b.0, width), span(a.1, b.1, height));
        for y in ys {
            mask[y * width + xs.start..y * width + xs.end].fill(true);
        }
    }
    let covered = mask.iter().filter(|&&m| m).count();
    if covered as f32 > SCAN_COVERAGE * mask.len() as f32 {
        mask.fill(false);
    }
    mask
}
