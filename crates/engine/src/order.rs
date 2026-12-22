//! Putting a page's characters into reading order. A selection is a range of them, so a file
//! that stores its formulas after all its words (Chrome's "print to PDF" does) would otherwise
//! select and copy far more than what lies between the two ends.

use crate::TextChar;

/// A character as Pdfium stores it, and whether it is written level.
pub(crate) type StoredChar = (TextChar, bool);

/// Past this many pieces (a plot drawn with font markers) comparing them all is too slow.
const MOST_PIECES: usize = 5_000;

/// A run of characters the file stores together that reads left to right along one baseline.
struct Piece {
    chars: Vec<TextChar>,
    left: f32,
    right: f32,
    /// The typical bottom and top of its boxes, so one tall sign does not widen the line.
    bottom: f32,
    top: f32,
    level: bool,
}

impl Piece {
    fn middle(&self) -> f32 {
        (self.bottom + self.top) / 2.0
    }

    fn height(&self) -> f32 {
        self.top - self.bottom
    }
}

/// Pieces that touch along one baseline, in left to right order.
struct Line {
    pieces: Vec<usize>,
    left: f32,
    right: f32,
    bottom: f32,
    top: f32,
    level: bool,
}

impl Line {
    fn middle(&self) -> f32 {
        (self.bottom + self.top) / 2.0
    }

    fn height(&self) -> f32 {
        self.top - self.bottom
    }

    fn shares_columns(&self, other: &Line) -> bool {
        self.left < other.right && other.left < self.right
    }

    /// Too short to be a line of text: a limit, a denominator, the first word before a formula.
    fn short(&self) -> bool {
        self.right - self.left <= 3.0 * self.height()
    }
}

/// `chars` in reading order, or untouched if the file never goes back up the page to add to it.
/// The file's order decides between columns; only what it stores out of place is moved.
///
/// shortcut: stacked parts (limits, fractions) read as lines of their own; a formula stored last
/// at the foot of a left column stays after the right one; right-to-left pages are left alone.
pub(crate) fn reading_order(chars: Vec<StoredChar>) -> Vec<TextChar> {
    let right_to_left = |c: char| matches!(c, '\u{590}'..='\u{8FF}' | '\u{FB1D}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFC}');
    let pieces = pieces(&chars);
    if chars.iter().any(|(c, _)| right_to_left(c.ch))
        || pieces.len() > MOST_PIECES
        || !goes_back(&pieces)
    {
        return chars.into_iter().map(|(c, _)| c).collect();
    }
    let lines = lines(&pieces);
    write_out(&pieces, &lines, &place(&lines))
}

/// Whether something is stored after text well below it in the same columns. This looks at
/// pieces rather than lines, so one wrong join across a gutter cannot set it off.
fn goes_back(pieces: &[Piece]) -> bool {
    pieces.iter().enumerate().any(|(i, piece)| {
        piece.level
            && pieces[..i].iter().any(|other| {
                // A limit or a denominator is a short thing under its line, not a later line.
                other.level
                    && other.right - other.left > 3.0 * other.height()
                    && piece.middle() > other.middle() + piece.height()
                    && piece.left < other.right
                    && other.left < piece.right
            })
    })
}

/// Cuts the stored characters wherever the next one does not carry on along the same baseline.
/// Line breaks Pdfium made up are dropped; `write_out` makes its own.
fn pieces(chars: &[StoredChar]) -> Vec<Piece> {
    let mut runs: Vec<(Vec<TextChar>, bool)> = Vec::new();
    let mut last: Option<(f32, f32, f32, f32)> = None;
    for &(c, level) in chars {
        if c.rect.is_none() && matches!(c.ch, '\r' | '\n') {
            continue;
        }
        let carries_on = runs.last().is_some_and(|run| match (last, c.rect) {
            // A space Pdfium made up has no box and no direction of its own.
            (_, None) => true,
            _ if run.1 != level => false,
            (Some(a), Some(b)) if level => {
                let height = (a.3 - a.1).min(b.3 - b.1);
                a.3.min(b.3) - a.1.max(b.1) > height * 0.5
                    && b.0 > a.2 - height * 0.5
                    && b.0 - a.2 < height * 0.5
            }
            _ => true,
        });
        match runs.last_mut() {
            Some(run) if carries_on => run.0.push(c),
            _ => runs.push((vec![c], level)),
        }
        last = c.rect.or(last);
    }
    runs.into_iter()
        .filter_map(|(chars, level)| piece(chars, level))
        .collect()
}

