//! Rendering one page to RGBA pixels, plus its clickable links and text.

use std::collections::{HashMap, HashSet};

use pdfium_render::prelude::*;

use crate::dark::{self, Inversion};
use crate::geometry::Frame;
use crate::{annots, geometry, marks, text, DocHandle, EngineError, PageLink, RenderedPage};

const MAX_BITMAP_SIDE: f32 = 8192.0;

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_page(
    documents: &HashMap<DocHandle, PdfDocument>,
    doc: DocHandle,
    page_index: u32,
    target_width: u32,
    invert: Option<Inversion>,
    quarter_turns: u8,
    hide: &HashSet<String>,
    frames: &[Option<Frame>],
) -> Result<RenderedPage, EngineError> {
    let document = documents.get(&doc).ok_or(EngineError::UnknownDocument)?;
    let mut page = document
        .pages()
        .get(page_index as PdfPageIndex)
        .map_err(|e| EngineError::Render(e.to_string()))?;
    // Nothing here may touch the page's own content.
    page.set_content_regeneration_strategy(PdfPageContentRegenerationStrategy::Manual);

    let (width_pts, height_pts) = effective_size(&page);
    let target_width = target_width.max(1) as i32;
    let aspect = height_pts / width_pts.max(1.0);
    // On its side, the bitmap's height is what becomes the requested width.
    let (target_width, target_height) = if quarter_turns % 2 == 1 {
        let across = (target_width as f32 / aspect.max(f32::EPSILON)).round();
        (across.max(1.0) as i32, target_width)
    } else {
        let down = (target_width as f32 * aspect).round();
        (target_width, down.max(1.0) as i32)
    };

    // Neither side may pass the usual GPU texture limit, however odd the page's shape.
    let shrink = (MAX_BITMAP_SIDE / target_width.max(target_height) as f32).min(1.0);
    let fit = |side: i32| ((side as f32 * shrink) as i32).max(1);
    let (target_width, target_height) = (fit(target_width), fit(target_height));

    let config = PdfRenderConfig::new().set_target_size(target_width, target_height);
    let draw = || -> Result<(Vec<u8>, usize), PdfiumError> {
        let bitmap = page.render_with_config(&config)?;
        let mut rgba = bitmap.as_rgba_bytes();
        let width = bitmap.width() as usize;
        if let Some(levels) = invert {
            dark::invert(&page, &config, &mut rgba, width, levels);
        }
        Ok((rgba, width))
    };
    annots::set_hidden(&page, hide, true);
    let drawn = draw();
    annots::set_hidden(&page, hide, false);
    let (rgba, width) = drawn.map_err(|e| EngineError::Render(e.to_string()))?;

    let (width, rgba) = geometry::turn::<4>(rgba, width, quarter_turns);
    let height = (rgba.len() / 4 / width.max(1)) as u32;
    Ok(RenderedPage {
        width: width as u32,
        height,
        rgba,
        links: page_links(&page, frames),
        chars: text::page_chars(&page),
        marks: marks::page_marks(&page),
    })
}

/// The page's links that resolve to a page of this document. Web and other-file links are left
/// out: the app never goes online. `frames` are the document's pages'.
fn page_links(page: &PdfPage, frames: &[Option<Frame>]) -> Vec<PageLink> {
    let mut links = Vec::new();
    for link in page.links().iter() {
        // Any other kind of action is skipped outright: pdfium would report a link to another
        // file's page number as a destination in this one.
        let target = match link.action() {
            Some(action) => action
                .as_local_destination_action()
                .and_then(|a| a.destination().ok())
                .and_then(|dest| target(&dest, frames)),
            None => link.destination().and_then(|dest| target(&dest, frames)),
        };
        let (Some((page_index, place)), Ok(rect)) = (target, link.rect()) else {
            continue;
        };
        let Some(rect) = geometry::shown_rect(page, rect) else {
            continue;
        };
        let link = PageLink {
            rect,
            page_index,
            place,
        };
        // pdfium-render's iterator repeats a link when other annotations precede it.
        if !links.contains(&link) {
            links.push(link);
        }
    }
    links
}

/// The page a destination names, and the point on it if it gives at least a height.
fn target(dest: &PdfDestination, frames: &[Option<Frame>]) -> Option<(u32, Option<(f32, f32)>)> {
    use PdfDestinationViewSettings as View;
    let page = u32::try_from(dest.page_index().ok()?).ok()?;
    let point = match dest.view_settings() {
        Ok(View::SpecificCoordinatesAndZoom(x, Some(y), _)) => Some((x, y)),
        // Pdfium gives 0 for a height left out as `null`.
        Ok(View::FitPageHorizontallyToWindow(Some(y)))
        | Ok(View::FitBoundsHorizontallyToWindow(Some(y)))
            if y.value != 0.0 =>
        {
            Some((None, y))
        }
        Ok(View::FitPageToRectangle(rect)) => Some((Some(rect.left()), rect.top())),
        _ => None,
    };
    let place = point.and_then(|(x, y)| {
        let frame = frames.get(page as usize)?.as_ref()?;
        frame.shown(x.map(|x| x.value), y.value)
    });
    Some((page, place))
}

