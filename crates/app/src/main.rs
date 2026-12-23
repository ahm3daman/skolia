//! Skolia: entry point. Locates pdfium, starts the engine thread, opens the window.

mod annotations;
mod app;
mod cache;
mod clips;
mod equation;
mod history;
mod ink_state;
mod library;
mod maths;
mod notes_state;
mod pen;
mod search_state;
mod searchable;
mod selection;
mod touchpad;
mod ui;
mod web_search;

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

/// Where a file or folder that comes with the program is: `beside` it or, for `cargo run`, where
/// it is in `vendor`. It may be in neither.
fn bundled(beside: &str, vendor: &str) -> PathBuf {
    let exe = std::env::current_exe().ok();
    let here = exe.and_then(|exe| Some(exe.parent()?.join(beside)));
    here.filter(|path| path.exists()).unwrap_or_else(|| {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        root.join("../../vendor").join(vendor)
    })
}

fn main() -> anyhow::Result<()> {
    // Absolute, so quick open can find it again from any working folder.
    let file_arg = std::env::args_os()
        .nth(1)
        .map(std::path::absolute)
        .transpose()?;
    let dll_path = find_pdfium_dll()?;
    let engine = engine::EngineHandle::spawn(&dll_path)?;

    // On a two-GPU laptop the integrated one drives the screen; drawing on the other made frames
    // arrive in bursts. WGPU_POWER_PREF=high overrides, e.g. for a desktop whose screen hangs
    // off the discrete card while the integrated one is also enabled.
    let mut native_options = eframe::NativeOptions::default();
    native_options.wgpu_options.power_preference = eframe::wgpu::util::power_preference_from_env()
        .unwrap_or(eframe::wgpu::PowerPreference::LowPower);
    native_options.depth_buffer = ui::ink_gpu::DEPTH_BITS;
    native_options.multisampling = ui::ink_gpu::SAMPLES;
    eframe::run_native(
        "Skolia",
        native_options,
        Box::new(move |cc| {
            let render_state = cc.wgpu_render_state.as_ref();
            ui::ink_gpu::install(render_state.ok_or("no wgpu renderer")?);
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
