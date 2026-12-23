//! Finds the lines of a page's text for the reading ruler, from its characters alone. All of it is
//! pure. Rects are `(left, bottom, right, top)` in the engine's page points.

use engine::TextChar;

use super::super::layout::turn_rect;

type Rect = (f32, f32, f32, f32);

/// How many lines back a part of a formula may belong to.
const LOOK_BACK: usize = 3;
/// Past this many lines (a plot's labels) they are left as wide as they are.
const MOST_LINES: usize = 600;

/// The lines of one page in reading order, each as wide as the column it is in.
pub struct Lines {
    /// As the text reads: turned upright if it runs up or down the page.
    upright: Vec<Rect>,
    sideways: bool,
    /// Whether later lines are further down, once upright.
    falls: bool,
}

/// A run of characters along one line.
struct Piece {
    rect: Rect,
    chars: usize,
}

/// `rect` as it lies once a page of any size is turned; only its place relative to others counts.
fn turn(rect: Rect, turns: u8) -> Rect {
    turn_rect(rect, (0.0, 0.0), turns)
}

fn height(r: Rect) -> f32 {
    r.3 - r.1
}

fn width(r: Rect) -> f32 {
    r.2 - r.0
}

/// How far two rects share height, and width; negative by the gap between them.
fn shared(a: Rect, b: Rect) -> (f32, f32) {
    (a.3.min(b.3) - a.1.max(b.1), a.2.min(b.2) - a.0.max(b.0))
}

fn union(a: Rect, b: Rect) -> Rect {
    (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))
}

impl Lines {
    /// Those of a page that cannot be read.
    pub const fn none() -> Self {
        Self {
            upright: Vec::new(),
            sideways: false,
            falls: true,
        }
    }

    /// The lines of `chars` on a page of this size, before the reader turns it.
    pub fn of(chars: &[TextChar], page: (f32, f32)) -> Self {
        // A cropped page still has the text that was cut off, which nobody can see.
        let on_page = |r: &Rect| {
            let (x, y) = ((r.0 + r.2) / 2.0, (r.1 + r.3) / 2.0);
            (0.0..=page.0).contains(&x) && (0.0..=page.1).contains(&y)
        };
        let boxes = chars.iter().filter(|c| !c.ch.is_whitespace());
        let boxes: Vec<Rect> = boxes.filter_map(|c| c.rect).filter(on_page).collect();
        // A letter's box is taller than wide, unless it lies on its side.
        let lies = |r: &Rect| width(*r) > height(*r);
        let sideways = boxes.iter().filter(|r| lies(r)).count() * 2 > boxes.len();
        // What runs the other way, as a stamp up the margin, is not for reading along.
        let boxes = boxes.into_iter().filter(|r| lies(r) == sideways);
        let turns = u8::from(sideways);
        let lines = lines(pieces(boxes.map(|r| turn(r, turns))));
        let later_is_lower = |pair: &&[Rect]| pair[1].1 < pair[0].1;
        let falls = lines.windows(2).filter(later_is_lower).count() * 2 + 1 >= lines.len();
        Self {
            upright: as_wide_as_columns(lines),
            sideways,
            falls,
        }
    }

    pub fn len(&self) -> usize {
        self.upright.len()
    }

    /// Where line `index` is on the page, with a little room round it.
    pub fn band(&self, index: usize) -> Option<Rect> {
        let &(left, bottom, right, top) = self.upright.get(index)?;
        let room = (top - bottom) * 0.12;
        let upright = (left - room, bottom - room, right + room, top + room);
        Some(turn(upright, self.turns_back()))
    }

    fn turns_back(&self) -> u8 {
        if self.sideways {
            3
        } else {
            0
        }
    }

    /// The line at a point of the page, or the nearest one, in the point's own column if it can.
    pub fn at(&self, point: (f32, f32)) -> Option<usize> {
        self.nearest(point, |_, _| true)
    }

