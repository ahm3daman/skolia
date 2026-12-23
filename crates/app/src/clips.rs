//! Pictures cut from pages into the notebook: cutting one out of a render, putting it where the
//! notebook has room, and the open document's own.

use eframe::egui::{ColorImage, TextureHandle};

pub use notes::Clip;

/// Room left round a picture put on a page by the app, in notebook page points.
const MARGIN: f32 = 20.0;

/// A picture as shown: what is stored of it, less the PNG, which `image` is the content of.
pub struct Picture {
    pub clip: Clip,
    pub image: ColorImage,
    /// Uploaded when first painted, and again when the page mode turns it dark or light.
    pub texture: Option<(bool, TextureHandle)>,
}

impl Picture {
    pub fn new(mut clip: Clip, image: ColorImage) -> Self {
        clip.png = Vec::new();
        Self {
            clip,
            image,
            texture: None,
        }
    }
}

/// The pixels of an RGBA render `width` by `height` of a page `page` points in size that fall in
/// `rect`, given `(left, bottom, right, top)`; `None` if that is nothing.
pub fn crop(
    rgba: &[u8],
    (width, height): (u32, u32),
    page: (f32, f32),
    (left, bottom, right, top): (f32, f32, f32, f32),
) -> Option<ColorImage> {
    let across = |x: f32| ((x / page.0 * width as f32).round().max(0.0) as u32).min(width);
    let down =
        |y: f32| (((page.1 - y) / page.1 * height as f32).round().max(0.0) as u32).min(height);
    let (x0, x1, y0, y1) = (across(left), across(right), down(top), down(bottom));
    if x1 <= x0 || y1 <= y0 || rgba.len() < width as usize * height as usize * 4 {
        return None;
    }
    let mut cut = Vec::with_capacity(((x1 - x0) * (y1 - y0) * 4) as usize);
    for row in y0..y1 {
        let start = (row as usize * width as usize + x0 as usize) * 4;
        cut.extend_from_slice(&rgba[start..start + (x1 - x0) as usize * 4]);
    }
    let size = [(x1 - x0) as usize, (y1 - y0) as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, &cut))
}

pub fn encode(image: &ColorImage) -> Result<Vec<u8>, png::EncodingError> {
    let [width, height] = image.size;
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, width as u32, height as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let pixels: Vec<u8> = image.pixels.iter().flat_map(|p| p.to_array()).collect();
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&pixels)?;
    writer.finish()?;
    Ok(bytes)
}

/// `None` for anything but what [`encode`] makes.
pub fn decode(bytes: &[u8]) -> Option<ColorImage> {
    let mut reader = png::Decoder::new(bytes).read_info().ok()?;
    let mut pixels = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut pixels).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    let size = [info.width as usize, info.height as usize];
    Some(ColorImage::from_rgba_unmultiplied(
        size,
        &pixels[..info.buffer_size()],
    ))
}

/// The size on a notebook page `page` in size of a box `width` by `height` in document points:
/// its own, unless that is too big to fit inside the margins.
pub fn fitted((width, height): (f32, f32), page: (f32, f32)) -> (f32, f32) {
    let scale = ((page.0 - 2.0 * MARGIN) / width.max(1.0))
        .min((page.1 - 2.0 * MARGIN) / height.max(1.0))
        .min(1.0);
    (width * scale, height * scale)
}

/// Where a picture `size` in size goes when it is sent, not dropped: under everything there is,
/// given as the lowest used point `(page, y)` of each thing, or on a new page if it cannot fit.
pub fn below(
    used: impl Iterator<Item = (u32, f32)>,
    size: (f32, f32),
    page: (f32, f32),
) -> (u32, (f32, f32)) {
    let last = used.fold(None, |low: Option<(u32, f32)>, (on, y)| match low {
        Some((other, lowest)) if other > on || (other == on && lowest >= y) => low,
        _ => Some((on, y)),
    });
    match last {
        None => (0, (MARGIN, MARGIN)),
        Some((on, y)) if y + MARGIN + size.1 <= page.1 => (on, (MARGIN, y + MARGIN)),
        Some((on, _)) => (on.saturating_add(1), (MARGIN, MARGIN)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_box_on_a_page_is_cut_out_of_its_render_and_comes_back_from_png() {
        // A 4x2 render of a 40x20 point page, each pixel its own shade.
        let rgba: Vec<u8> = (0..8).flat_map(|i| [i * 10, 0, 0, 255]).collect();
        let cut = crop(&rgba, (4, 2), (40.0, 20.0), (10.0, 0.0, 30.0, 10.0)).unwrap();
        assert_eq!(cut.size, [2, 1]);
        let shades: Vec<u8> = cut.pixels.iter().map(|p| p.r()).collect();
        assert_eq!(shades, [50, 60]);
        assert_eq!(decode(&encode(&cut).unwrap()).unwrap(), cut);
        assert!(crop(&rgba, (4, 2), (40.0, 20.0), (10.0, 5.0, 10.0, 15.0)).is_none());
        assert!(decode(b"not a picture").is_none());
    }

    #[test]
    fn a_sent_picture_goes_under_what_is_there() {
        let page = (420.0, 595.0);
        assert_eq!(fitted((760.0, 76.0), page), (380.0, 38.0));
        assert_eq!(fitted((100.0, 40.0), page), (100.0, 40.0));
        let none = std::iter::empty();
        assert_eq!(below(none, (100.0, 40.0), page), (0, (20.0, 20.0)));
        let used = [(1, 100.0), (0, 500.0), (1, 60.0)];
        assert_eq!(
            below(used.into_iter(), (100.0, 40.0), page),
            (1, (20.0, 120.0))
        );
        let full = [(1, 560.0)];
        assert_eq!(
            below(full.into_iter(), (100.0, 40.0), page),
            (2, (20.0, 20.0))
        );
    }
}