/// `None` for a run without a single box, which has no place on the page.
fn piece(chars: Vec<TextChar>, level: bool) -> Option<Piece> {
    let boxes: Vec<_> = chars.iter().filter_map(|c| c.rect).collect();
    let typical = |mut edges: Vec<f32>| {
        edges.sort_by(f32::total_cmp);
        edges.get(edges.len() / 2).copied()
    };
    Some(Piece {
        left: boxes.iter().map(|b| b.0).reduce(f32::min)?,
        right: boxes.iter().map(|b| b.2).reduce(f32::max)?,
        bottom: typical(boxes.iter().map(|b| b.1).collect())?,
        top: typical(boxes.iter().map(|b| b.3).collect())?,
        chars,
        level,
    })
}

/// Whether `chars` spell a bracketed number, such as "(10)" or "(3.2)".
fn is_number(chars: &[TextChar]) -> bool {
    let text: String = chars.iter().map(|c| c.ch).collect();
    let inner = text
        .trim()
        .strip_prefix('(')
        .and_then(|t| t.strip_suffix(')'));
    inner.is_some_and(|n| {
        n.len() <= 6
            && n.contains(|c: char| c.is_ascii_digit())
            && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '.')
    })
}

/// Groups the pieces that touch. The gap allowed is narrower than the space between two
/// columns.
fn lines(pieces: &[Piece]) -> Vec<Line> {
    let height = |a: &Piece, b: &Piece| a.height().min(b.height());
    let same_baseline = |a: &Piece, b: &Piece| {
        a.level && b.level && a.top.min(b.top) - a.bottom.max(b.bottom) > height(a, b) * 0.35
    };
    let touch = |a: &Piece, b: &Piece| {
        // The gap goes by the taller of the two, as a subscript's own height says little, but
        // a big heading must not reach across a gutter.
        let reach = (height(a, b) * 1.5).min(a.height().max(b.height())) * 0.5;
        same_baseline(a, b) && a.left.max(b.left) - a.right.min(b.right) < reach
    };
    // Union-find: each piece points towards the first piece of its group.
    let mut parent: Vec<usize> = (0..pieces.len()).collect();
    let root = |parent: &[usize], mut i: usize| {
        while parent[i] != i {
            i = parent[i];
        }
        i
    };
    let join = |parent: &mut Vec<usize>, a: usize, b: usize| {
        let (a, b) = (root(parent, a), root(parent, b));
        parent[a.max(b)] = a.min(b);
    };
    let mut alone = vec![true; pieces.len()];
    for b in 1..pieces.len() {
        for a in 0..b {
            if touch(&pieces[a], &pieces[b]) {
                join(&mut parent, a, b);
                (alone[a], alone[b]) = (false, false);
            }
        }
    }
    // An equation number stands far from its equation: it joins whatever is nearest on its left.
    // One with text soon after it is a list label, or has a second column beside it.
    for (b, number) in pieces.iter().enumerate() {
        if !alone[b] || !is_number(&number.chars) {
            continue;
        }
        let followed = pieces.iter().any(|a| {
            same_baseline(a, number)
                && a.left >= number.right
                && a.left - number.right < 2.0 * height(a, number)
        });
        let nearest = (0..pieces.len())
            .filter(|&a| same_baseline(&pieces[a], number) && pieces[a].right <= number.left)
            .max_by(|&a, &c| pieces[a].right.total_cmp(&pieces[c].right));
        if let Some(a) = nearest.filter(|_| !followed) {
            join(&mut parent, a, b);
        }
    }

    let mut lines: Vec<Line> = Vec::new();
    let mut line_of = Vec::with_capacity(pieces.len());
    for (i, piece) in pieces.iter().enumerate() {
        let first = root(&parent, i);
        if first == i {
            line_of.push(lines.len());
            lines.push(Line {
                pieces: Vec::new(),
                left: f32::MAX,
                right: f32::MIN,
                bottom: 0.0,
                top: 0.0,
                level: piece.level,
            });
        } else {
            line_of.push(line_of[first]);
        }
        let line = &mut lines[line_of[i]];
        line.pieces.push(i);
        line.left = line.left.min(piece.left);
        line.right = line.right.max(piece.right);
    }
    for line in &mut lines {
        // The longest piece sets the line's height, not an accent or a subscript.
        if let Some(&longest) = line.pieces.iter().max_by_key(|&&i| pieces[i].chars.len()) {
            (line.bottom, line.top) = (pieces[longest].bottom, pieces[longest].top);
        }
        line.pieces
            .sort_by(|&a, &b| pieces[a].left.total_cmp(&pieces[b].left));
    }
    lines
}

