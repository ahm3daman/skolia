//! A comment on highlighted words: starting one on a selection, reading it under the pointer,
//! keeping its box beside them and saying which words are being commented on.

use eframe::egui::{self, pos2, vec2, Context, CursorIcon, Id, LayerId, Order, Pos2, Ui, Vec2};
use engine::{Mark, MarkKind, Rect};

use crate::annotations;
use crate::app::State;
use crate::selection::Selection;

use super::super::layout::{screen_rect, PageGeom};
use super::super::overlays::page_menu;
use super::super::select::word_under;
use super::{open, open_existing, Editor, Target};

/// About what a comment box takes up before it has been painted, in logical pixels.
const BOX: Vec2 = vec2(285.0, 140.0);
const GAP: f32 = 12.0;
/// How solid the icon on commented words is.
const FAINT: f32 = 0.4;

/// A new comment on the words of `selection`, which must all be in `state.text`.
pub(in crate::ui) fn comment_on(ctx: &Context, state: &mut State, selection: Selection) {
    let highlights = annotations::over(state, selection, annot::COMMENT_TINT);
    let Some(page) = highlights.first().map(|h| h.page_index) else {
        return;
    };
    let contents = state.opened.as_ref().and_then(|o| o.doc.as_ref().ok());
    let Some(&size) = contents.and_then(|(_, sizes, _)| sizes.get(page as usize)) else {
        return;
    };
    let pointer = ctx.input(|i| i.pointer.latest_pos());
    let screen = pointer.unwrap_or_else(|| ctx.screen_rect().center());
    let target = Target::Selection(highlights);
    let editor = Editor::new(page, MarkKind::Highlight, size, target, screen);
    if open(state, editor) {
        // The tint says which words now.
        state.selection = None;
    }
}

/// Where the mark of a comment goes: off the top left corner of its words' first line, in the
/// space above and before them, so that it hides none of them.
fn badge(first: egui::Rect) -> egui::Rect {
    let side = (first.height() * 0.8).clamp(8.0, 14.0);
    let corner = first.left_top() + Vec2::splat(2.0);
    egui::Rect::from_min_max(corner - Vec2::splat(side), corner)
}

/// A small see-through speech bubble, its tail towards the words.
fn bubble(ui: &Ui, area: egui::Rect) {
    let look = ui.visuals().selection;
    // Where it falls on the line above, the words there must still read through it.
    let fill = look.bg_fill.gamma_multiply(FAINT);
    let (side, line) = (area.width(), (1.0, look.stroke.color.gamma_multiply(FAINT)));
    let body = egui::Rect::from_min_size(area.min, vec2(side, side * 0.75));
    let tail = vec![
        pos2(body.center().x, body.bottom()),
        pos2(body.right() - side * 0.15, body.bottom()),
        area.right_bottom(),
    ];
    let painter = ui.painter();
    painter.rect(body, side * 0.2, fill, line);
    painter.add(egui::Shape::convex_polygon(tail, fill, line));
    for down in [0.35, 0.65] {
        let y = body.top() + body.height() * down;
        let ends = [body.left() + side * 0.2, body.right() - side * 0.2];
        painter.hline(ends[0]..=ends[1], y, line);
    }
}

