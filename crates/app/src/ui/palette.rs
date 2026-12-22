//! The highlight swatches in the selection bar, and the menu that names and colours them.

use eframe::egui::{self, color_picker, Color32, Ui, Vec2};
use keymap::ActionId;
use notes::PaletteColor;

/// As many colours as there are number keys.
const MOST: usize = 9;

/// The design's colours, until the reader chooses their own.
pub fn default_palette() -> Vec<PaletteColor> {
    theme::HIGHLIGHTS
        .iter()
        .map(|&(name, rgb)| PaletteColor {
            name: name.into(),
            rgb,
        })
        .collect()
}

/// What was done with the swatches this frame.
#[derive(Default)]
pub(super) struct Swatches {
    /// The colour to highlight with, counted from 0.
    pub used: Option<usize>,
    /// The palette was edited and needs saving.
    pub changed: bool,
}

pub(super) fn swatches(ui: &mut Ui, palette: &mut Vec<PaletteColor>) -> Swatches {
    let mut done = Swatches::default();
    let mut removed = None;
    let only_one = palette.len() == 1;
    for (slot, entry) in palette.iter_mut().enumerate() {
        let [r, g, b] = entry.rgb;
        let swatch = egui::Button::new("")
            .fill(Color32::from_rgb(r, g, b))
            .min_size(Vec2::splat(18.0));
        let response = ui.add(swatch).on_hover_text(format!(
            "{} ({})",
            entry.name,
            ActionId::Highlight(slot as u8 + 1).default_shortcut()
        ));
        if response.clicked() {
            done.used = Some(slot);
        }
        response.context_menu(|ui| {
            done.changed |= ui.text_edit_singleline(&mut entry.name).changed();
            let mut color = Color32::from_rgb(r, g, b);
            if color_picker::color_picker_color32(ui, &mut color, color_picker::Alpha::Opaque) {
                entry.rgb = [color.r(), color.g(), color.b()];
                done.changed = true;
            }
            let remove = egui::Button::new(ActionId::RemoveColor.label());
            if ui.add_enabled(!only_one, remove).clicked() {
                removed = Some(slot);
                ui.close_menu();
            }
        });
    }
    if palette.len() < MOST {
        let add = ui.button("+").on_hover_text(ActionId::AddColor.label());
        if add.clicked() {
            palette.push(another(palette.len()));
            done.changed = true;
        }
    }
    if let Some(slot) = removed {
        palette.remove(slot);
        done.changed = true;
    }
    done
}

/// A new colour for a palette that has `count`.
fn another(count: usize) -> PaletteColor {
    PaletteColor {
        name: format!("Colour {}", count + 1),
        rgb: theme::MORE_HIGHLIGHTS[count % theme::MORE_HIGHLIGHTS.len()],
    }
}
