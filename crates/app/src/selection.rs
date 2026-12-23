//! What is selected, and the geometry of finding and drawing it. Points and rects are the
//! engine's: page points from the bottom-left, rects as `(left, bottom, right, top)`.

use std::collections::HashMap;
use std::ops::Range;

use engine::TextChar;

/// A character: its page, then its index there. Positions order as they read.
pub type TextPos = (u32, usize);

/// The selected text, both ends included. `head` is the end the pointer moves.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Selection {
    pub anchor: TextPos,
    pub head: TextPos,
}

impl Selection {
    /// The first selected character.
    pub fn start(self) -> TextPos {
        self.anchor.min(self.head)
    }

    /// The last selected character.
    pub fn end(self) -> TextPos {
        self.anchor.max(self.head)
    }

    /// The selected indices on `page`, which has `len` characters.
    pub fn range_on(self, page: u32, len: usize) -> Range<usize> {
        let (start, end) = (self.start(), self.end());
        if page < start.0 || page > end.0 {
            return 0..0;
        }
        let from = if page == start.0 { start.1 } else { 0 };
        let to = if page == end.0 { end.1 + 1 } else { len };
        from.min(len)..to.min(len)
    }
}

/// The selected pages whose characters are not in `text`.
pub fn missing_pages(selection: Selection, text: &HashMap<u32, Vec<TextChar>>) -> Vec<u32> {
    (selection.start().0..=selection.end().0)
        .filter(|page| !text.contains_key(page))
        .collect()
}

/// The selected text, as it goes to the clipboard: a new line between pages, and nothing for a
/// page whose characters are not in `text`.
pub fn selected_text(selection: Selection, text: &HashMap<u32, Vec<TextChar>>) -> String {
    let pages: Vec<String> = (selection.start().0..=selection.end().0)
        .filter_map(|page| {
            let chars = text.get(&page)?;
            let selected = &chars[selection.range_on(page, chars.len())];
            let shown = selected.iter().enumerate().filter_map(|(i, c)| match c.ch {
                // Pdfium puts U+0002 for the hyphen where it joined a word split across two lines.
                // Before a capital or a digit it is the word's own ("Navier-Stokes").
                '\u{2}' => {
                    let next = selected.get(i + 1)?.ch;
                    (next.is_uppercase() || next.is_numeric()).then_some('-')
                }
                '\n' | '\t' => Some(c.ch),
                ch => (!ch.is_control() && ch != '\u{FFFE}').then_some(ch),
            });
            Some(shown.collect())
        })
        .collect();
    pages.join("\n")
}

/// `text` as a one-line search query, cut short to suit the find bar.
pub fn search_query(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    words.join(" ").chars().take(200).collect()
}

/// What a press at `at` leaves selected. With Shift it moves an end of `current` there, and
/// keeps all of `current` when `at` is outside it.
pub fn pressed(current: Option<Selection>, at: Option<TextPos>, shift: bool) -> Option<Selection> {
    let current = current.filter(|_| shift);
    let Some(at) = at else {
        return current;
    };
    let anchor = match current {
        None => at,
        Some(s) if at < s.start() => s.end(),
        Some(s) if at > s.end() => s.start(),
        Some(s) => s.anchor,
    };
    Some(Selection { anchor, head: at })
}

/// The character nearest to `(x, y)`: on the pointer's line if it is on one, else on the
/// closest line. Level text in another column loses to text just above or below the point.
pub fn hit(chars: &[TextChar], x: f32, y: f32) -> Option<usize> {
    // Each box's height, and its distance: vertical, horizontal, then from its middle line.
    let scored: Vec<(usize, f32, [f32; 3])> = chars
        .iter()
        .enumerate()
        .filter_map(|(i, c)| {
            let (left, bottom, right, top) = c.rect?;
            // Padded to close the gap between lines.
            let pad = (top - bottom) * 0.25;
            let dy = (bottom - pad - y).max(y - top - pad).max(0.0);
            let dx = (left - x).max(x - right).max(0.0);
            let off_middle = (y - (bottom + top) / 2.0).abs();
            Some((i, top - bottom, [dy, dx, off_middle]))
        })
        .collect();
    let nearer = |a: &&(usize, f32, [f32; 3]), b: &&(usize, f32, [f32; 3])| {
        a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal)
    };
    let &(level, _, [_, dx, _]) = scored.iter().min_by(nearer)?;
    if dx > 0.0 {
        let above_or_below = scored
            .iter()
            .filter(|(_, height, [dy, dx, _])| *dx == 0.0 && *dy <= height * 6.0)
            .min_by(nearer);
        if let Some(&(near, ..)) = above_or_below {
            if !same_column(chars, level, near) {
                return Some(near);
            }
        }
    }
    Some(level)
}