/// A page's width and height in PDF points as it is actually displayed. Pdfium's own
/// `FPDF_GetPageWidthF`/`FPDF_GetPageHeightF` already account for the page's `/Rotate`
/// entry (its header says so explicitly), so no manual swap is needed even for a page
/// rotated 90 or 270 degrees.
pub(crate) fn effective_size(page: &PdfPage) -> (f32, f32) {
    (page.width().value, page.height().value)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use crate::dark::Inversion;
    use crate::test_support::{engine, minimal_pdf, picture_pdf, rotated_page_pdf, write_fixture};

    /// Renders `pdf` dark at 100x100 and returns the RGB at each of `points` (from top-left).
    fn dark_pixels(pdf: &[u8], points: &[(usize, usize)]) -> Vec<[u8; 3]> {
        let handle = engine();
        let file = write_fixture(pdf);
        let (doc, _info) = handle.open(file.path().to_owned()).expect("should open");
        let levels = Inversion {
            background: 30,
            foreground: 210,
        };
        let page = handle
            .request_render(
                doc,
                0,
                100,
                Some(levels),
                0,
                Arc::new(AtomicBool::new(false)),
            )
            .recv()
            .expect("engine should reply")
            .expect("should render");
        points
            .iter()
            .map(|&(x, y)| {
                let i = (y * page.width as usize + x) * 4;
                [page.rgba[i], page.rgba[i + 1], page.rgba[i + 2]]
            })
            .collect()
    }

    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
    fn a_dark_render_flips_the_page_but_not_its_pictures() {
        // The picture covers x 60..90, y 10..40 from the bottom.
        let pdf = picture_pdf("30 0 0 30 60 10", "");
        assert_eq!(
            dark_pixels(&pdf, &[(5, 50), (20, 20), (75, 75)]),
            [[30, 30, 30], [210, 210, 210], [255, 0, 0]]
        );
        // Turned a quarter clockwise, the picture is in the bottom-left.
        let rotated = picture_pdf("30 0 0 30 60 10", "/Rotate 90");
        assert_eq!(
            dark_pixels(&rotated, &[(25, 75), (75, 75)]),
            [[255, 0, 0], [30, 30, 30]]
        );
        // Cropped to x 10..100, y 0..90, everything scales up and shifts.
        let cropped = picture_pdf("30 0 0 30 60 10", "/CropBox [10 0 100 90]");
        assert_eq!(
            dark_pixels(&cropped, &[(75, 75), (30, 75)]),
            [[255, 0, 0], [30, 30, 30]]
        );
    }

    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
    fn a_full_page_scan_is_darkened_and_keeps_its_hue() {
        let pdf = picture_pdf("100 0 0 100 0 0", "");
        // Pure red flips to itself in lightness, then lands on the dark levels.
        assert_eq!(dark_pixels(&pdf, &[(50, 50)]), [[210, 30, 30]]);
    }

    #[test]
    #[ignore = "timing; run with --release --nocapture"]
    fn times_a_dark_render_at_the_largest_tile_width() {
        let handle = engine();
        let file = write_fixture(&picture_pdf("30 0 0 30 60 10", ""));
        let (doc, _info) = handle.open(file.path().to_owned()).expect("should open");
        for invert in [
            None,
            Some(Inversion {
                background: 30,
                foreground: 210,
            }),
        ] {
            let start = Instant::now();
            handle
                .request_render(doc, 0, 4096, invert, 0, Arc::new(AtomicBool::new(false)))
                .recv()
                .expect("engine should reply")
                .expect("should render");
            println!("dark={} {:?}", invert.is_some(), start.elapsed());
        }
    }

    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
    fn a_quarter_turn_keeps_the_requested_width_and_swaps_the_shape() {
        let handle = engine();
        let file = write_fixture(&minimal_pdf(1));
        let (doc, _info) = handle.open(file.path().to_owned()).expect("should open");
        let page = handle
            .request_render(doc, 0, 520, None, 1, Arc::new(AtomicBool::new(false)))
            .recv()
            .expect("engine should reply")
            .expect("should render");
        // 200x260 points on its side is 260x200.
        assert_eq!((page.width, page.height), (520, 400));
        assert_eq!(page.rgba.len(), 520 * 400 * 4);
    }

    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
    fn a_link_on_a_cropped_rotated_page_is_where_it_is_displayed() {
        let page = "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 260] \
                    /CropBox [20 30 180 230] /Rotate 90 /Annots [<< /Type /Annot \
                    /Subtype /Link /Rect [30 200 70 220] /Dest [3 0 R /XYZ 30 220 0] >>] >>";
        let handle = engine();
        let file = write_fixture(&crate::test_support::build_pdf(&[page.to_string()]));
        let (doc, _info) = handle.open(file.path().to_owned()).expect("should open");
        let rendered = handle
            .request_render(doc, 0, 100, None, 0, Arc::new(AtomicBool::new(false)))
            .recv()
            .expect("engine should reply")
            .expect("should render");
        // Cropped, the link is x 10..50, y 170..190 on a 160x200 page; turned clockwise
        // that page is 200x160 and the link runs down its right side.
        assert_eq!(rendered.links[0].rect, (170.0, 110.0, 190.0, 150.0));
        // It goes to its own top-left corner.
        assert_eq!(rendered.links[0].place, Some((190.0, 150.0)));
    }

    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
    fn renders_a_page_to_the_requested_width() {
        let handle = engine();
        let file = write_fixture(&minimal_pdf(1));
        let (doc, _info) = handle.open(file.path().to_owned()).expect("should open");

        let cancel = Arc::new(AtomicBool::new(false));
        let rx = handle.request_render(doc, 0, 400, None, 0, cancel);
        let page = rx
            .recv_timeout(Duration::from_secs(60))
            .expect("should receive a render result")
            .expect("render should succeed");

        assert_eq!(page.width, 400);
        // Page is 200x260 points, so width:height stays 200:260 at any target width.
        assert_eq!(page.height, 520);
        assert_eq!(page.rgba.len(), (page.width * page.height * 4) as usize);
    }

    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
    fn renders_a_90_degree_rotated_page_at_the_swapped_aspect_ratio() {
        let handle = engine();
        // A 200x260 portrait page rotated 90 degrees displays as 260x200 landscape.
        let file = write_fixture(&rotated_page_pdf(200, 260, 90));
        let (doc, info) = handle.open(file.path().to_owned()).expect("should open");
        assert_eq!(info.page_sizes, vec![(260.0, 200.0)]);

        let cancel = Arc::new(AtomicBool::new(false));
        let rx = handle.request_render(doc, 0, 520, None, 0, cancel);
        let page = rx
            .recv_timeout(Duration::from_secs(60))
            .expect("should receive a render result")
            .expect("render should succeed");

        // Width:height should follow the rotated (landscape) aspect ratio, 260:200, not the
        // page's raw, unrotated MediaBox aspect ratio of 200:260.
        assert_eq!(page.width, 520);
        assert_eq!(page.height, 400);
    }

    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; perf measurement, not a correctness check"]
    fn opens_and_renders_the_first_page_of_a_500_page_document_under_a_second() {
        let handle = engine();
        let file = write_fixture(&minimal_pdf(500));

        let run = || {
            let start = Instant::now();
            let (doc, info) = handle
                .open(file.path().to_owned())
                .expect("500-page PDF should open");
            assert_eq!(info.page_count, 500);

            let cancel = Arc::new(AtomicBool::new(false));
            let rx = handle.request_render(doc, 0, 800, None, 0, cancel);
            let _page = rx
                .recv_timeout(Duration::from_secs(60))
                .expect("should receive a render result")
                .expect("render should succeed");
            let elapsed = start.elapsed();
            handle.close(doc);
            elapsed
        };
        // The best of five: Pdfium does one thing at a time, so a run can wait for other tests.
        let elapsed = (0..5).map(|_| run()).min().expect("five runs");
        eprintln!("open + first page render of a 500-page doc: {elapsed:?}");

        // performance.md: first page visible in under 1s.
        assert!(
            elapsed < Duration::from_secs(1),
            "open + first page render took {elapsed:?}, budget is 1s"
        );
    }

    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
    fn a_rendered_page_reports_its_internal_links_once_each() {
        let annot = |rect: &str, rest: &str| {
            format!("<< /Type /Annot /Subtype /Link /Rect [{rect}] {rest} >>")
        };
        let first = format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 260] /Annots [\
             << /Type /Annot /Subtype /Text /Rect [0 0 5 5] >> {} {} {} {}] >>",
            annot("10 200 60 220", "/Dest [4 0 R /FitH 90]"),
            annot("10 100 60 120", "/A << /S /GoTo /D [4 0 R /FitH null] >>"),
            annot("10 50 60 70", "/A << /S /URI /URI (https://example.com) >>"),
            annot(
                "10 20 60 40",
                "/A << /S /GoToR /F (other.pdf) /D [0 /Fit] >>"
            ),
        );
        let second = "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 260] >>".to_string();
        let handle = engine();
        let file = write_fixture(&crate::test_support::build_pdf(&[first, second]));
        let (doc, _info) = handle.open(file.path().to_owned()).expect("should open");

        let rendered = handle
            .request_render(doc, 0, 100, None, 0, Arc::new(AtomicBool::new(false)))
            .recv()
            .expect("engine should reply")
            .expect("should render");

        let link = |bottom, top, place| crate::PageLink {
            rect: (10.0, bottom, 60.0, top),
            page_index: 1,
            place,
        };
        let expected = vec![
            link(200.0, 220.0, Some((0.0, 90.0))),
            link(100.0, 120.0, None),
        ];
        assert_eq!(rendered.links, expected);
    }
}
