//! Skolia: entry point. Locates pdfium, starts the engine thread, opens the window.

mod app;
mod cache;
mod history;
mod ui;

use std::path::{Path, PathBuf};

use app::{OpenedFile, SkoliaApp};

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
    let file_arg = std::env::args_os().nth(1).map(PathBuf::from);
    let dll_path = find_pdfium_dll()?;
    let engine = engine::EngineHandle::spawn(&dll_path)?;

    // TODO: opening blocks the window from appearing until the file is read; move it onto a
    // worker once a real "opening…" state is worth showing for large or slow files.
    let opened = file_arg.map(|path| {
        let doc = engine
            .open(path.clone())
            .map(|(handle, info)| (handle, info.page_sizes, info.outline));
        OpenedFile { path, doc }
    });

    let native_options = eframe::NativeOptions::default();
    eframe::run_native(
        "Skolia",
        native_options,
        Box::new(move |_cc| Ok(Box::new(SkoliaApp::new(engine, opened)))),
    )
    .map_err(|e| anyhow::anyhow!("eframe failed: {e}"))
}
