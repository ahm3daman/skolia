//! Pdfium: drawing pages, writing invisible words, searching. All places are in points on the page
//! as it is shown, from its bottom left, unless said otherwise.

use std::os::raw::{c_int, c_ulong, c_void};

use pdfium_render::prelude::*;

use crate::ocr::Line;
use crate::Fallible;

const GREY: c_int = 1;
const INVISIBLE: c_int = 3;

#[derive(Clone)]
pub struct Grey {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

impl Grey {
    /// A quarter turn clockwise.
    pub fn turned(&self) -> Grey {
        let (w, h) = (self.width, self.height);
        let pixels = (0..w * h).map(|i| self.pixels[(h - 1 - i % h) * w + i / h]);
        Grey {
            width: h,
            height: w,
            pixels: pixels.collect(),
        }
    }
}

/// The box round `rect` (left, bottom, right, top) once turned anticlockwise about `centre`.
pub fn tilted(rect: [f64; 4], degrees: f64, centre: (f64, f64)) -> [f64; 4] {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let mut out = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for (x, y) in [(0, 1), (0, 3), (2, 1), (2, 3)].map(|(i, j)| (rect[i], rect[j])) {
        let (dx, dy) = (x - centre.0, y - centre.1);
        let (x, y) = (
            centre.0 + dx * cos - dy * sin,
            centre.1 + dx * sin + dy * cos,
        );
        out = [out[0].min(x), out[1].min(y), out[2].max(x), out[3].max(y)];
    }
    out
}

pub struct Pdf(Pdfium);

impl Pdf {
    pub fn load() -> Fallible<Pdf> {
        let dll = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../vendor/pdfium/bin/pdfium.dll"
        );
        Ok(Pdf(Pdfium::new(Pdfium::bind_to_library(dll)?)))
    }

    pub fn open<'a>(&'a self, bytes: &'a [u8]) -> Fallible<Doc<'a>> {
        let b = self.0.bindings();
        // SAFETY: checked for null; `bytes` outlives the document (see the lifetime).
        let raw = unsafe { b.FPDF_LoadMemDocument64(bytes, None) };
        (!raw.is_null())
            .then_some(Doc { b, raw })
            .ok_or("cannot open".into())
    }

    pub fn new_doc(&self) -> Fallible<Doc<'_>> {
        let b = self.0.bindings();
        let raw = unsafe { b.FPDF_CreateNewDocument() };
        Ok(Doc { b, raw })
    }
}

pub struct Doc<'a> {
    b: &'a dyn PdfiumLibraryBindings,
    raw: FPDF_DOCUMENT,
}

impl Drop for Doc<'_> {
    fn drop(&mut self) {
        unsafe { self.b.FPDF_CloseDocument(self.raw) }
    }
}

#[repr(C)]
struct Sink {
    base: FPDF_FILEWRITE,
    bytes: Vec<u8>,
}

unsafe extern "C" fn write_block(
    this: *mut FPDF_FILEWRITE,
    data: *const c_void,
    size: c_ulong,
) -> c_int {
    if size > 0 {
        let sink = &mut *this.cast::<Sink>();
        sink.bytes
            .extend_from_slice(std::slice::from_raw_parts(data.cast::<u8>(), size as usize));
    }
    1
}

// SAFETY for all below: handles are checked or used at once, on the one thread that made them.
impl<'a> Doc<'a> {
    pub fn pages(&self) -> usize {
        unsafe { self.b.FPDF_GetPageCount(self.raw) as usize }
    }

