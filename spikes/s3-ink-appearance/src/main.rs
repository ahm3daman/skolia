//! S3 spike: can ink that follows pen pressure, and a marker that keeps the text under it dark,
//! be saved in an appearance stream of our own? Throwaway; see docs/spikes/s3-ink-appearance.md.
//!
//! Run from the repository root:
//! `cargo run --manifest-path spikes/s3-ink-appearance/Cargo.toml --target-dir target/spikes -- <out dir>`

use std::os::raw::{c_int, c_ulong, c_void};
use std::path::{Path, PathBuf};

use pdfium_render::prelude::*;

mod thin;

const INK: c_int = 15; // FPDF_ANNOT_INK
const COLOR: u32 = 0; // FPDFANNOT_COLORTYPE_Color
const WINDING: c_int = 2; // FPDF_FILLMODE_WINDING
const PRINT: c_int = 4; // FPDF_ANNOT_FLAG_PRINT
const WITH_ANNOTATIONS: c_int = 0x01; // FPDF_ANNOT
const SCALE: f32 = 3.0;

/// A pen sample: where, and how wide the line is there.
type Sample = (f32, f32, f32);

struct Stroke {
    samples: Vec<Sample>,
    rgba: [u32; 4],
    blend: &'static str,
}

/// A wavy line whose width grows with `pressure` (0 to 1 along it).
fn wave((x, y): (f32, f32), length: f32, rise: f32, steps: usize, widest: f32) -> Vec<Sample> {
    (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            let pressure = (t * std::f32::consts::PI).sin();
            (
                x + length * t,
                y + rise * (t * 18.0).sin(),
                0.4 + widest * pressure,
            )
        })
        .collect()
}

/// Whether sample `i` needs a circle: the ends, and any bend where the straight side of a
/// triangle would fall more than 0.05 pt inside the round edge. Elsewhere the triangle does.
fn bends(samples: &[Sample], i: usize) -> bool {
    if i == 0 || i + 1 == samples.len() {
        return true;
    }
    let heading = |a: Sample, b: Sample| (b.1 - a.1).atan2(b.0 - a.0);
    let turn = heading(samples[i], samples[i + 1]) - heading(samples[i - 1], samples[i]);
    // The shorter way round.
    let turn = turn.sin().atan2(turn.cos());
    samples[i].2 / 2.0 * (1.0 - (turn / 2.0).cos()) > 0.05
}

/// Adds the stroke's outline to a new path: a four-sided piece between neighbouring samples, and
/// at each sample a circle where `round` says or a triangle on the outer side of the bend. All
/// turn the same way, so one non-zero fill paints their union once.
unsafe fn outline(
    b: &dyn PdfiumLibraryBindings,
    samples: &[Sample],
    round: impl Fn(usize) -> bool,
) -> FPDF_PAGEOBJECT {
    const K: f32 = 0.552_284_8;
    unsafe {
        let path = b.FPDFPageObj_CreateNewPath(samples[0].0, samples[0].1);
        for (i, &(x, y, w)) in samples.iter().enumerate() {
            let r = w / 2.0;
            if !round(i) {
                // `round` is true at both ends, so there is a neighbour on each side.
                let normal = |a: Sample, c: Sample| {
                    let length = (c.0 - a.0).hypot(c.1 - a.1).max(f32::EPSILON);
                    (-(c.1 - a.1) / length * r, (c.0 - a.0) / length * r)
                };
                let (into, onward) = (
                    normal(samples[i - 1], samples[i]),
                    normal(samples[i], samples[i + 1]),
                );
                let (first, second) = if into.0 * onward.1 - into.1 * onward.0 > 0.0 {
                    ((-into.0, -into.1), (-onward.0, -onward.1))
                } else {
                    (onward, into)
                };
                b.FPDFPath_MoveTo(path, x, y);
                b.FPDFPath_LineTo(path, x + first.0, y + first.1);
                b.FPDFPath_LineTo(path, x + second.0, y + second.1);
                b.FPDFPath_Close(path);
                continue;
            }
            let k = K * r;
            b.FPDFPath_MoveTo(path, x + r, y);
            b.FPDFPath_BezierTo(path, x + r, y + k, x + k, y + r, x, y + r);
            b.FPDFPath_BezierTo(path, x - k, y + r, x - r, y + k, x - r, y);
            b.FPDFPath_BezierTo(path, x - r, y - k, x - k, y - r, x, y - r);
            b.FPDFPath_BezierTo(path, x + k, y - r, x + r, y - k, x + r, y);
            b.FPDFPath_Close(path);
        }
        for pair in samples.windows(2) {
            let ((x0, y0, w0), (x1, y1, w1)) = (pair[0], pair[1]);
            let length = (x1 - x0).hypot(y1 - y0);
            if length == 0.0 {
                continue;
            }
            let (nx, ny) = (-(y1 - y0) / length / 2.0, (x1 - x0) / length / 2.0);
            b.FPDFPath_MoveTo(path, x0 - nx * w0, y0 - ny * w0);
            b.FPDFPath_LineTo(path, x1 - nx * w1, y1 - ny * w1);
            b.FPDFPath_LineTo(path, x1 + nx * w1, y1 + ny * w1);
            b.FPDFPath_LineTo(path, x0 + nx * w0, y0 + ny * w0);
            b.FPDFPath_Close(path);
        }
        path
    }
}

