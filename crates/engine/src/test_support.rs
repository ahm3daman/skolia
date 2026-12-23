//! Fixtures shared by the engine's test modules: hand-built PDFs and the one engine instance
//! each test file borrows (Pdfium can only be initialised once per process).

use std::io::Write;
use std::path::{Path, PathBuf};

use crate::EngineHandle;

/// The one engine every test shares: Pdfium can only be initialised once per process. Allow its
/// replies a long time: the timing tests hold it for several seconds each.
pub(crate) fn engine() -> EngineHandle {
    try_engine().expect("engine thread should start")
}

/// `engine`, or `None` where pdfium.dll is missing.
pub(crate) fn try_engine() -> Option<EngineHandle> {
    static ENGINE: std::sync::OnceLock<Option<EngineHandle>> = std::sync::OnceLock::new();
    ENGINE
        .get_or_init(|| EngineHandle::spawn(&pdfium_dll_path()).ok())
        .clone()
}

/// A hand-built PDF whose pages are given by `page_dicts` (one `/Page` dict body each, with its
/// enclosing `<<`/`>>`, e.g. `"<< /Type /Page ... >>"`), with correct xref offsets computed at
/// runtime so the fixture can't drift out of sync with itself.
pub(crate) fn build_pdf(page_dicts: &[String]) -> Vec<u8> {
    build_pdf_with(page_dicts, &[])
}

/// [`build_pdf`] with `extra` objects after the pages, numbered from `page_dicts.len() + 3`.
pub(crate) fn build_pdf_with(page_dicts: &[String], extra: &[String]) -> Vec<u8> {
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = vec![0usize]; // object 0 is the free-list head

    let push_object = |out: &mut Vec<u8>, offsets: &mut Vec<usize>, body: &str| {
        let id = offsets.len();
        offsets.push(out.len());
        out.extend(format!("{id} 0 obj\n{body}\nendobj\n").into_bytes());
    };

    // Object 1: catalog. Object 2: page tree. Objects 3..: one per page.
    push_object(&mut out, &mut offsets, "<< /Type /Catalog /Pages 2 0 R >>");
    let kids: String = (0..page_dicts.len())
        .map(|i| format!("{} 0 R", i + 3))
        .collect::<Vec<_>>()
        .join(" ");
    push_object(
        &mut out,
        &mut offsets,
        &format!(
            "<< /Type /Pages /Kids [{kids}] /Count {} >>",
            page_dicts.len()
        ),
    );
    for dict in page_dicts.iter().chain(extra) {
        push_object(&mut out, &mut offsets, dict);
    }

    let xref_offset = out.len();
    out.extend(format!("xref\n0 {}\n", offsets.len()).into_bytes());
    out.extend(b"0000000000 65535 f \n");
    for &offset in &offsets[1..] {
        out.extend(format!("{offset:010} 00000 n \n").into_bytes());
    }
    out.extend(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF",
            offsets.len(),
            xref_offset
        )
        .into_bytes(),
    );

    out
}

/// A PDF of `page_count` identical, unrotated 200x260-point pages.
pub(crate) fn minimal_pdf(page_count: u32) -> Vec<u8> {
    let dict = "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 260] >>".to_string();
    build_pdf(&vec![dict; page_count as usize])
}

/// A 100x100-point page with a black square, and a red 1x1 image stretched over `image`
/// (a `cm` matrix). `extra` goes into the page dictionary.
pub(crate) fn picture_pdf(image: &str, extra: &str) -> Vec<u8> {
    let content = format!("0 0 0 rg 10 70 20 20 re f q {image} cm /Im0 Do Q");
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] {extra} \
             /Resources << /XObject << /Im0 5 0 R >> >> /Contents 4 0 R >>"
        ),
        format!(
            "<< /Length {} >>\nstream\n{content}\nendstream",
            content.len()
        ),
        "<< /Type /XObject /Subtype /Image /Width 1 /Height 1 /ColorSpace /DeviceRGB \
         /BitsPerComponent 8 /Filter /ASCIIHexDecode /Length 7 >>\nstream\nFF0000>\nendstream"
            .to_string(),
    ];
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n{body}\nendobj\n", i + 1).into_bytes());
    }
    let xref = out.len();
    out.extend(b"xref\n0 6\n0000000000 65535 f \n");
    for offset in offsets {
        out.extend(format!("{offset:010} 00000 n \n").into_bytes());
    }
    out.extend(
        format!("trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF").into_bytes(),
    );
    out
}

