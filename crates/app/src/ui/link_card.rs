//! The card that shows where a link goes while the pointer rests on it. It is only painted: with
//! no widgets of its own, it can take neither a click nor the pen from what lies under it.

use std::sync::atomic::Ordering;
use std::sync::mpsc::TryRecvError;
use std::time::Duration;

use eframe::egui::{self, pos2, vec2, Align2, Context, Id, LayerId, Order, Rect, Vec2};
use engine::{DocHandle, PageLink};

use crate::app::{PendingRender, State};
use crate::cache::TileKey;

use super::layout::{bucketed_render_width, turn_rect, turned};
use super::selection_bar::position;

/// Seconds the pointer rests on a link first, so that crossing one flashes nothing.
const DELAY: f64 = 0.3;
const MAX_WIDTH: f32 = 560.0;
const MAX_HEIGHT: f32 = 320.0;
/// How much of the window's height the card may take: it then fits above or below its link.
const MAX_SHARE: f32 = 0.35;
/// Room kept round the picture, and between the card and the window's edge.
const MARGIN: f32 = 8.0;
/// How far down the picture the place itself is, if the text runs down from it.
const LEAD: f32 = 0.2;

/// The link under the pointer this frame, or the one whose menu is open.
pub struct LinkHover {
    pub page: u32,
    pub link: PageLink,
    /// What the card must not cover: the link on screen, and its menu.
    pub keep_clear: Rect,
    pub menu_open: bool,
}

/// The card of the link the pointer is on, from before it shows.
pub struct LinkCard {
    page: u32,
    link: PageLink,
    since: f64,
    render: Option<(TileKey, PendingRender)>,
    failed: Option<TileKey>,
}

impl LinkCard {
    /// Drops a render under way of any of `pages`, which the file has since changed.
    pub fn forget_render(&mut self, pages: &[u32]) {
        if matches!(&self.render, Some((key, _)) if pages.contains(&key.0)) {
            self.cancel();
        }
    }

    fn cancel(&mut self) {
        if let Some((_, pending)) = self.render.take() {
            pending.cancel.store(true, Ordering::Relaxed);
        }
    }
}

