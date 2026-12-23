//! A side note's colour and tags, and the filter over the list by colour, tag and page.

use eframe::egui::{self, Color32, Response, Sense, Ui, Vec2};
use keymap::ActionId;
use notes::{NoteFilter, PaletteColor, SideNote};

const DOT: f32 = 14.0;

/// A round colour button, ringed while it is the one chosen.
fn dot(ui: &mut Ui, [r, g, b]: [u8; 3], chosen: bool, name: &str) -> Response {
    let (area, response) = ui.allocate_exact_size(Vec2::splat(DOT + 4.0), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, chosen, name)
    });
    let painter = ui.painter();
    painter.circle_filled(area.center(), DOT / 2.0, Color32::from_rgb(r, g, b));
    if chosen || response.has_focus() {
        painter.circle_stroke(
            area.center(),
            DOT / 2.0 + 1.5,
            ui.visuals().selection.stroke,
        );
    }
    response
}

/// The reader's name for a colour, if it is still in the palette.
fn name_of(palette: &[PaletteColor], rgb: [u8; 3]) -> &str {
    let found = palette.iter().find(|c| c.rgb == rgb);
    found.map_or(ActionId::NoteColor.label(), |c| &c.name)
}

/// The colour and tags on a note's card; nothing if it has neither.
pub(super) fn marks(ui: &mut Ui, note: &SideNote) {
    if note.color.is_none() && note.tags().next().is_none() {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        if let Some([r, g, b]) = note.color {
            let (area, _) = ui.allocate_exact_size(Vec2::splat(DOT), Sense::hover());
            let fill = Color32::from_rgb(r, g, b);
            ui.painter().circle_filled(area.center(), DOT / 2.0, fill);
        }
        for tag in note.tags() {
            ui.weak(format!("#{tag}"));
        }
    });
}

/// The colour dots and tag field of the note being typed; returns the tag field.
pub(super) fn fields(ui: &mut Ui, note: &mut SideNote, palette: &[PaletteColor]) -> Response {
    ui.horizontal_wrapped(|ui| {
        if ui.selectable_label(note.color.is_none(), "None").clicked() {
            note.color = None;
        }
        for entry in palette {
            let chosen = note.color == Some(entry.rgb);
            let response = dot(ui, entry.rgb, chosen, &entry.name).on_hover_text(&entry.name);
            if response.clicked() {
                note.color = Some(entry.rgb);
            }
        }
    });
    let field = egui::TextEdit::singleline(&mut note.tags)
        .id_salt((&note.id, "tags"))
        .hint_text(ActionId::NoteTags.label())
        .desired_width(f32::INFINITY);
    ui.add(field)
}

/// The colours the notes use, and the one filtered on even if none does any more.
fn colors_used(list: &[SideNote], filter: &NoteFilter) -> Vec<[u8; 3]> {
    let mut used = Vec::new();
    for color in list.iter().filter_map(|n| n.color).chain(filter.color) {
        if !used.contains(&color) {
            used.push(color);
        }
    }
    used
}

/// The tags in use, one of each whatever its case, in alphabetical order.
fn tags_used(list: &[SideNote]) -> Vec<&str> {
    let mut used: Vec<&str> = list.iter().flat_map(SideNote::tags).collect();
    used.sort_by_cached_key(|t| t.to_lowercase());
    used.dedup_by_key(|t| t.to_lowercase());
    used
}

/// The page, counted from 0, named by what is in the page field.
fn page_from(text: &str) -> Option<u32> {
    let digits: String = text.chars().filter(char::is_ascii_digit).collect();
    digits.parse::<u32>().ok()?.checked_sub(1)
}

/// The filter row; returns the filter if a click or a key changed it.
pub(super) fn bar(
    ui: &mut Ui,
    list: &[SideNote],
    filter: &NoteFilter,
    palette: &[PaletteColor],
) -> Option<NoteFilter> {
    let mut next = filter.clone();
    ui.horizontal_wrapped(|ui| {
        for color in colors_used(list, filter) {
            let chosen = next.color == Some(color);
            let name = name_of(palette, color);
            let hover = format!("{} {name}", ActionId::FilterColor.label());
            if dot(ui, color, chosen, name).on_hover_text(hover).clicked() {
                next.color = (!chosen).then_some(color);
            }
        }
        let any = ActionId::FilterTag.label();
        let shown = match next.tag.is_empty() {
            true => any.to_owned(),
            false => format!("#{}", next.tag),
        };
        egui::ComboBox::from_id_salt("filter_tag")
            .selected_text(shown)
            .width(90.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut next.tag, String::new(), any);
                for tag in tags_used(list) {
                    let chosen = next.tag.to_lowercase() == tag.to_lowercase();
                    if ui.selectable_label(chosen, format!("#{tag}")).clicked() {
                        next.tag = tag.to_owned();
                    }
                }
            });
        let mut page = next.page.map_or(String::new(), |p| (p + 1).to_string());
        let field = egui::TextEdit::singleline(&mut page)
            .id_salt("filter_page")
            .hint_text(ActionId::FilterPage.label())
            .char_limit(6)
            .desired_width(44.0);
        if ui.add(field).changed() {
            next.page = page_from(&page);
        }
    });
    if next != NoteFilter::default() {
        ui.horizontal(|ui| {
            let listed = list.iter().filter(|n| next.matches(n)).count();
            ui.weak(format!("Showing {listed} of {}", list.len()));
            if ui.small_button(ActionId::ClearFilters.label()).clicked() {
                next = NoteFilter::default();
            }
        });
    }
    (next != *filter).then_some(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_choices_are_those_in_use_and_the_page_field_takes_numbers() {
        let note = |color, tags: &str| SideNote {
            id: "1".into(),
            page: 0,
            rect: None,
            quote: String::new(),
            body: "words".into(),
            color,
            tags: tags.into(),
        };
        let list = [
            note(Some([1, 1, 1]), "proof, , Idea"),
            note(Some([1, 1, 1]), " PROOF"),
            note(None, ""),
        ];
        assert_eq!(tags_used(&list), ["Idea", "proof"]);
        let gone = NoteFilter {
            color: Some([2, 2, 2]),
            ..NoteFilter::default()
        };
        assert_eq!(colors_used(&list, &gone), [[1, 1, 1], [2, 2, 2]]);
        assert_eq!(page_from("12"), Some(11));
        assert_eq!(page_from("p. 3"), Some(2));
        for nothing in ["", "0", "abc"] {
            assert_eq!(page_from(nothing), None);
        }
    }
}