/// A single page, `width` x `height` points, with its own `/Rotate` entry.
pub(crate) fn rotated_page_pdf(width: u32, height: u32, rotate_degrees: u32) -> Vec<u8> {
    let dict = format!(
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width} {height}] /Rotate {rotate_degrees} >>"
    );
    build_pdf(&[dict])
}

/// A single Letter-size page whose content stream prints "hello world" in a base-14 font
/// (no embedding needed), for exercising text search.
pub(crate) fn text_pdf() -> Vec<u8> {
    text_pdf_rotated(0)
}

/// `text_pdf`, with the page additionally carrying a `/Rotate` entry — for checking whether
/// a search hit's rect is reported in the page's own (unrotated) content-stream space or
/// already rotated to match the displayed orientation.
pub(crate) fn text_pdf_rotated(rotate_degrees: u32) -> Vec<u8> {
    content_pdf("BT /F1 24 Tf 72 700 Td (hello world) Tj ET", rotate_degrees)
}

/// One Letter-size page drawing `content`, with Helvetica available as `/F1`.
pub(crate) fn content_pdf(content: &str, rotate_degrees: u32) -> Vec<u8> {
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = vec![0usize];

    let push_object = |out: &mut Vec<u8>, offsets: &mut Vec<usize>, body: &str| {
        let id = offsets.len();
        offsets.push(out.len());
        out.extend(format!("{id} 0 obj\n{body}\nendobj\n").into_bytes());
    };

    push_object(&mut out, &mut offsets, "<< /Type /Catalog /Pages 2 0 R >>");
    push_object(
        &mut out,
        &mut offsets,
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
    );
    push_object(
        &mut out,
        &mut offsets,
        &format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Rotate {rotate_degrees} \
             /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>"
        ),
    );
    push_object(
        &mut out,
        &mut offsets,
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    );
    push_object(
        &mut out,
        &mut offsets,
        &format!(
            "<< /Length {} >>\nstream\n{content}\nendstream",
            content.len()
        ),
    );

    let xref_offset = out.len();
    out.extend(format!("xref\n0 {}\n", offsets.len()).into_bytes());
    out.extend(b"0000000000 65535 f \n");
    for &offset in &offsets[1..] {
        out.extend(format!("{offset:010} 00000 n \n").into_bytes());
    }
    out.extend(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF",
            offsets.len(),
            xref_offset
        )
        .into_bytes(),
    );

    out
}

/// A single-page PDF whose bookmark tree is cyclic across *levels*, not just siblings:
/// "Section A1"'s `/First` points back up to its own parent, "Chapter A", rather than to
/// a sibling. A cycle guard that only covers one level's sibling chain (not the whole walk)
/// would recurse into this forever.
pub(crate) fn cyclic_outline_pdf() -> Vec<u8> {
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = vec![0usize];

    let push_object = |out: &mut Vec<u8>, offsets: &mut Vec<usize>, body: &str| {
        let id = offsets.len();
        offsets.push(out.len());
        out.extend(format!("{id} 0 obj\n{body}\nendobj\n").into_bytes());
    };

    // 1: catalog, 2: page tree, 3: page, 4: outline root, 5: Chapter A, 6: Section A1
    // (whose /First points back to Chapter A, object 5).
    push_object(
        &mut out,
        &mut offsets,
        "<< /Type /Catalog /Pages 2 0 R /Outlines 4 0 R >>",
    );
    push_object(
        &mut out,
        &mut offsets,
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
    );
    push_object(
        &mut out,
        &mut offsets,
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 260] >>",
    );
    push_object(
        &mut out,
        &mut offsets,
        "<< /Type /Outlines /First 5 0 R /Last 5 0 R /Count 1 >>",
    );
    push_object(
        &mut out,
        &mut offsets,
        "<< /Title (Chapter A) /Parent 4 0 R /First 6 0 R /Last 6 0 R /Count 1 \
         /Dest [3 0 R /Fit] >>",
    );
    push_object(
        &mut out,
        &mut offsets,
        "<< /Title (Section A1) /Parent 5 0 R /First 5 0 R /Last 5 0 R /Count 1 \
         /Dest [3 0 R /Fit] >>",
    );

    let xref_offset = out.len();
    out.extend(format!("xref\n0 {}\n", offsets.len()).into_bytes());
    out.extend(b"0000000000 65535 f \n");
    for &offset in &offsets[1..] {
        out.extend(format!("{offset:010} 00000 n \n").into_bytes());
    }
    out.extend(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF",
            offsets.len(),
            xref_offset
        )
        .into_bytes(),
    );

    out
}