impl Drop for LinkCard {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// Shows the card of the link in `state.view.link_hover`, or drops the one there was.
pub(super) fn show(ctx: &Context, state: &mut State, doc: DocHandle, page_sizes: &[(f32, f32)]) {
    let old = state.view.link_card.take();
    let Some(hover) = state.view.link_hover.take() else {
        return;
    };
    let Some(&size) = page_sizes.get(hover.link.page_index as usize) else {
        return;
    };
    let now = ctx.input(|i| i.time);
    let mut card = old
        .filter(|card| card.page == hover.page && card.link == hover.link)
        .unwrap_or(LinkCard {
            page: hover.page,
            link: hover.link,
            since: now,
            render: None,
            failed: None,
        });
    let wait = card.since + DELAY - now;
    if wait > 0.0 && !hover.menu_open {
        ctx.request_repaint_after(Duration::from_secs_f64(wait));
        state.view.link_card = Some(card);
        return;
    }

    let turns = state.turns(card.link.page_index);
    let window = ctx.screen_rect().shrink(MARGIN);
    let picture = picture_size(turned(size, turns), window.size());
    let width = bucketed_render_width(picture.x, ctx.pixels_per_point());
    let key = state.tile_key(card.link.page_index, width);
    fetch(ctx, state, doc, key, &mut card);

    let style = ctx.style();
    let font = egui::TextStyle::Small.resolve(&style);
    let title = format!(
        "{}: page {}",
        keymap::ActionId::PreviewLink.label(),
        card.link.page_index + 1
    );
    let text = style.visuals.text_color();
    let title_height = font.size + MARGIN;
    let outer = picture + vec2(2.0 * MARGIN, 2.0 * MARGIN + title_height);
    let at = position(hover.keep_clear, hover.keep_clear, outer, window);
    let outer = Rect::from_min_size(at, outer);
    let inner = Rect::from_min_size(
        at + vec2(MARGIN, MARGIN + title_height),
        picture.min(window.size()),
    );

    // Under the menus, should a small window leave no room beside one, but over anything else
    // that floats, such as the button back from a link.
    let painter = ctx.layer_painter(LayerId::new(Order::Middle, Id::new("link_card")));
    painter.add(egui::Frame::popup(&style).paint(outer));
    let corner = at + vec2(MARGIN, MARGIN);
    painter.text(corner, Align2::LEFT_TOP, title, font.clone(), text);
    if let Some((texture, tint)) = state.page_texture(key) {
        let uv = part_shown(card.link.place, size, turns, picture);
        painter.image(texture.id, inner, uv, tint);
    } else {
        let why = if card.failed == Some(key) {
            "Could not render this page."
        } else {
            "…"
        };
        painter.text(inner.center(), Align2::CENTER_CENTER, why, font, text);
    }
    state.view.link_card = Some(card);
}

/// Takes `key`'s render if it is in, and asks for it if nobody has.
fn fetch(ctx: &Context, state: &mut State, doc: DocHandle, key: TileKey, card: &mut LinkCard) {
    // The page mode, the window or the page's turn has changed since.
    if card.render.as_ref().is_some_and(|(asked, _)| *asked != key) {
        card.cancel();
    }
    if let Some((_, pending)) = &card.render {
        match pending.rx.try_recv() {
            Ok(Ok(rendered)) => {
                state.take_render(ctx, key, rendered);
                card.render = None;
            }
            Ok(Err(_)) | Err(TryRecvError::Disconnected) => {
                card.failed = Some(key);
                card.render = None;
            }
            Err(TryRecvError::Empty) => {}
        }
    }
    if !state.cache.is_fresh(key) && card.failed != Some(key) && card.render.is_none() {
        let pending = state.request_tile(doc, key, state.doc.ink.unsaved.names.clone());
        card.render = Some((key, pending));
    }
    if card.render.is_some() {
        ctx.request_repaint();
    }
}

/// The picture's size on screen: the page's whole width, and as much of its height as fits.
fn picture_size(page: (f32, f32), window: Vec2) -> Vec2 {
    let width = MAX_WIDTH.min(window.x - 2.0 * MARGIN).max(1.0);
    let whole = page.1 / page.0.max(1.0) * width;
    let height = whole.min(MAX_HEIGHT).min(window.y * MAX_SHARE).max(1.0);
    vec2(width, height)
}

/// The part of a page `size` in size, turned by the reader, that a `picture` across its whole
/// width shows: round `place`, or the top. From 0 to 1 each way, as textures are addressed.
fn part_shown(place: Option<(f32, f32)>, size: (f32, f32), turns: u8, picture: Vec2) -> Rect {
    let (width, height) = turned(size, turns);
    let share = (picture.y / picture.x * width / height.max(1.0)).min(1.0);
    let top = place.map_or(0.0, |(x, y)| {
        let (_, _, _, up) = turn_rect((x, y, x, y), size, turns);
        // Turned these ways, what follows the place is above it.
        let lead = if turns % 4 >= 2 { 1.0 - LEAD } else { LEAD };
        (1.0 - up / height.max(1.0) - share * lead).clamp(0.0, 1.0 - share)
    });
    Rect::from_min_max(pos2(0.0, top), pos2(1.0, top + share))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_shows_what_is_round_the_place() {
        let size = (200.0, 400.0);
        // As wide as the page and a quarter of its height.
        let picture = vec2(400.0, 200.0);
        let shown = |place, turns| {
            let part = part_shown(place, size, turns, picture);
            (part.top(), part.bottom())
        };
        let near = |a: (f32, f32), b: (f32, f32)| {
            assert!(
                (a.0 - b.0).abs() < 1e-5 && (a.1 - b.1).abs() < 1e-5,
                "{a:?} {b:?}"
            );
        };
        // Half-way down, a fifth of the way into the picture.
        near(shown(Some((20.0, 200.0)), 0), (0.45, 0.7));
        // Never past either end of the page.
        near(shown(Some((20.0, 400.0)), 0), (0.0, 0.25));
        near(shown(Some((20.0, 0.0)), 0), (0.75, 1.0));
        near(shown(None, 0), (0.0, 0.25));
        // Upside down, what follows is above.
        near(shown(Some((20.0, 200.0)), 2), (0.3, 0.55));
        // On its side the page is 400 by 200, and all of it fits.
        near(shown(Some((20.0, 200.0)), 1), (0.0, 1.0));
    }

    #[test]
    fn a_card_that_goes_away_cancels_its_render() {
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (_tx, rx) = std::sync::mpsc::channel();
        let pending = PendingRender {
            rx,
            cancel: cancel.clone(),
        };
        let link = PageLink {
            rect: (0.0, 0.0, 1.0, 1.0),
            page_index: 1,
            place: None,
        };
        let mut card = LinkCard {
            page: 0,
            link,
            since: 0.0,
            render: Some(((1, 560, false, 0, 7), pending)),
            failed: None,
        };
        // A save of another page leaves it be.
        card.forget_render(&[0, 2]);
        assert!(card.render.is_some() && !cancel.load(Ordering::Relaxed));
        drop(card);
        assert!(cancel.load(Ordering::Relaxed));
    }

    #[test]
    fn the_picture_is_never_larger_than_its_page_or_its_share_of_the_window() {
        let window = vec2(800.0, 600.0);
        assert_eq!(picture_size((612.0, 792.0), window), vec2(560.0, 210.0));
        assert_eq!(picture_size((560.0, 100.0), window), vec2(560.0, 100.0));
        assert_eq!(
            picture_size((612.0, 792.0), vec2(316.0, 200.0)),
            vec2(300.0, 70.0)
        );
    }
}
