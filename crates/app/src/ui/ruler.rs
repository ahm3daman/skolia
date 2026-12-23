//! The reading ruler: a band on the line being read, with the rest dimmed. It is only painted: with
//! no widget of its own, it can take neither a stroke, a click nor a selection.

use eframe::egui::{self, Color32, Context, Event, Key, Modifiers, Pos2, Rect, Ui, Vec2};
use keymap::ActionId;

use super::layout::{screen_rect, Layout, PageGeom};
use super::scroll::{anchor_at, LANDS_AT};
use super::select::page_point;
use crate::app::State;

mod lines;

pub use lines::Lines;

/// How high the band is where a page has no text, in page points.
const PLAIN_HEIGHT: f32 = 24.0;
/// The part of the view, from its top, that stepping keeps the band in.
const COMFORTABLE: (f32, f32) = (0.15, 0.7);

/// Where the ruler of a view is.
#[derive(Default)]
pub struct Ruler {
    place: Option<Place>,
    /// Whether the view is still to scroll to it.
    bring: bool,
}

/// All but the first become a line once the page's text is there, if it has any.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Place {
    /// This line of this page.
    Line(u32, usize),
    /// The line at a point of a page.
    At(u32, (f32, f32)),
    /// The line that follows a point of a page.
    After(u32, (f32, f32)),
    First(u32),
    Last(u32),
}

impl Place {
    fn page(self) -> u32 {
        match self {
            Place::Line(page, _)
            | Place::At(page, _)
            | Place::After(page, _)
            | Place::First(page)
            | Place::Last(page) => page,
        }
    }
}

impl Ruler {
    /// Starts at what the view jumps to: a point of `page`, or its top.
    pub fn start(&mut self, page: u32, at: Option<(f32, f32)>) {
        self.place = Some(at.map_or(Place::First(page), |at| Place::After(page, at)));
        self.bring = false;
    }

    /// Starts on the line at a point of `page`.
    pub fn start_on(&mut self, page: u32, at: (f32, f32)) {
        self.place = Some(Place::At(page, at));
        self.bring = false;
    }
}

/// Shows the ruler or puts it away.
pub(super) fn toggle(state: &mut State) {
    state.ruler = !state.ruler;
    // It starts where the reader is now, on either side.
    state.view.ruler = Ruler::default();
    if let Some(other) = &mut state.other {
        other.view.ruler = Ruler::default();
    }
}

/// Where a page lies in the scrolled content.
fn geom(state: &State, layout: &Layout, page: u32) -> Option<PageGeom> {
    let size = *state.doc.contents()?.1.get(page as usize)?;
    Some(layout.geom(page as usize, size, state.turns(page)))
}

/// The lines of `page`, worked out once for each reading of its text. `None` while that is still to
/// come.
fn lines_of(state: &mut State, page: u32) -> Option<&Lines> {
    let size = *state.doc.contents()?.1.get(page as usize)?;
    let doc = &mut state.doc;
    if !doc.lines.contains_key(&page) {
        let lines = match doc.text.get(&page) {
            Some(chars) => Lines::of(chars, size),
            // It never will.
            None if state.view.failed.iter().any(|tile| tile.0 == page) => return Some(&NO_LINES),
            None => return None,
        };
        doc.lines.insert(page, lines);
    }
    doc.lines.get(&page)
}

static NO_LINES: Lines = Lines::none();

/// `place` as a line, if its page has any, or as a point of it; and whether the page's text was
/// there to tell.
fn settled(state: &mut State, layout: &Layout, place: Place) -> Option<(Place, bool)> {
    let page = place.page();
    let Some(lines) = lines_of(state, page) else {
        return Some((place, false));
    };
    let line = match place {
        Place::Line(_, i) => Some(i).filter(|&i| i < lines.len()),
        Place::At(_, at) => lines.at(at),
        Place::After(_, at) => lines.after(at),
        Place::First(_) => (lines.len() > 0).then_some(0),
        Place::Last(_) => lines.len().checked_sub(1),
    };
    if let Some(line) = line {
        return Some((Place::Line(page, line), true));
    }
    let geom = geom(state, layout, page)?;
    let at = match place {
        Place::At(_, at) | Place::After(_, at) => at,
        Place::Last(_) => page_point(&geom, geom.rect.center_bottom()),
        Place::Line(..) | Place::First(_) => page_point(&geom, geom.rect.center_top()),
    };
    Some((Place::At(page, at), true))
}