/// The words that carry a comment, each marked with a bubble. While `live`, hover the words or
/// the bubble to read it and click to edit it. They only sense clicks, so a drag across them
/// still selects text.
pub(in crate::ui) fn on_words(
    ui: &Ui,
    state: &mut State,
    page: u32,
    geom: &PageGeom,
    marks: &[Mark],
    live: bool,
) {
    for mark in marks {
        let lines = mark.rects.iter().map(|&rect| screen_rect(geom, rect));
        let lines: Vec<egui::Rect> = lines.collect();
        let Some(&first) = lines.first() else {
            continue;
        };
        let icon = badge(first);
        bubble(ui, icon);
        if !live {
            continue;
        }
        for (part, rect) in lines.into_iter().chain([icon]).enumerate() {
            let id = ui.id().with(("comment", page, mark.index, part));
            let mut response = ui
                .interact(rect, id, egui::Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if state.drag.is_none() && state.editor.is_none() {
                response = response.on_hover_text(&mark.text);
            }
            page_menu(&response, state, page, geom);
            let Some(at) = response.interact_pointer_pos() else {
                continue;
            };
            // A double click still selects a word, as anywhere else on the page.
            if response.double_clicked() {
                state.selection = word_under(state, page, geom, at);
            } else if response.clicked() {
                state.selection = None;
                open_existing(state, page, geom.size, mark.clone(), at);
            }
        }
    }
}

/// Where a comment box of `size` goes so as not to cover the words it is about, and where on them
/// the line joining the two starts. `first` is the first line of the words and `all` the whole of
/// them. The box stays inside `view`, at its edge once the words have scrolled out of it.
fn beside(
    first: egui::Rect,
    all: egui::Rect,
    page_right: f32,
    view: egui::Rect,
    size: Vec2,
) -> (Pos2, Pos2) {
    let inside = |y: f32| y.min(view.bottom() - size.y).max(view.top());
    let x = page_right + GAP;
    if x + size.x <= view.right() {
        // In the margin, level with them; the line runs under the words, not through them.
        return (pos2(x, inside(first.top())), first.right_bottom());
    }
    // No margin in view: under them, or over them at the foot of the window.
    let x = all.left().min(view.right() - size.x).max(view.left());
    let below = all.bottom() + GAP;
    if below + size.y <= view.bottom() {
        (pos2(x, inside(below)), all.center_bottom())
    } else {
        (pos2(x, inside(all.top() - GAP - size.y)), all.center_top())
    }
}

impl Editor {
    /// The boxes on `page` of the words this comment is about.
    fn words(&self, page: u32) -> Vec<Rect> {
        match &self.target {
            Target::Selection(highlights) => highlights
                .iter()
                .filter(|h| h.page_index == page)
                // Corners go top left, top right, bottom left, bottom right.
                .flat_map(|h| h.quads.iter().map(|q| (q[2].0, q[2].1, q[1].0, q[1].1)))
                .collect(),
            Target::Existing(mark) if page == self.page => mark.rects.clone(),
            _ => Vec::new(),
        }
    }

    /// The words of a comment not yet in the file, to tint meanwhile.
    pub(in crate::ui) fn tinted(&self, page: u32) -> Vec<Rect> {
        match self.target {
            Target::Selection(_) => self.words(page),
            _ => Vec::new(),
        }
    }

    /// Keeps a comment's box beside its words, wherever they have scrolled to, and draws the line
    /// joining the two over the pages, which `view` bounds.
    pub(in crate::ui) fn follow(
        &mut self,
        ctx: &Context,
        view: egui::Rect,
        page: u32,
        geom: &PageGeom,
    ) {
        if self.kind == MarkKind::TextBox || page != self.page {
            return;
        }
        let mut words = self.words(page).into_iter();
        let Some(first) = words.next().map(|r| screen_rect(geom, r)) else {
            return;
        };
        let all = words.fold(first, |all, r| all.union(screen_rect(geom, r)));
        let size = self.shown.map_or(BOX, |shown| shown.size());
        let place = Some(beside(first, all, geom.rect.right(), view, size));
        if self.beside != place {
            self.beside = place;
            ctx.request_repaint();
        }
        let (Some((_, from)), Some(shown)) = (place, self.shown) else {
            return;
        };
        let layer = LayerId::new(Order::Middle, Id::new("comment_line"));
        let color = ctx.style().visuals.weak_text_color();
        let painter = ctx.layer_painter(layer).with_clip_rect(view);
        painter.line_segment([from, shown.clamp(from)], (1.0, color));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: f32, top: f32, right: f32, bottom: f32) -> egui::Rect {
        egui::Rect::from_min_max(pos2(left, top), pos2(right, bottom))
    }

    #[test]
    fn a_comments_icon_sits_above_and_before_its_words() {
        for height in [6.0, 15.0, 60.0] {
            let line = rect(100.0, 200.0, 400.0, 200.0 + height);
            let over = badge(line).intersect(line);
            assert!(over.width() <= 2.0 && over.height() <= 2.0, "{over:?}");
        }
    }

    #[test]
    fn a_comment_box_never_lands_on_the_words_it_is_about() {
        let screen = rect(0.0, 0.0, 1000.0, 700.0);
        let words = rect(100.0, 200.0, 400.0, 215.0);
        let placed = |words, page_right| beside(words, words, page_right, screen, BOX);
        // Room in the margin.
        let (at, from) = placed(words, 600.0);
        assert_eq!((at, from), (pos2(612.0, 200.0), pos2(400.0, 215.0)));
        // None: under them.
        let (at, _) = placed(words, 990.0);
        assert!(!egui::Rect::from_min_size(at, BOX).intersects(words));
        assert!(at.y > words.bottom());
        // None, and they are at the foot of the window: over them.
        let low = rect(800.0, 670.0, 980.0, 685.0);
        let (at, _) = placed(low, 990.0);
        assert!(at.y + BOX.y < low.top() && at.x + BOX.x <= screen.right());
        // Scrolled out of view: at its edge, not over the toolbar or off the window.
        for page_right in [600.0, 990.0] {
            let above = rect(100.0, -500.0, 400.0, -485.0);
            assert_eq!(placed(above, page_right).0.y, screen.top());
            let under = rect(100.0, 1500.0, 400.0, 1515.0);
            assert_eq!(placed(under, page_right).0.y, screen.bottom() - BOX.y);
        }
    }
}
