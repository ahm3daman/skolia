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
    let bytes = bitmap.as_raw_bytes(); // BGRA, 4 bytes/pixel, no row padding (PdfBitmap::empty)
    let width = bitmap.width() as usize;
    let sample_bgra = |pdf_x: f32, pdf_y: f32| -> (u8, u8, u8, u8) {
        let px = (pdf_x * SCALE) as usize;
        let py = ((page_height_pts - pdf_y) * SCALE) as usize; // PDF y is bottom-up, bitmap is top-down
        let idx = (py * width + px) * 4;
        (bytes[idx], bytes[idx + 1], bytes[idx + 2], bytes[idx + 3])
    };
    println!("\nrendered-pixel sample (B,G,R,A), page @ {SCALE}x:");
    println!(
        "  inside highlight rect (150,710): {:?}",
        sample_bgra(150.0, 710.0)
    );
    println!(
        "  on the ink stroke vertex (120,560): {:?}",
        sample_bgra(120.0, 560.0)
    );
    println!(
        "  inside freetext rect (150,420): {:?}",
        sample_bgra(150.0, 420.0)
    );
    println!("  page background (10,10): {:?}", sample_bgra(10.0, 10.0));

    // --- 6. Does loading + re-saving (not touching the annotations at all) cause Pdfium to
    // generate /AP streams for Highlight/FreeText as a side effect?
    let resaved_path = out_dir.join("resaved.pdf");
    reopened.save_to_file(&resaved_path)?;
    let ap_before = std::fs::read(&out_path)?
        .windows(3)
        .filter(|w| w == b"/AP")
        .count();
    let ap_after = std::fs::read(&resaved_path)?
        .windows(3)
        .filter(|w| w == b"/AP")
        .count();
    println!("\n/AP occurrences in annotated.pdf: {ap_before}, in resaved.pdf: {ap_after}");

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