/// The band at `place`, in the scrolled content.
fn band(state: &State, layout: &Layout, place: Place) -> Option<Rect> {
    let page = place.page();
    let geom = geom(state, layout, page)?;
    let middle = match place {
        Place::Line(_, i) => {
            let line = state.doc.lines.get(&page)?.band(i)?;
            return Some(screen_rect(&geom, line).intersect(geom.rect));
        }
        Place::At(_, (x, y)) | Place::After(_, (x, y)) => screen_rect(&geom, (x, y, x, y)).min.y,
        Place::First(_) => geom.rect.top(),
        Place::Last(_) => geom.rect.bottom(),
    };
    let height = (PLAIN_HEIGHT * geom.scale).min(geom.rect.height());
    let top = (middle - height / 2.0).min(geom.rect.bottom() - height);
    let corner = egui::pos2(geom.rect.left(), top.max(geom.rect.top()));
    let size = egui::vec2(geom.rect.width(), height);
    Some(Rect::from_min_size(corner, size))
}

/// The place one line on from `place`, or back; `None` at either end of the document.
fn beside(state: &State, layout: &Layout, place: Place, on: bool) -> Option<Place> {
    let page = place.page();
    if let Place::Line(_, i) = place {
        let to = if on { i + 1 } else { i.wrapping_sub(1) };
        if to < state.doc.lines.get(&page)?.len() {
            return Some(Place::Line(page, to));
        }
    } else {
        let geom = geom(state, layout, page)?;
        let here = band(state, layout, place)?;
        let (room, step) = if on {
            (geom.rect.bottom() - here.bottom(), here.height())
        } else {
            (here.top() - geom.rect.top(), -here.height())
        };
        if room > 1.0 {
            let to = here.center() + egui::vec2(0.0, step);
            return Some(Place::At(page, page_point(&geom, to)));
        }
    }
    if on {
        let last = layout.offsets_y.len() as u32 - 1;
        (page < last).then(|| Place::First(page + 1))
    } else {
        page.checked_sub(1).map(Place::Last)
    }
}

/// Takes the ruler's keys. Returns where the view must scroll to for the band to stay in it, if
/// anywhere. Call before the pages are painted.
pub(super) fn steer(
    ctx: &Context,
    state: &mut State,
    layout: &Layout,
    viewport: Vec2,
) -> Option<Vec2> {
    let covered = state.quick_open.is_some() || state.library_view.is_some();
    if state.away || covered {
        return None;
    }
    let mut steps = 0;
    if !ctx.wants_keyboard_input() {
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F7)) {
            toggle(state);
        }
        if state.ruler {
            let count = |key| ctx.input_mut(|i| i.count_and_consume_key(Modifiers::NONE, key));
            steps = count(Key::ArrowDown) as i32 - count(Key::ArrowUp) as i32;
        }
    }
    if !state.ruler {
        return None;
    }
    let (mut place, mut known) = settled(state, layout, state.view.ruler.place?)?;
    for _ in 0..steps.abs() {
        // On a page not read yet the next line is not known: the key is let go.
        let next = beside(state, layout, place, steps > 0).filter(|_| known);
        let Some(next) = next else {
            break;
        };
        state.view.ruler.bring = true;
        (place, known) = settled(state, layout, next)?;
    }
    state.view.ruler.place = Some(place);
    if !state.view.ruler.bring {
        return None;
    }
    state.view.ruler.bring = !known;
    let band = band(state, layout, place)?;
    let from = state.view.scroll_offset;
    let to = shows(band, from, viewport);
    let most = egui::vec2(layout.content_width, layout.total_height) - viewport;
    let to = to.min(most).max(Vec2::ZERO);
    ((to - from).length() > 0.5).then_some(to)
}

/// The scroll offset nearest to `from` that has `band` well inside a view of this size.
fn shows(band: Rect, from: Vec2, view: Vec2) -> Vec2 {
    // Its start, if it is too large to be all in view.
    let along = |start: f32, end: f32, from: f32, size: f32, (low, high): (f32, f32)| {
        from.max(end - size * high).min(start - size * low)
    };
    egui::vec2(
        along(band.left(), band.right(), from.x, view.x, (0.0, 1.0)),
        along(band.top(), band.bottom(), from.y, view.y, COMFORTABLE),
    )
}