    /// The first line after a point of the page, as a link names the space above what it is to.
    pub fn after(&self, point: (f32, f32)) -> Option<usize> {
        let after = |line: Rect, y: f32| ((line.1 + line.3) / 2.0 < y) == self.falls;
        self.nearest(point, after).or_else(|| self.at(point))
    }

    fn nearest(&self, (x, y): (f32, f32), fits: impl Fn(Rect, f32) -> bool) -> Option<usize> {
        let (x, y, ..) = turn((x, y, x, y), u8::from(self.sideways));
        let distance = |&(left, bottom, right, top): &Rect| {
            let across = (left - x).max(x - right).max(0.0);
            let down = (bottom - y).max(y - top).max(0.0);
            // A gap between paragraphs is wider than the one between columns.
            across * 10.0 + down
        };
        let lines = self.upright.iter().enumerate();
        let lines = lines.filter(|(_, line)| fits(**line, y));
        lines
            .min_by(|(_, a), (_, b)| distance(a).total_cmp(&distance(b)))
            .map(|(i, _)| i)
    }
}

/// Cuts the boxes wherever the next one does not carry on along the same line.
fn pieces(boxes: impl Iterator<Item = Rect>) -> Vec<Piece> {
    let mut runs: Vec<Vec<Rect>> = Vec::new();
    for next in boxes {
        let run = runs.last_mut().filter(|run| {
            run.last().is_some_and(|&last| {
                let small = height(last).min(height(next));
                let (level, across) = shared(last, next);
                level > small * 0.5 && -across < small * 1.5
            })
        });
        match run {
            Some(run) => run.push(next),
            None => runs.push(vec![next]),
        }
    }
    let typical = |run: &[Rect], edge: fn(&Rect) -> f32| {
        let mut edges: Vec<f32> = run.iter().map(edge).collect();
        edges.sort_by(f32::total_cmp);
        edges[edges.len() / 2]
    };
    let piece = |run: Vec<Rect>| {
        let (bottom, top) = (typical(&run, |r| r.1), typical(&run, |r| r.3));
        // Room for what is raised or lowered, but not for a font that claims far too much.
        let most = (top - bottom) * 0.6;
        let inside = |r: &Rect| (r.0, r.1.max(bottom - most), r.2, r.3.min(top + most));
        let start = (f32::MAX, bottom, f32::MIN, top);
        Piece {
            chars: run.len(),
            rect: run.iter().map(inside).fold(start, union),
        }
    };
    runs.into_iter().map(piece).collect()
}

/// Whether two pieces are level, or one is half of a fraction beside the other: lines of text are
/// above one another.
fn beside(a: Rect, b: Rect) -> bool {
    let (level, across) = shared(a, b);
    let low = height(a).min(height(b));
    level > low * 0.5 || (level > low * 0.15 && across < low * 0.2)
}

/// Whether `small` is a limit over or under the sign `big`.
fn is_limit(small: Rect, big: Rect) -> bool {
    let (level, across) = shared(small, big);
    height(small) < height(big) * 0.8
        && width(small) <= height(big) * 4.0
        && across > width(small) * 0.5
        && level > -height(big) * 0.3
}