/// A 3-page PDF with a two-level `/Outlines` tree: "Chapter 1" (-> page 0) with a child
/// "Section 1.1" (-> page 1), and a sibling "Chapter 2" (-> page 2, via a `/GoTo` action
/// rather than a direct `/Dest`, like Chapter 1 uses).
pub(crate) fn outline_pdf() -> Vec<u8> {
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = vec![0usize];

    let push_object = |out: &mut Vec<u8>, offsets: &mut Vec<usize>, body: &str| {
        let id = offsets.len();
        offsets.push(out.len());
        out.extend(format!("{id} 0 obj\n{body}\nendobj\n").into_bytes());
    };

    // 1: catalog, 2: page tree, 3-5: pages, 6: outline root, 7: Chapter 1, 8: Section 1.1,
    // 9: Chapter 2's /GoTo action, 10: Chapter 2.
    push_object(
        &mut out,
        &mut offsets,
        "<< /Type /Catalog /Pages 2 0 R /Outlines 6 0 R >>",
    );
    push_object(
        &mut out,
        &mut offsets,
        "<< /Type /Pages /Kids [3 0 R 4 0 R 5 0 R] /Count 3 >>",
    );
    for _ in 0..3 {
        push_object(
            &mut out,
            &mut offsets,
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 260] >>",
        );
    }
    push_object(
        &mut out,
        &mut offsets,
        "<< /Type /Outlines /First 7 0 R /Last 10 0 R /Count 2 >>",
    );
    push_object(
        &mut out,
        &mut offsets,
        "<< /Title (Chapter 1) /Parent 6 0 R /Next 10 0 R /First 8 0 R /Last 8 0 R \
         /Count 1 /Dest [3 0 R /Fit] >>",
    );
    push_object(
        &mut out,
        &mut offsets,
        "<< /Title (Section 1.1) /Parent 7 0 R /Dest [4 0 R /Fit] >>",
    );
    push_object(&mut out, &mut offsets, "<< /S /GoTo /D [5 0 R /Fit] >>");
    push_object(
        &mut out,
        &mut offsets,
        "<< /Title (Chapter 2) /Parent 6 0 R /Prev 7 0 R /A 9 0 R >>",
    );

    let xref_offset = out.len();
    out.extend(format!("xref\n0 {}\n", offsets.len()).into_bytes());
    out.extend(b"0000000000 65535 f \n");
    for &offset in &offsets[1..] {
        out.extend(format!("{offset:010} 00000 n \n").into_bytes());
    }
    out.extend(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF",
            offsets.len(),
            xref_offset
        )
        .into_bytes(),
    );

    out
}

pub(crate) fn pdfium_dll_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor/pdfium/bin/pdfium.dll")
}

pub(crate) fn write_fixture(bytes: &[u8]) -> tempfile::NamedTempFile {
    let mut file = tempfile::NamedTempFile::new().expect("temp file");
    file.write_all(bytes).expect("write fixture");
    file
}
