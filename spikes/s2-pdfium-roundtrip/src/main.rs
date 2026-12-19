//! S2 spike: can pdfium-render create a Highlight (QuadPoints), Ink and FreeText
//! annotation on a page it builds from scratch, save the file, and have pdfium itself
//! read them back sanely? See docs/spikes/s2-pdfium-roundtrip.md for the full writeup.
//!
//! This is throwaway spike code. Run with: cargo run (from this directory).

use pdfium_render::prelude::*;
use std::path::Path;

/// Absolute path to pdfium.dll on this machine (vendor/ is gitignored, so this path
/// only exists on the machine the spike was built on; override with PDFIUM_DLL_PATH
/// if running elsewhere).
const DEFAULT_PDFIUM_DLL_PATH: &str =
    r"C:\Users\Ahmed Aman\Downloads\claude code\Skolia\vendor\pdfium\bin\pdfium.dll";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dll_path =
        std::env::var("PDFIUM_DLL_PATH").unwrap_or_else(|_| DEFAULT_PDFIUM_DLL_PATH.to_string());

    let bindings = Pdfium::bind_to_library(&dll_path)
        .map_err(|e| format!("failed to bind to pdfium.dll at {dll_path}: {e}"))?;
    let pdfium = Pdfium::new(bindings);

    // --- 1. Build a minimal one-page document from scratch (no corpus file involved). ---
    let mut document = pdfium.create_new_pdf()?;
    let mut page = document
        .pages_mut()
        .create_page_at_end(PdfPagePaperSize::a4())?;

    // --- 2a. Highlight annotation with QuadPoints over a region of the page. ---
    let mut highlight = page.annotations_mut().create_highlight_annotation()?;
    highlight.set_stroke_color(PdfColor::YELLOW.with_alpha(128))?;
    highlight.set_bounds(PdfRect::new(
        PdfPoints::new(700.0),
        PdfPoints::new(72.0),
        PdfPoints::new(720.0),
        PdfPoints::new(300.0),
    ))?;
    highlight
        .attachment_points_mut()
        .create_attachment_point_at_end(PdfQuadPoints::new_from_values(
            72.0, 720.0, // top-left (ISO 32000-1 Table 179 order: TL, TR, BL, BR)
            300.0, 720.0, // top-right
            72.0, 700.0, // bottom-left
            300.0, 700.0, // bottom-right
        ))?;

    // --- 2b. Ink annotation: a simple multi-point stroke, added as a path object. ---
    let mut ink = page.annotations_mut().create_ink_annotation()?;
    ink.set_bounds(PdfRect::new(
        PdfPoints::new(500.0),
        PdfPoints::new(72.0),
        PdfPoints::new(600.0),
        PdfPoints::new(220.0),
    ))?;
    let mut stroke_path = PdfPagePathObject::new(
        &document,
        PdfPoints::new(80.0),
        PdfPoints::new(520.0),
        Some(PdfColor::BLUE),
        Some(PdfPoints::new(2.0)),
        None,
    )?;
    stroke_path.line_to(PdfPoints::new(120.0), PdfPoints::new(560.0))?;
    stroke_path.line_to(PdfPoints::new(160.0), PdfPoints::new(510.0))?;
    stroke_path.line_to(PdfPoints::new(190.0), PdfPoints::new(540.0))?;
    ink.objects_mut().add_object(stroke_path.into())?;

    // --- 2c. FreeText annotation with short text and a rect. ---
    let mut free_text = page
        .annotations_mut()
        .create_free_text_annotation("Spike note: S2")?;
    free_text.set_bounds(PdfRect::new(
        PdfPoints::new(400.0),
        PdfPoints::new(72.0),
        PdfPoints::new(440.0),
        PdfPoints::new(250.0),
    ))?;

    // --- 3. Save to output/annotated.pdf. ---
    let out_dir = Path::new("output");
    std::fs::create_dir_all(out_dir)?;
    let out_path = out_dir.join("annotated.pdf");

    drop(page); // release the borrow before saving through `document`
    document.save_to_file(&out_path)?;
    drop(document);

    println!("Wrote {}", out_path.display());

    // --- 4. Reopen with pdfium and sanity-check. ---
    let reopened = pdfium.load_pdf_from_file(&out_path, None)?;
    println!("page count: {}", reopened.pages().len());

    let page = reopened.pages().get(0)?;
    let annotations = page.annotations();
    println!("annotation count on page 0: {}", annotations.len());

    for i in 0..annotations.len() {
        let annotation = annotations.get(i)?;
        let bounds = annotation.bounds();
        println!(
            "  [{i}] type={:?} bounds={:?} contents={:?}",
            annotation.annotation_type(),
            bounds,
            annotation.contents()
        );
    }

    // Confirmed empirically (compiled each line separately, see docs/spikes/s2-pdfium-roundtrip.md):
    // `reopened.bindings()` DOES compile -- PdfiumLibraryBindingsAccessor is re-exported from the
    // prelude via `pdfium::*`, so the raw FPDFAnnot_GetAP/SetAP functions are technically in scope.
    // But every handle needed to call them is pub(crate), not reachable from here:
    //   reopened.handle()        -> E0624 method `handle` is private
    //   page.page_handle()       -> E0624 method `page_handle` is private
    //   annotation.handle()      -> E0599 no method named `handle` (private trait, not in scope)
    // So FPDFAnnot_GetAP is unreachable in practice, even though the bindings trait itself is public.

    // --- 5. Does Pdfium's own renderer draw a default appearance for the two annotations with
    // no /AP (Highlight, FreeText), or do they only show up as the bare /AP Form XObject (Ink)?
    const SCALE: f32 = 2.0; // render at 2x point size for a few extra sample pixels of headroom
    let page_height_pts = 841.88983_f32; // A4 height in points, from PdfPagePaperSize::a4()
    let bitmap = page.render(
        (595.2756 * SCALE) as i32,
        (page_height_pts * SCALE) as i32,
        None,
    )?;
    // Review caught a mislabel here, and a second, wrong explanation when the first fix was
    // checked against pdfium-render's own source rather than just against colors that "looked
    // right": `page.render()` builds its `PdfRenderConfig` with `PdfRenderConfig::new()`, whose
    // *default* sets `FPDF_REVERSE_BYTE_ORDER` (`render_config.rs:112-116`, added upstream so
    // `image::DynamicImage` conversion works -- see the comment there). With that flag on,
    // Pdfium's own renderer writes already-RGBA-ordered bytes into the buffer, even though the
    // buffer's *declared* pixel format (what `bitmap.format()` reports, i.e. `FPDFBitmap_GetFormat`)
    // is still nominally BGRA -- the two are unrelated: one is the buffer's stride/layout
    // metadata, the other is what Pdfium actually wrote into it, and only the render flag decides
    // the second one. `as_rgba_bytes()` (`bitmap.rs:294-323`) checks `was_byte_order_reversed_
    // during_rendering` and, when it's set, returns the already-RGBA bytes unchanged -- so on
    // this call path `as_raw_bytes()` and `as_rgba_bytes()` give byte-identical output (confirmed
    // directly below). Printed anyway, because relying on that coincidence would be wrong: call
    // `as_rgba_bytes()`, never `as_raw_bytes()`, so the result is correct regardless of which
    // render path or render-config flags produced the bitmap.
    println!("\nbitmap.format() reports: {:?}", bitmap.format());
    let width = bitmap.width() as usize;
    let sample = |buf: &[u8], pdf_x: f32, pdf_y: f32| -> (u8, u8, u8, u8) {
        let px = (pdf_x * SCALE) as usize;
        let py = ((page_height_pts - pdf_y) * SCALE) as usize; // PDF y is bottom-up, bitmap is top-down
        let idx = (py * width + px) * 4;
        (buf[idx], buf[idx + 1], buf[idx + 2], buf[idx + 3])
    };
    let raw = bitmap.as_raw_bytes();
    let bytes = bitmap.as_rgba_bytes(); // normalized RGBA, 4 bytes/pixel
    println!(
        "as_raw_bytes() vs as_rgba_bytes() at the ink vertex, identical because \
FPDF_REVERSE_BYTE_ORDER is on by default: {:?} vs {:?}",
        sample(&raw, 120.0, 560.0),
        sample(&bytes, 120.0, 560.0)
    );
    let sample_rgba = |pdf_x: f32, pdf_y: f32| sample(&bytes, pdf_x, pdf_y);
    let bg = sample_rgba(10.0, 10.0);
    println!("\nrendered-pixel sample (R,G,B,A), page @ {SCALE}x:");
    println!(
        "  inside highlight rect (150,710): {:?}",
        sample_rgba(150.0, 710.0)
    );
    println!(
        "  on the ink stroke vertex (120,560): {:?}",
        sample_rgba(120.0, 560.0)
    );
    // A single point inside the FreeText rect is uninformative (it may land on
    // background between glyphs either way). Scan a strip across the rect instead and report
    // whether *any* pixel differs from the page background -- that's the only question this
    // sample can actually answer (review flagged the single-point version as misleading).
    let freetext_any_ink = (80..240).step_by(2).any(|x| {
        (402..438)
            .step_by(2)
            .any(|y| sample_rgba(x as f32, y as f32) != bg)
    });
    println!("  freetext rect (72-250,400-440) has any non-background pixel: {freetext_any_ink}");
    println!("  page background (10,10): {bg:?}");

    // --- 6. Isolate what actually triggers Pdfium's lazy /AP generation. The arm that renders
    // (`reopened`, used for the pixel samples above) also iterated/printed its annotations
    // first (step 4) -- so a bare render+save test alone can't tell render and iteration apart.
    // Review flagged exactly that. Three arms, each starting from its own fresh `load_pdf_from_file`,
    // isolate each candidate cause on its own:
    let count_ap = |path: &std::path::Path| -> std::io::Result<usize> {
        Ok(std::fs::read(path)?
            .windows(3)
            .filter(|w| w == b"/AP")
            .count())
    };

    // 6a. Load, save immediately: no iteration, no render.
    let fresh_a = pdfium.load_pdf_from_file(&out_path, None)?;
    let path_a = out_dir.join("resaved_no_render.pdf");
    fresh_a.save_to_file(&path_a)?;

    // 6b. Load, iterate/print annotations (same as step 4), save: iteration, but no render.
    // Keeps `page_b` open and calls the same three accessors as step 4, so this arm differs
    // from 6c below by exactly one thing: whether `page.render()` was called.
    let fresh_b = pdfium.load_pdf_from_file(&out_path, None)?;
    let page_b = fresh_b.pages().get(0)?;
    for i in 0..page_b.annotations().len() {
        let annotation = page_b.annotations().get(i)?;
        let _ = (
            annotation.annotation_type(),
            annotation.bounds(),
            annotation.contents(),
        );
    }
    let path_b = out_dir.join("resaved_iterate_no_render.pdf");
    fresh_b.save_to_file(&path_b)?;

    // 6c. The `reopened` document used for the pixel samples above: iteration + render, then save.
    let path_c = out_dir.join("resaved.pdf");
    reopened.save_to_file(&path_c)?;

    let ap_before = count_ap(&out_path)?;
    let ap_no_render = count_ap(&path_a)?;
    let ap_iterate_no_render = count_ap(&path_b)?;
    let ap_after = count_ap(&path_c)?;
    println!(
        "\n/AP occurrences -- annotated.pdf: {ap_before}, resaved_no_render.pdf (load+save): \
{ap_no_render}, resaved_iterate_no_render.pdf (load+iterate+save, no render): \
{ap_iterate_no_render}, resaved.pdf (load+iterate+render+save): {ap_after}"
    );

    println!(
        "\nLIMITATION: pdfium-render's public API has no way to ask \"does this annotation \
have an /AP appearance stream\" directly. FPDFAnnot_GetAP/FPDFAnnot_SetAP exist only on the \
low-level PdfiumLibraryBindings trait, and the raw FPDF_ANNOTATION handle needed to call them \
is not exposed publicly on PdfPageAnnotation (handle() is crate-private). So /AP presence for \
each of the three annotations above needs independent verification with another tool (e.g. \
inspecting the raw PDF bytes or opening in a second reader) -- see docs/spikes/s2-pdfium-roundtrip.md."
    );

    Ok(())
}