/// Joins the pieces of each line. Only pieces read one after another are, so that a line does not
/// run on into the next column.
fn lines(pieces: Vec<Piece>) -> Vec<Rect> {
    let mut lines: Vec<Vec<Piece>> = Vec::new();
    for piece in pieces {
        let new = piece.rect;
        let mut found = Vec::new();
        let mut hangs_on = None;
        for (i, earlier) in lines.iter().enumerate().rev().take(LOOK_BACK) {
            // Only a limit not yet in a line: a subscript is as near to the line below its own.
            let limit = earlier.len() == 1 && is_limit(earlier[0].rect, new);
            let joined = limit || earlier.iter().any(|p| beside(p.rect, new));
            if joined {
                found.push(i);
            } else if hangs_on.is_none() && earlier.iter().any(|p| is_limit(new, p.rect)) {
                hangs_on = Some(i);
            }
            // Past a short one, as a limit, the line itself may still be to come.
            let all = earlier.iter().map(|p| p.rect).reduce(union);
            let short = all.is_some_and(|all| width(all) <= height(new) * 4.0);
            if !joined && !short {
                break;
            }
        }
        // Nor is a raised sign of this line a limit of the one above.
        if found.is_empty() {
            found.extend(hangs_on);
        }
        let mut line = vec![piece];
        // From the last to the first, whose place they take.
        for i in &found {
            let mut earlier = lines.remove(*i);
            earlier.append(&mut line);
            line = earlier;
        }
        match found.last() {
            Some(&first) => lines.insert(first, line),
            None => lines.push(line),
        }
    }
    lines.iter().filter_map(|line| extent(line)).collect()
}

fn extent(line: &[Piece]) -> Option<Rect> {
    let main = line.iter().max_by_key(|p| p.chars)?.rect;
    // A drop cap widens the line, but reaches down past it.
    let parts = line.iter().map(|p| match p.rect {
        r if height(r) > height(main) * 1.8 => (r.0, main.1, r.2, main.3),
        r => r,
    });
    Some(parts.fold(main, union))
}

/// Widens each line to its column, so that the band keeps its width at the end of a paragraph.
fn as_wide_as_columns(lines: Vec<Rect>) -> Vec<Rect> {
    let Some(all) = lines.iter().copied().reduce(union) else {
        return lines;
    };
    if lines.len() > MOST_LINES {
        return lines;
    }
    let level = |a: Rect, b: Rect| shared(a, b).0 > height(a).min(height(b)) * 0.3;
    // The gaps between columns: level lines of some length with nothing between them.
    let mut gaps = Vec::new();
    let long: Vec<Rect> = lines
        .iter()
        .copied()
        .filter(|&r| width(r) >= width(all) * 0.2)
        .collect();
    for &a in &long {
        let right_of_a = long.iter().filter(|b| b.0 >= a.2 && level(a, **b));
        gaps.extend(right_of_a.map(|b| (a.2, b.0)));
    }
    // A title over two columns must not make them one.
    let spans = |r: Rect| gaps.iter().any(|&(from, to)| r.0 < from && r.2 > to);
    let (over, within): (Vec<Rect>, Vec<Rect>) = lines.iter().copied().partition(|r| spans(*r));
    let (over, within) = (columns(over, &gaps), columns(within, &gaps));

    let widened = |line: &Rect| {
        let columns = if spans(*line) { &over } else { &within };
        let column = columns.iter().find(|c| c.0 <= line.0 && line.2 <= c.1);
        let (mut left, mut right) = column.copied().unwrap_or((line.0, line.2));
        for beside in lines.iter().filter(|other| level(*line, **other)) {
            if beside.0 >= line.2 {
                right = right.min((line.2 + beside.0) / 2.0);
            } else if beside.2 <= line.0 {
                left = left.max((line.0 + beside.2) / 2.0);
            }
        }
        (left, line.1, right, line.3)
    };
    lines.iter().map(widened).collect()
}

/// The stretches from left to right that `lines` cover between them. Without one of the `gaps` of
/// the page between, two are one: a centred formula is in the column of the text above it.
fn columns(mut lines: Vec<Rect>, gaps: &[(f32, f32)]) -> Vec<(f32, f32)> {
    let apart = |a: f32, b: f32| b >= a && gaps.iter().any(|&(from, to)| from <= b && to >= a);
    lines.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut columns: Vec<(f32, f32)> = Vec::new();
    for line in lines {
        match columns.last_mut() {
            Some(last) if !apart(last.1, line.0) => last.1 = last.1.max(line.2),
            _ => columns.push((line.0, line.2)),
        }
    }
    columns
}

#[cfg(test)]
mod tests;