/// Whether the lines holding characters `a` and `b` overlap from side to side.
fn same_column(chars: &[TextChar], a: usize, b: usize) -> bool {
    let lines = line_rects(chars);
    let line_of = |i: usize| {
        let (left, bottom, right, top) = chars.get(i)?.rect?;
        let (x, y) = ((left + right) / 2.0, (bottom + top) / 2.0);
        lines
            .iter()
            .find(|l| (l.0..=l.2).contains(&x) && (l.1..=l.3).contains(&y))
    };
    match (line_of(a), line_of(b)) {
        (Some(a), Some(b)) => a.0 < b.2 && b.0 < a.2,
        _ => true,
    }
}

/// The first and last index of the word around `index`, or just `index` if it is not in one.
pub fn word_at(chars: &[TextChar], index: usize) -> (usize, usize) {
    let in_word = |i: usize| chars.get(i).is_some_and(|c| c.ch.is_alphanumeric());
    let (mut first, mut last) = (index, index);
    if in_word(index) {
        while first > 0 && in_word(first - 1) {
            first -= 1;
        }
        while in_word(last + 1) {
            last += 1;
        }
    }
    (first, last)
}

/// The boxes of `chars` merged into one rect per run along a line.
pub fn line_rects(chars: &[TextChar]) -> Vec<(f32, f32, f32, f32)> {
    let mut lines: Vec<(f32, f32, f32, f32)> = Vec::new();
    for (left, bottom, right, top) in chars.iter().filter_map(|c| c.rect) {
        if let Some(line) = lines.last_mut() {
            let height = top - bottom;
            let level = top.min(line.3) - bottom.max(line.1) > height.min(line.3 - line.1) * 0.5;
            if level && left >= line.0 && left - line.2 < height * 2.0 {
                *line = (
                    line.0,
                    line.1.min(bottom),
                    line.2.max(right),
                    line.3.max(top),
                );
                continue;
            }
        }
        lines.push((left, bottom, right, top));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `text` as 10x10 boxes starting at `(left, bottom)`.
    fn line(text: &str, left: f32, bottom: f32) -> Vec<TextChar> {
        text.chars()
            .enumerate()
            .map(|(i, ch)| {
                let x = left + i as f32 * 10.0;
                TextChar {
                    ch,
                    rect: Some((x, bottom, x + 10.0, bottom + 10.0)),
                }
            })
            .collect()
    }

    #[test]
    fn a_point_picks_the_character_on_its_line() {
        // A long line, then a short one below it.
        let mut chars = line("abcdefgh", 0.0, 100.0);
        chars.extend(line("ij", 0.0, 86.0));
        assert_eq!(hit(&chars, 25.0, 105.0), Some(2));
        // Right of the short line: its last character, not the longer line above.
        assert_eq!(hit(&chars, 70.0, 91.0), Some(9));
        // Below all text.
        assert_eq!(hit(&chars, 5.0, 0.0), Some(8));
        assert_eq!(hit(&[], 5.0, 0.0), None);
    }

    #[test]
    fn a_point_between_lines_stays_in_its_column() {
        // Two columns whose lines are out of step.
        let mut chars = line("left", 0.0, 93.0);
        chars.extend(line("ab", 100.0, 100.0));
        chars.extend(line("cd", 100.0, 86.0));
        // In the gap between the right column's lines, level with the left column's line.
        assert_eq!(hit(&chars, 105.0, 98.5), Some(4));
    }

    #[test]
    fn a_gap_in_one_column_does_not_jump_to_the_other() {
        // The left column is level with a paragraph gap in the right one.
        let mut chars = line("left", 0.0, 100.0);
        chars.extend(line("ab", 100.0, 130.0));
        chars.extend(line("cd", 100.0, 60.0));
        assert_eq!(hit(&chars, 105.0, 105.0), Some(4));
        // Over the left column itself, or between the columns, the level line still wins.
        assert_eq!(hit(&chars, 5.0, 105.0), Some(0));
        assert_eq!(hit(&chars, 60.0, 105.0), Some(3));
    }

    #[test]
    fn a_shift_press_extends_without_dropping_what_was_selected() {
        // A double-clicked word: anchor on its first letter, head on its last.
        let word = Some(Selection {
            anchor: (0, 10),
            head: (0, 14),
        });
        let after = |at| pressed(word, Some((0, at)), true).map(|s| (s.start().1, s.end().1));
        assert_eq!(after(3), Some((3, 14)));
        assert_eq!(after(20), Some((10, 20)));
        assert_eq!(after(12), Some((10, 12)));
        assert_eq!(pressed(word, None, true), word);
        assert_eq!(pressed(word, None, false), None);
        let fresh = pressed(word, Some((1, 2)), false).expect("a new selection");
        assert_eq!((fresh.start(), fresh.end()), ((1, 2), (1, 2)));
    }

    #[test]
    fn a_word_stops_at_spaces_and_punctuation() {
        let chars = line("to be, or", 0.0, 0.0);
        assert_eq!(word_at(&chars, 4), (3, 4));
        assert_eq!(word_at(&chars, 0), (0, 1));
        assert_eq!(word_at(&chars, 8), (7, 8));
        assert_eq!(word_at(&chars, 5), (5, 5));
    }

    #[test]
    fn boxes_merge_into_one_rect_per_line() {
        let mut chars = line("ab", 0.0, 100.0);
        chars.push(TextChar {
            ch: '\n',
            rect: None,
        });
        chars.extend(line("cd", 0.0, 86.0));
        // Far along the same line, as across a gutter.
        chars.extend(line("e", 100.0, 86.0));
        assert_eq!(
            line_rects(&chars),
            [
                (0.0, 100.0, 20.0, 110.0),
                (0.0, 86.0, 20.0, 96.0),
                (100.0, 86.0, 110.0, 96.0),
            ]
        );
    }

    #[test]
    fn selected_text_runs_across_pages_and_says_which_are_missing() {
        let selection = Selection {
            anchor: (2, 1),
            head: (0, 3),
        };
        let mut text = HashMap::from([
            (0, line("an exam\u{2}ple\r\nof", 0.0, 0.0)),
            (2, line("end", 0.0, 0.0)),
        ]);
        assert_eq!(missing_pages(selection, &text), [1]);
        assert_eq!(selected_text(selection, &text), "example\nof\nen");
        text.insert(1, line("middle", 0.0, 0.0));
        assert_eq!(missing_pages(selection, &text), [0u32; 0]);
        assert_eq!(selected_text(selection, &text), "example\nof\nmiddle\nen");
    }

    #[test]
    fn a_word_split_across_lines_keeps_only_a_hyphen_of_its_own() {
        let shown = |words: &str| {
            let chars = line(words, 0.0, 0.0);
            let all = Selection {
                anchor: (0, 0),
                head: (0, chars.len() - 1),
            };
            selected_text(all, &HashMap::from([(0, chars)]))
        };
        assert_eq!(shown("gravi\u{2}tational"), "gravitational");
        assert_eq!(shown("Navier\u{2}Stokes"), "Navier-Stokes");
        assert_eq!(shown("COVID\u{2}19"), "COVID-19");
        // Selected only as far as the end of the line.
        assert_eq!(shown("gravi\u{2}"), "gravi");
    }

    #[test]
    fn a_search_query_is_one_short_line() {
        assert_eq!(search_query(" two\r\nlines  here\n"), "two lines here");
        assert_eq!(search_query(&"é".repeat(500)).chars().count(), 200);
    }

    #[test]
    fn a_selection_covers_whole_pages_between_its_ends() {
        let backwards = Selection {
            anchor: (3, 2),
            head: (1, 5),
        };
        assert_eq!(backwards.range_on(0, 10), 0..0);
        assert_eq!(backwards.range_on(1, 10), 5..10);
        assert_eq!(backwards.range_on(2, 10), 0..10);
        assert_eq!(backwards.range_on(3, 10), 0..3);
        assert_eq!(backwards.range_on(4, 10), 0..0);
    }
}
