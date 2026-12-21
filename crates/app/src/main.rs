//! Skolia: entry point. Locates pdfium, starts the engine thread, opens the window.

mod app;
mod cache;
mod history;
mod library;
mod ui;

use std::path::{Path, PathBuf};

use app::SkoliaApp;

/// Finds `pdfium.dll` next to the running executable (release layout) or, failing that,
/// in `vendor/pdfium/bin` relative to the workspace root (dev: `cargo run`).
fn find_pdfium_dll() -> anyhow::Result<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = dir.join("pdfium.dll");
            if candidate.exists() {
                return Ok(candidate);
            }
        }
    }

    let dev_candidate =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor/pdfium/bin/pdfium.dll");
    if dev_candidate.exists() {
        return Ok(dev_candidate);
    }

    anyhow::bail!(
        "pdfium.dll not found next to the executable or in vendor/pdfium/bin. Run scripts/get-pdfium.ps1."
    )
}

fn main() -> anyhow::Result<()> {
    // Absolute, so quick open can find it again from any working folder.
    let file_arg = std::env::args_os()
        .nth(1)
        .map(std::path::absolute)
        .transpose()?;
    let dll_path = find_pdfium_dll()?;
    let engine = engine::EngineHandle::spawn(&dll_path)?;

    let native_options = eframe::NativeOptions::default();
    eframe::run_native(
        "Skolia",
        native_options,
        Box::new(move |cc| {
            let library = library::Library::spawn(
                engine.clone(),
                notes::default_db_path(),
                cc.egui_ctx.clone(),
            )?;
            if let Some(path) = file_arg {
                library.open(path);
            }
            Ok(Box::new(SkoliaApp::new(engine, library)))
        }),
    )
    .map_err(|e| anyhow::anyhow!("eframe failed: {e}"))
}
