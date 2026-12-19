# ADR-0001: Technology stack

Status: accepted (pen input confirmed by spike S1, see ADR-0002; annotation writing confirmed by spike S2, see ADR-0003)

## Context
Local, native Windows PDF reader with pen input, notes, OCR and an offline equation model. Author knows Rust is the target; wants fast startup, low memory, no web runtime.

## Options considered
- egui/eframe + Pdfium: fast to build, immediate-mode suits custom canvas (ink, overlays); weaker native look; pen pressure may need raw Windows messages.
- Tauri (web UI): rich UI, but web runtime and slower ink; rejected (wants fully native).
- Slint / iced: less mature for custom canvas and docking at the time of writing.
- Pdfium vs MuPDF vs pdf-rs: Pdfium is the most complete for rendering and annotation editing and is permissively licensed; MuPDF is AGPL; pdf-rs lacks rendering.

## Decision
Rust + egui/eframe (wgpu) + `pdfium-render` + SQLite (`rusqlite`) + `windows` crate for pointer input and OCR + ONNX Runtime (`ort`) for equation-to-LaTeX.

## Consequences
- Bundle `pdfium.dll` (downloaded by `scripts/get-pdfium.ps1`, not committed).
- Spikes S1 (pen pressure in eframe) and S2 (annotation round-trip with Pdfium) can overturn this; if so write ADR-0002.
- Windows-only for now; Linux/macOS are out of scope.