    pub fn page(&self, index: usize) -> Fallible<Page<'a>> {
        let raw = unsafe { self.b.FPDF_LoadPage(self.raw, index as c_int) };
        if raw.is_null() {
            return Err("no such page".into());
        }
        let text = unsafe { self.b.FPDFText_LoadPage(raw) };
        Ok(Page {
            b: self.b,
            doc: self.raw,
            raw,
            text,
        })
    }

    pub fn new_page(&self, width: f64, height: f64) -> Fallible<Page<'a>> {
        let raw = unsafe { self.b.FPDFPage_New(self.raw, 0, width, height) };
        let text = unsafe { self.b.FPDFText_LoadPage(raw) };
        Ok(Page {
            b: self.b,
            doc: self.raw,
            raw,
            text,
        })
    }

    pub fn import(&self, from: &Doc) -> Fallible<()> {
        let pages = format!("1-{}", from.pages());
        let at = self.pages() as c_int;
        let done = unsafe { self.b.FPDF_ImportPages(self.raw, from.raw, &pages, at) };
        self.b
            .is_true(done)
            .then_some(())
            .ok_or("import failed".into())
    }

    pub fn save(&self) -> Fallible<Vec<u8>> {
        let mut sink = Sink {
            base: FPDF_FILEWRITE {
                version: 1,
                WriteBlock: Some(write_block),
            },
            bytes: Vec::new(),
        };
        let done = unsafe { self.b.FPDF_SaveAsCopy(self.raw, (&raw mut sink).cast(), 0) };
        self.b
            .is_true(done)
            .then_some(sink.bytes)
            .ok_or("save failed".into())
    }
}

pub struct Font<'a> {
    b: &'a dyn PdfiumLibraryBindings,
    raw: FPDF_FONT,
    glyphless: bool,
}

/// Every code is its own UTF-16 unit, as Tesseract's PDFs have it.
const TO_UNICODE: &str = "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n\
/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <FFFF>\n\
endcodespacerange\n1 beginbfrange\n<0000> <FFFF> <0000>\nendbfrange\nendcmap\n\
CMapName currentdict /CMap defineresource pop\nend\nend\n";

impl<'a> Font<'a> {
    pub fn load(doc: &Doc<'a>, name: &str) -> Fallible<Font<'a>> {
        let raw = if name == "glyphless" {
            // Tesseract's: one empty glyph, 572 bytes (Apache 2.0).
            let path = concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../vendor/tesseract/tessdata/pdf.ttf"
            );
            let ttf = std::fs::read(path)?;
            let glyphs: Vec<u8> = [0, 1].repeat(1 << 16);
            unsafe {
                doc.b.FPDFText_LoadCidType2Font(
                    doc.raw,
                    ttf.as_ptr(),
                    ttf.len() as u32,
                    TO_UNICODE,
                    glyphs.as_ptr(),
                    glyphs.len() as u32,
                )
            }
        } else {
            unsafe { doc.b.FPDFText_LoadStandardFont(doc.raw, "Helvetica") }
        };
        if raw.is_null() {
            return Err("cannot load the font".into());
        }
        Ok(Font {
            b: doc.b,
            raw,
            glyphless: name == "glyphless",
        })
    }

    fn width(&self, c: char) -> f64 {
        // Every glyph of the empty font is as wide; Pdfium only knows it for Latin-1.
        let (c, units) = if self.glyphless {
            ('n', c.len_utf16())
        } else {
            (c, 1)
        };
        let mut width = 0.0;
        unsafe {
            self.b
                .FPDFFont_GetGlyphWidth(self.raw, c as u32, 1.0, &mut width)
        };
        width as f64 * units as f64
    }
}

impl Drop for Font<'_> {
    fn drop(&mut self) {
        unsafe { self.b.FPDFFont_Close(self.raw) }
    }
}

pub struct Page<'a> {
    b: &'a dyn PdfiumLibraryBindings,
    doc: FPDF_DOCUMENT,
    raw: FPDF_PAGE,
    text: FPDF_TEXTPAGE,
}

impl Drop for Page<'_> {
    fn drop(&mut self) {
        unsafe {
            self.b.FPDFText_ClosePage(self.text);
            self.b.FPDF_ClosePage(self.raw);
        }
    }
}