/// Writes one Ink annotation: the dictionary entries other editors read, then our drawing.
unsafe fn add_ink(
    b: &dyn PdfiumLibraryBindings,
    page: FPDF_PAGE,
    stroke: &Stroke,
    every_joint: bool,
) {
    unsafe {
        let annot = b.FPDFPage_CreateAnnot(page, INK);
        assert!(!annot.is_null(), "no annotation");
        let [r, g, bl, a] = stroke.rgba;
        let widest = stroke.samples.iter().fold(0.0f32, |m, s| m.max(s.2));
        let mut rect = FS_RECTF {
            left: f32::MAX,
            top: f32::MIN,
            right: f32::MIN,
            bottom: f32::MAX,
        };
        for &(x, y, w) in &stroke.samples {
            rect.left = rect.left.min(x - w / 2.0);
            rect.right = rect.right.max(x + w / 2.0);
            rect.bottom = rect.bottom.min(y - w / 2.0);
            rect.top = rect.top.max(y + w / 2.0);
        }
        // Colour, box and width come before the drawing: setting them may drop an appearance.
        b.FPDFAnnot_SetColor(annot, COLOR, r, g, bl, a);
        b.FPDFAnnot_SetRect(annot, &rect);
        b.FPDFAnnot_SetBorder(annot, 0.0, 0.0, widest);
        b.FPDFAnnot_SetFlags(annot, PRINT);
        let line: Vec<FS_POINTF> = stroke
            .samples
            .iter()
            .map(|&(x, y, _)| FS_POINTF { x, y })
            .collect();
        assert!(b.FPDFAnnot_AddInkStroke(annot, line.as_ptr(), line.len() as _) >= 0);

        // A pen often reports one spot twice, which would leave the joint there with no heading.
        let mut samples: Vec<Sample> = Vec::new();
        for &(x, y, w) in &stroke.samples {
            match samples.last_mut() {
                Some(last) if (last.0, last.1) == (x, y) => last.2 = last.2.max(w),
                _ => samples.push((x, y, w)),
            }
        }
        let path = outline(b, &samples, |i| every_joint || bends(&samples, i));
        b.FPDFPageObj_SetFillColor(path, r, g, bl, a);
        b.FPDFPageObj_SetBlendMode(path, stroke.blend);
        b.FPDFPath_SetDrawMode(path, WINDING, 0);
        assert!(
            b.is_true(b.FPDFAnnot_AppendObject(annot, path)),
            "not drawn"
        );
        b.FPDFPage_CloseAnnot(annot);
    }
}

/// The same marker through `FPDFAnnot_SetAP`, for comparison: what blend does it get?
unsafe fn add_by_set_ap(b: &dyn PdfiumLibraryBindings, page: FPDF_PAGE, rect: FS_RECTF) {
    unsafe {
        let annot = b.FPDFPage_CreateAnnot(page, INK);
        b.FPDFAnnot_SetColor(annot, COLOR, 255, 230, 0, 110);
        b.FPDFAnnot_SetRect(annot, &rect);
        let stream = format!(
            "/GS gs 1 0.9 0 rg {} {} {} {} re f",
            rect.left,
            rect.bottom,
            rect.right - rect.left,
            rect.top - rect.bottom
        );
        let wide: Vec<u16> = stream.encode_utf16().chain([0]).collect();
        assert!(b.is_true(b.FPDFAnnot_SetAP(annot, 0, wide.as_ptr() as FPDF_WIDESTRING)));
        b.FPDFPage_CloseAnnot(annot);
    }
}