/// Has the band follow the pointer, and paints it. `area` is where the pages are on screen, and
/// `scrolled` whether the reader has just scrolled them.
pub(super) fn show(ui: &Ui, state: &mut State, layout: &Layout, area: Rect, scrolled: bool) {
    if !state.ruler || state.away {
        return;
    }
    let origin = area.min - state.view.scroll_offset;
    let ctx = ui.ctx();
    let (moved, at, down) = ctx.input(|i| {
        let moved = i.events.iter().any(|e| matches!(e, Event::PointerMoved(_)));
        (moved, i.pointer.latest_pos(), i.pointer.any_down())
    });
    // Not from under a menu, a card or a window; and it stays put under a stroke or a drag.
    let over = |at: &Pos2| area.contains(*at) && ctx.layer_id_at(*at) == Some(ui.layer_id());
    let pointed = at.filter(over).filter(|_| !down);
    let fresh = state.view.ruler.place.is_none();
    if let Some(at) = pointed.filter(|_| moved || scrolled || fresh) {
        go_to(state, layout, at - origin);
    }
    let mut seen = visible(state, layout, origin, area);
    if seen.is_none() && !state.view.ruler.bring && state.view.scroll_to.is_none() {
        // Scrolled out of view, or not placed yet.
        go_to(
            state,
            layout,
            state.view.scroll_offset + area.size() * LANDS_AT,
        );
        seen = visible(state, layout, origin, area);
    }
    // With no line in view, as in a large figure, there is nothing to tell from the rest.
    let Some(band) = seen else {
        return;
    };
    let [r, g, b, a] = state.page_mode.ruler_dim();
    let dim = Color32::from_rgba_unmultiplied(r, g, b, a);
    let painter = ui.painter().with_clip_rect(area);
    let (top, bottom) = (band.top(), band.bottom());
    for (from, to) in [
        (area.min, egui::pos2(area.right(), top)),
        (egui::pos2(area.left(), bottom), area.max),
        (egui::pos2(area.left(), top), band.left_bottom()),
        (band.right_top(), egui::pos2(area.right(), bottom)),
    ] {
        let rest = Rect::from_min_max(from, to);
        if rest.is_positive() {
            painter.rect_filled(rest, 0.0, dim);
        }
    }
}

/// Puts the ruler on the line at a point of the scrolled content.
fn go_to(state: &mut State, layout: &Layout, content: Vec2) {
    let page = anchor_at(layout, content).page as u32;
    if let Some(geom) = geom(state, layout, page) {
        let at = page_point(&geom, geom.rect.clamp(content.to_pos2()));
        state.view.ruler.start_on(page, at);
    }
}

/// Where the band is on screen, if any of it is in `area`.
fn visible(state: &mut State, layout: &Layout, origin: Pos2, area: Rect) -> Option<Rect> {
    let (place, _) = settled(state, layout, state.view.ruler.place?)?;
    state.view.ruler.place = Some(place);
    let band = band(state, layout, place)?.translate(origin.to_vec2());
    let band = band.intersect(area);
    band.is_positive().then_some(band)
}

/// The toolbar's button.
pub(super) fn button(ui: &mut Ui, state: &mut State) {
    let action = ActionId::Ruler;
    let tip = format!(
        "{}, then {} and {} by the line",
        action.default_shortcut(),
        ActionId::RulerDown.default_shortcut(),
        ActionId::RulerUp.default_shortcut()
    );
    let button = ui.selectable_label(state.ruler, action.label());
    if button.on_hover_text(tip).clicked() {
        toggle(state);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{pos2, vec2};

    #[test]
    fn stepping_scrolls_no_further_than_it_must() {
        let view = vec2(400.0, 1000.0);
        let line = |x: f32, y: f32, width: f32| Rect::from_min_size(pos2(x, y), vec2(width, 20.0));
        let at = |band, from| shows(band, from, view);
        // Well inside, then too low, too high, and in another column at the top of the page.
        let from = vec2(0.0, 500.0);
        assert_eq!(at(line(10.0, 900.0, 300.0), from), from);
        assert_eq!(at(line(10.0, 1200.0, 300.0), from), vec2(0.0, 520.0));
        assert_eq!(at(line(10.0, 600.0, 300.0), from), vec2(0.0, 450.0));
        assert_eq!(at(line(10.0, 20.0, 300.0), from), vec2(0.0, -130.0));
        // Zoomed in: to the start of a line too long to show whole.
        assert_eq!(at(line(450.0, 900.0, 300.0), from).x, 350.0);
        assert_eq!(at(line(450.0, 900.0, 900.0), from).x, 450.0);
    }
}