impl Page<'_> {
    /// Width and height as shown.
    fn size(&self) -> (f64, f64) {
        unsafe {
            (
                self.b.FPDF_GetPageWidthF(self.raw) as f64,
                self.b.FPDF_GetPageHeightF(self.raw) as f64,
            )
        }
    }

    pub fn set_rotation(&self, quarters: c_int) {
        unsafe { self.b.FPDFPage_SetRotation(self.raw, quarters) }
    }

    /// From shown to the page's own space. Boxes not starting at 0, 0 are left out of the spike.
    fn to_page(&self, (x, y): (f64, f64)) -> (f64, f64) {
        let (w, h) = self.size();
        match unsafe { self.b.FPDFPage_GetRotation(self.raw) } {
            1 => (h - y, x),
            2 => (w - x, h - y),
            3 => (y, w - x),
            _ => (x, y),
        }
    }

    fn to_shown(&self, (x, y): (f64, f64)) -> (f64, f64) {
        let (w, h) = self.size();
        match unsafe { self.b.FPDFPage_GetRotation(self.raw) } {
            1 => (y, h - x),
            2 => (w - x, h - y),
            3 => (w - y, x),
            _ => (x, y),
        }
    }

    pub fn render(&self, dpi: f32) -> Grey {
        let (w, h) = self.size();
        let px = |points: f64| (points * dpi as f64 / 72.0).round() as usize;
        let (width, height) = (px(w), px(h));
        let (cw, ch) = (width as c_int, height as c_int);
        unsafe {
            let bitmap = self
                .b
                .FPDFBitmap_CreateEx(cw, ch, GREY, std::ptr::null_mut(), 0);
            self.b
                .FPDFBitmap_FillRect(bitmap, 0, 0, cw, ch, 0xFFFF_FFFF);
            self.b
                .FPDF_RenderPageBitmap(bitmap, self.raw, 0, 0, cw, ch, 0, 1);
            let stride = self.b.FPDFBitmap_GetStride(bitmap) as usize;
            let data = self.b.FPDFBitmap_GetBuffer(bitmap).cast::<u8>();
            let data = std::slice::from_raw_parts(data, stride * height);
            let pixels = data
                .chunks_exact(stride)
                .flat_map(|row| &row[..width])
                .copied()
                .collect();
            self.b.FPDFBitmap_Destroy(bitmap);
            Grey {
                width,
                height,
                pixels,
            }
        }
    }

    /// One text object a word: as wide as the word was read, as high as its line.
    /// Returns how many words were written.
    pub fn write_line(
        &self,
        font: &Font,
        line: &Line,
        angle: f64,
        picture: &Grey,
        dpi: f32,
    ) -> Fallible<usize> {
        let top = line.words.iter().map(|w| w.1[1]).fold(f64::MAX, f64::min);
        let bottom = line.words.iter().map(|w| w.1[3]).fold(f64::MIN, f64::max);
        let points = 72.0 / dpi as f64;
        let (cx, cy) = (picture.width as f64 / 2.0, picture.height as f64 / 2.0);
        let (sin, cos) = angle.to_radians().sin_cos();
        // The boxes are for the picture turned back by `angle`; turn them with the text again.
        let place = |x: f64, y: f64| {
            let (dx, dy) = (x - cx, y - cy);
            let (x, y) = (cx + dx * cos - dy * sin, cy + dx * sin + dy * cos);
            self.to_page((x * points, (picture.height as f64 - y) * points))
        };
        let mut written = 0;
        for (word, rect) in &line.words {
            let natural: f64 = word.chars().map(|c| font.width(c)).sum();
            if natural <= 0.0 {
                continue;
            }
            // Baseline where the line's box ends: a glyphless letter reaches from there up one size.
            let (start, end, up) = (
                place(rect[0], bottom),
                place(rect[2], bottom),
                place(rect[0], top),
            );
            let units: Vec<u16> = word.encode_utf16().chain([0]).collect();
            let matrix = FS_MATRIX {
                a: ((end.0 - start.0) / natural) as f32,
                b: ((end.1 - start.1) / natural) as f32,
                c: (up.0 - start.0) as f32,
                d: (up.1 - start.1) as f32,
                e: start.0 as f32,
                f: start.1 as f32,
            };
            unsafe {
                let object = self.b.FPDFPageObj_CreateTextObj(self.doc, font.raw, 1.0);
                // `SetText` looks letters up in the font and loses those outside Latin-1; codes stay.
                let set = if font.glyphless {
                    let codes: Vec<u32> = word.encode_utf16().map(u32::from).collect();
                    self.b
                        .FPDFText_SetCharcodes(object, codes.as_ptr(), codes.len() as _)
                } else {
                    self.b
                        .FPDFText_SetText(object, units.as_ptr() as FPDF_WIDESTRING)
                };
                let set = self.b.is_true(set);
                self.b.FPDFTextObj_SetTextRenderMode(object, INVISIBLE);
                self.b.FPDFPageObj_SetMatrix(object, &matrix);
                self.b.FPDFPage_InsertObject(self.raw, object);
                if !set {
                    return Err(format!("could not write {word}").into());
                }
            }
            written += 1;
        }
        Ok(written)
    }

    pub fn generate(&self) -> Fallible<()> {
        let done = unsafe { self.b.FPDFPage_GenerateContent(self.raw) };
        self.b
            .is_true(done)
            .then_some(())
            .ok_or("no content made".into())
    }

    pub fn count_chars(&self) -> usize {
        unsafe { self.b.FPDFText_CountChars(self.text).max(0) as usize }
    }

    fn char(&self, i: usize) -> char {
        char::from_u32(unsafe { self.b.FPDFText_GetUnicode(self.text, i as c_int) }).unwrap_or('?')
    }

    pub fn text(&self) -> String {
        let count = self.count_chars();
        let mut units = vec![0u16; count * 2 + 1];
        let n = unsafe {
            self.b
                .FPDFText_GetText(self.text, 0, count as c_int, units.as_mut_ptr())
        };
        String::from_utf16_lossy(&units[..(n.max(1) - 1) as usize])
    }

    /// Each word (letters and digits only) with the box round its ink.
    pub fn words(&self) -> Vec<(String, [f64; 4])> {
        let mut out: Vec<(String, [f64; 4])> = Vec::new();
        let mut open = false;
        for i in 0..self.count_chars() {
            let c = self.char(i);
            if !c.is_alphanumeric() {
                open = false;
                continue;
            }
            let (mut l, mut r, mut b, mut t) = (0.0, 0.0, 0.0, 0.0);
            unsafe {
                self.b
                    .FPDFText_GetCharBox(self.text, i as c_int, &mut l, &mut r, &mut b, &mut t)
            };
            if !open {
                out.push((String::new(), [f64::MAX, f64::MAX, f64::MIN, f64::MIN]));
                open = true;
            }
            if let Some((word, rect)) = out.last_mut() {
                word.push(c);
                *rect = [
                    rect[0].min(l),
                    rect[1].min(b),
                    rect[2].max(r),
                    rect[3].max(t),
                ];
            }
        }
        out
    }

    /// Where Pdfium's search finds `what`: the box round each hit.
    pub fn find(&self, what: &str, whole_word: bool) -> Vec<[f64; 4]> {
        let units: Vec<u16> = what.encode_utf16().chain([0]).collect();
        let mut hits = Vec::new();
        unsafe {
            let flags = 1 | if whole_word { 2 } else { 0 };
            let search =
                self.b
                    .FPDFText_FindStart(self.text, units.as_ptr() as FPDF_WIDESTRING, flags, 0);
            while self.b.is_true(self.b.FPDFText_FindNext(search)) {
                let first = self.b.FPDFText_GetSchResultIndex(search);
                let count = self.b.FPDFText_GetSchCount(search);
                let mut whole = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
                for i in 0..self.b.FPDFText_CountRects(self.text, first, count) {
                    let (mut l, mut t, mut r, mut b) = (0.0, 0.0, 0.0, 0.0);
                    self.b
                        .FPDFText_GetRect(self.text, i, &mut l, &mut t, &mut r, &mut b);
                    for corner in [(l, b), (r, t)] {
                        let (x, y) = self.to_shown(corner);
                        whole = [
                            whole[0].min(x),
                            whole[1].min(y),
                            whole[2].max(x),
                            whole[3].max(y),
                        ];
                    }
                }
                hits.push(whole);
            }
            self.b.FPDFText_FindClose(search);
        }
        hits
    }
}