/// Draws the first page as a reader would, to RGBA at `SCALE`.
unsafe fn draw(b: &dyn PdfiumLibraryBindings, page: FPDF_PAGE) -> (usize, Vec<u8>) {
    unsafe {
        let width = (b.FPDF_GetPageWidthF(page) * SCALE) as c_int;
        let height = (b.FPDF_GetPageHeightF(page) * SCALE) as c_int;
        let bitmap = b.FPDFBitmap_Create(width, height, 0);
        b.FPDFBitmap_FillRect(bitmap, 0, 0, width, height, 0xFFFF_FFFF);
        b.FPDF_RenderPageBitmap(bitmap, page, 0, 0, width, height, 0, WITH_ANNOTATIONS);
        let stride = b.FPDFBitmap_GetStride(bitmap) as usize;
        let data = std::slice::from_raw_parts(
            b.FPDFBitmap_GetBuffer(bitmap).cast::<u8>(),
            stride * height as usize,
        )
        .to_vec();
        b.FPDFBitmap_Destroy(bitmap);
        (stride, data)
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
    unsafe {
        let sink = &mut *this.cast::<Sink>();
        sink.bytes
            .extend_from_slice(std::slice::from_raw_parts(data.cast(), size as usize));
    }
    1
}

/// Opens `pdf`, runs `change` on its first page, and returns the saved bytes.
unsafe fn rewrite(
    b: &dyn PdfiumLibraryBindings,
    pdf: &[u8],
    change: impl FnOnce(FPDF_PAGE),
) -> Vec<u8> {
    unsafe {
        let document = b.FPDF_LoadMemDocument64(pdf, None);
        assert!(!document.is_null(), "did not open");
        let page = b.FPDF_LoadPage(document, 0);
        change(page);
        b.FPDF_ClosePage(page);
        let mut sink = Sink {
            base: FPDF_FILEWRITE {
                version: 1,
                WriteBlock: Some(write_block),
            },
            bytes: Vec::new(),
        };
        assert!(b.is_true(b.FPDF_SaveAsCopy(document, (&raw mut sink).cast(), 0)));
        b.FPDF_CloseDocument(document);
        sink.bytes
    }
}

/// The appearance stream of annotation `index` on the first page, as Pdfium reads it.
unsafe fn appearance(b: &dyn PdfiumLibraryBindings, page: FPDF_PAGE, index: c_int) -> String {
    unsafe {
        let annot = b.FPDFPage_GetAnnot(page, index);
        let size = b.FPDFAnnot_GetAP(annot, 0, std::ptr::null_mut(), 0);
        let mut buffer = vec![0u16; size as usize / 2];
        b.FPDFAnnot_GetAP(annot, 0, buffer.as_mut_ptr(), size);
        b.FPDFPage_CloseAnnot(annot);
        String::from_utf16_lossy(&buffer)
            .trim_end_matches('\0')
            .to_string()
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out = PathBuf::from(std::env::args().nth(1).ok_or("give an output folder")?);
    std::fs::create_dir_all(&out)?;
    let pdfium = Pdfium::new(Pdfium::bind_to_library(
        root.join("vendor/pdfium/bin/pdfium.dll"),
    )?);
    let b = pdfium.bindings();

    // A pressure pen stroke in the white space, a marker over two lines of text that doubles
    // back over itself, and a see-through pen line across another, without the blend.
    let marker = |y: f32| -> Vec<Sample> {
        [(70.0, y), (330.0, y + 2.0), (200.0, y), (260.0, y + 1.0)]
            .iter()
            .map(|&(x, y)| (x, y, 13.0))
            .collect()
    };
    let strokes = [
        Stroke {
            samples: wave((80.0, 250.0), 400.0, 25.0, 300, 9.0),
            rgba: [20, 60, 180, 255],
            blend: "Normal",
        },
        Stroke {
            samples: marker(697.0),
            rgba: [255, 230, 0, 255],
            blend: "Multiply",
        },
        Stroke {
            samples: marker(670.5),
            rgba: [255, 230, 0, 110],
            blend: "Multiply",
        },
        Stroke {
            samples: marker(644.0),
            rgba: [255, 230, 0, 110],
            blend: "Normal",
        },
    ];

    let plain = std::fs::read(root.join("tests/corpus/plain.pdf"))?;
    // SAFETY (all below): one thread, live handles, buffers that outlive the calls.
    unsafe {
        let saved = rewrite(b, &plain, |page| {
            for stroke in &strokes {
                add_ink(b, page, stroke, false);
            }
            add_by_set_ap(
                b,
                page,
                FS_RECTF {
                    left: 70.0,
                    bottom: 612.0,
                    right: 330.0,
                    top: 625.0,
                },
            );
        });
        std::fs::write(out.join("ink.pdf"), &saved)?;
        println!("plain {} bytes, with ink {}", plain.len(), saved.len());
        let text = String::from_utf8_lossy(&saved);
        for entry in [
            "/InkList",
            "/ExtGState",
            "/BM /Multiply",
            "/BM/Multiply",
            "/Resources",
        ] {
            println!("{entry}: {}", text.matches(entry).count());
        }

        // A later save draws the page again (a highlight does): is our drawing left alone, and
        // does it keep what it shows?
        let mut before = Vec::new();
        let mut after = Vec::new();
        let again = rewrite(b, &saved, |page| {
            before = (0..strokes.len() as c_int)
                .map(|i| appearance(b, page, i))
                .collect();
            let (stride, pixels) = draw(b, page);
            let height = b.FPDF_GetPageHeightF(page);
            let at = |x: f32, y: f32| {
                let i = ((height - y) * SCALE) as usize * stride + (x * SCALE) as usize * 4;
                [pixels[i + 2], pixels[i + 1], pixels[i]]
            };
            for (name, y) in [
                ("opaque multiply", 697.0),
                ("see-through multiply", 670.5),
                ("see-through normal", 644.0),
                ("SetAP", 618.5),
            ] {
                // The darkest point along the marked line is its lettering.
                let darkest = (80..300)
                    .flat_map(|x| (-12..12).map(move |dy| (x as f32, y + dy as f32 / 3.0)))
                    .map(|(x, y)| at(x, y))
                    .min_by_key(|p| p.iter().map(|&c| u32::from(c)).sum::<u32>());
                println!(
                    "{name}: ground {:?}, doubled {:?}, darkest {:?}",
                    at(340.0 - 20.0, y + 5.0),
                    at(230.0, y + 5.0),
                    darkest.unwrap_or_default()
                );
            }
            // The pen line's height across it, near an end and in the middle.
            for x in [95.0f32, 280.0, 465.0] {
                let column = (x * SCALE) as usize * 4;
                let inked = pixels
                    .chunks(stride)
                    .skip(((height - 300.0) * SCALE) as usize)
                    .take((100.0 * SCALE) as usize)
                    .filter(|row| row[column + 2] < 200 && row[column] > 100)
                    .count();
                println!("pen at x {x}: {:.1} pt tall", inked as f32 / SCALE);
            }
        });
        rewrite(b, &again, |page| {
            after = (0..strokes.len() as c_int)
                .map(|i| appearance(b, page, i))
                .collect();
        });
        println!("appearance unchanged by a later save: {}", before == after);
        println!("marker stream starts: {:.160}", before[2]);
        rewrite(b, &saved, |page| {
            println!(
                "SetAP stream: {}",
                appearance(b, page, strokes.len() as c_int)
            );
        });

        // Setting the line width of a finished annotation: what is left of the drawing?
        rewrite(b, &saved, |page| {
            let annot = b.FPDFPage_GetAnnot(page, 0);
            b.FPDFAnnot_SetBorder(annot, 0.0, 0.0, 5.0);
            b.FPDFPage_CloseAnnot(annot);
            println!(
                "appearance after SetBorder: {} chars",
                appearance(b, page, 0).len()
            );
        });

        // Another program's ink with no appearance of its own: does drawing the page add one?
        let foreign = std::fs::read(root.join("tests/corpus/foreign_ink.pdf"))?;
        let stripped = rewrite(b, &foreign, |page| {
            let annot = b.FPDFPage_GetAnnot(page, 0);
            b.FPDFAnnot_SetAP(annot, 0, std::ptr::null());
            b.FPDFPage_CloseAnnot(annot);
        });
        let drawn = rewrite(b, &stripped, |page| {
            println!(
                "stripped ink, appearance: {} chars",
                appearance(b, page, 0).len()
            );
            draw(b, page);
        });
        rewrite(b, &drawn, |page| {
            println!(
                "after a draw and save: {} chars",
                appearance(b, page, 0).len()
            );
        });
        rewrite(b, &foreign, |page| {
            let was = appearance(b, page, 0);
            draw(b, page);
            println!(
                "other program's own appearance kept: {}",
                was == appearance(b, page, 0)
            );
        });

        // How much a long stroke costs: 1000 samples, about four seconds of writing.
        let long = Stroke {
            samples: wave((80.0, 200.0), 400.0, 40.0, 999, 3.0),
            rgba: [0, 0, 0, 255],
            blend: "Normal",
        };
        let twice = Stroke {
            samples: long.samples.iter().flat_map(|&s| [s, s]).collect(),
            ..long
        };
        let [once, doubled] = [&long, &twice].map(|stroke| {
            let pdf = rewrite(b, &plain, |page| add_ink(b, page, stroke, false));
            let mut stream = String::new();
            rewrite(b, &pdf, |page| stream = appearance(b, page, 0));
            stream
        });
        println!(
            "every sample given twice draws the same: {}",
            once == doubled
        );
        for every_joint in [true, false] {
            let bigger = rewrite(b, &plain, |page| add_ink(b, page, &long, every_joint));
            println!(
                "1000 samples add {} bytes (a circle at every sample: {every_joint})",
                bigger.len() - plain.len()
            );
        }

        thin::measure(b, &plain, &out)?;
    }
    Ok(())
}
