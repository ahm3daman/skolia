//! An ink annotation's name, strokes and drawing: its outline appended as one filled path, so
//! that the width can follow the pen and a marker can blend (ADR-0009).

use std::os::raw::c_int;

use pdfium_render::prelude::*;

use crate::annots::{InkStroke, Piece};

/// `FPDF_FILLMODE_WINDING`: the non-zero rule.
const WINDING: c_int = 2;
/// How far a Bezier's handles reach for a quarter circle, as a share of the radius.
const ARC: f32 = 0.552_284_8;

/// Gives the new ink annotation `annot` its name, line width, `/InkList` and drawing.
///
/// # Safety
/// `annot` must be a live annotation of `bindings`' library, used on this thread only.
pub(super) unsafe fn draw(
    bindings: &dyn PdfiumLibraryBindings,
    annot: FPDF_ANNOTATION,
    stroke: &InkStroke,
) -> bool {
    let points: Vec<FS_POINTF> = stroke
        .line
        .iter()
        .map(|&(x, y)| FS_POINTF { x, y })
        .collect();
    // SAFETY: `annot` is live (see above) and `points` outlives the call that reads it. In this
    // order: setting the border of an annotation that has a drawing removes the drawing.
    unsafe {
        bindings.is_true(bindings.FPDFAnnot_SetBorder(annot, 0.0, 0.0, stroke.width))
            && bindings.is_true(bindings.FPDFAnnot_SetStringValue_str(annot, "NM", &stroke.id))
            && bindings.FPDFAnnot_AddInkStroke(annot, points.as_ptr(), points.len() as _) >= 0
            && append(bindings, annot, stroke)
    }
}

/// # Safety
/// As for [`draw`].
unsafe fn append(
    bindings: &dyn PdfiumLibraryBindings,
    annot: FPDF_ANNOTATION,
    stroke: &InkStroke,
) -> bool {
    // SAFETY: `path` is checked for null and used only until `annot` takes it over, or until it
    // is destroyed here.
    unsafe {
        let path = bindings.FPDFPageObj_CreateNewPath(0.0, 0.0);
        if path.is_null() {
            return false;
        }
        for piece in &stroke.outline {
            match piece {
                Piece::Polygon(corners) => {
                    for (i, &(x, y)) in corners.iter().enumerate() {
                        if i == 0 {
                            bindings.FPDFPath_MoveTo(path, x, y);
                        } else {
                            bindings.FPDFPath_LineTo(path, x, y);
                        }
                    }
                }
                &Piece::Circle {
                    center: (x, y),
                    radius: r,
                } => {
                    let k = ARC * r;
                    bindings.FPDFPath_MoveTo(path, x + r, y);
                    bindings.FPDFPath_BezierTo(path, x + r, y + k, x + k, y + r, x, y + r);
                    bindings.FPDFPath_BezierTo(path, x - k, y + r, x - r, y + k, x - r, y);
                    bindings.FPDFPath_BezierTo(path, x - r, y - k, x - k, y - r, x, y - r);
                    bindings.FPDFPath_BezierTo(path, x + k, y - r, x + r, y - k, x + r, y);
                }
            }
            bindings.FPDFPath_Close(path);
        }
        let [r, g, b] = stroke.color.map(u32::from);
        let alpha = (stroke.opacity * 255.0).round() as u32;
        let blend = if stroke.multiply {
            "Multiply"
        } else {
            "Normal"
        };
        bindings.FPDFPageObj_SetBlendMode(path, blend);
        let done = bindings.is_true(bindings.FPDFPageObj_SetFillColor(path, r, g, b, alpha))
            && bindings.is_true(bindings.FPDFPath_SetDrawMode(path, WINDING, 0))
            && bindings.is_true(bindings.FPDFAnnot_AppendObject(annot, path));
        if !done {
            bindings.FPDFPageObj_Destroy(path);
        }
        done
    }
}