/// The order of `lines`, which arrive as the file first mentions them. One that belongs further
/// up its column is moved there; the rest keep their turn.
fn place(lines: &[Line]) -> Vec<usize> {
    let mut placed: Vec<usize> = Vec::with_capacity(lines.len());
    for (i, line) in lines.iter().enumerate() {
        let margin = line.height() / 2.0;
        let is_below = |&other: &usize| {
            let other = &lines[other];
            other.level && other.shares_columns(line) && other.middle() < line.middle() - margin
        };
        if !line.level || !placed.iter().any(is_below) {
            placed.push(i);
            continue;
        }
        // Before the first line under it, or beside it and further right.
        let comes_after = |other: &usize| {
            let beside = (lines[*other].middle() - line.middle()).abs() <= margin;
            is_below(other) || (beside && lines[*other].left >= line.right - margin)
        };
        let mut at = placed.iter().position(comes_after).unwrap_or(placed.len());
        // What it goes before may be the middle of a row, after a part too short to share its
        // columns.
        while let Some(&found) = placed.get(at) {
            let earlier = at.checked_sub(1).map(|i| &lines[placed[i]]);
            match earlier {
                Some(e) if e.short() && (e.middle() - lines[found].middle()).abs() <= margin => {
                    at -= 1;
                }
                _ => break,
            }
        }
        placed.insert(at, i);
    }
    placed
}

/// The characters line by line, with the spaces and line breaks that the new order needs.
fn write_out(pieces: &[Piece], lines: &[Line], order: &[usize]) -> Vec<TextChar> {
    let made_up = |ch| TextChar { ch, rect: None };
    let mut out: Vec<TextChar> = Vec::new();
    let mut previous: Option<(&Line, &Piece)> = None;
    for &i in order {
        let line = &lines[i];
        for &p in &line.pieces {
            let piece = &pieces[p];
            if let Some((last_line, last)) = previous {
                let along = (last_line.middle() - line.middle()).abs() <= line.height() / 2.0
                    && piece.left >= last.left;
                let spaced = out.last().is_some_and(|c| c.ch.is_whitespace())
                    || piece.chars.first().is_some_and(|c| c.ch.is_whitespace());
                if !along {
                    // Pdfium ends a hyphenated line with U+0002, and its word carries on.
                    if out.last().is_some_and(|c| c.ch != '\u{2}') {
                        out.push(made_up('\n'));
                    }
                } else if !spaced && piece.left - last.right > line.height() * 0.2 {
                    out.push(made_up(' '));
                }
            }
            out.extend_from_slice(&piece.chars);
            previous = Some((line, piece));
        }
    }
    out
}

#[cfg(test)]
mod tests;
