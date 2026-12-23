//! A pen stroke as the PDF is to hold it (ADR-0009): its centre line, and the outline that is
//! filled to draw it, both thinned to what shows.

use engine::{InkStroke, Piece};

/// A point of the drawn line and half the line's width there, on the page as displayed.
pub type Point = (f32, f32, f32);

/// How far either edge of the thinned line may stray from the one drawn, in points.
const THIN: f32 = 0.1;
/// A bend is rounded off where a flat joint would fall this far inside the round edge, in points.
const ROUND_WITHIN: f32 = 0.05;

/// The stroke named `id` to write for `line`, or `None` if there is nothing to draw. With
/// `multiply`, what is under it stays dark.
pub fn ink_stroke(
    id: &str,
    page_index: u32,
    line: &[Point],
    color: [u8; 3],
    opacity: f32,
    multiply: bool,
) -> Option<InkStroke> {
    let points = thinned(&apart(line), THIN);
    let widest = points.iter().map(|p| 2.0 * p.2).reduce(f32::max)?;
    // A line with no length shows nothing in a reader that draws it again.
    let centre = match points[..] {
        [(x, y, r)] => vec![(x - r, y), (x + r, y)],
        _ => points.iter().map(|&(x, y, _)| (x, y)).collect(),
    };
    Some(InkStroke {
        id: id.to_owned(),
        page_index,
        color,
        opacity: opacity.clamp(0.0, 1.0),
        multiply,
        width: widest,
        line: centre,
        outline: outline(&points),
    })
}

/// `line` without what is not a number, and with points on one spot made one, the widest: a
/// piece with no length has no heading for the joints beside it.
fn apart(line: &[Point]) -> Vec<Point> {
    let mut out: Vec<Point> = Vec::with_capacity(line.len());
    for &(x, y, r) in line {
        if !(x.is_finite() && y.is_finite() && r.is_finite()) {
            continue;
        }
        match out.last_mut() {
            Some(last) if (last.0, last.1) == (x, y) => last.2 = last.2.max(r),
            _ => out.push((x, y, r)),
        }
    }
    out
}

/// How far either edge at `p` is from the straight piece `a` to `b`.
fn stray(p: Point, a: Point, b: Point) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let along = ((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy).max(f32::EPSILON);
    let along = along.clamp(0.0, 1.0);
    let off = (p.0 - a.0 - along * dx).hypot(p.1 - a.1 - along * dy);
    off + (p.2 - a.2 - (b.2 - a.2) * along).abs()
}

/// The fewest points that hold both edges of the line within `limit` (Douglas-Peucker).
fn thinned(line: &[Point], limit: f32) -> Vec<Point> {
    if line.len() < 3 {
        return line.to_vec();
    }
    let mut keep = vec![false; line.len()];
    keep[0] = true;
    keep[line.len() - 1] = true;
    let mut pieces = vec![(0, line.len() - 1)];
    while let Some((from, to)) = pieces.pop() {
        let worst = (from + 1..to)
            .map(|i| (i, stray(line[i], line[from], line[to])))
            .max_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((i, _)) = worst.filter(|&(_, far)| far > limit) {
            keep[i] = true;
            pieces.extend([(from, i), (i, to)]);
        }
    }
    let kept = line.iter().zip(keep);
    kept.filter_map(|(&p, keep)| keep.then_some(p)).collect()
}

/// A four-sided piece between neighbouring points, and at each point a circle where the line
/// ends or bends sharply and a triangle on the outer side of the bend elsewhere. All turn the
/// same way, so one non-zero fill paints their union once.
fn outline(line: &[Point]) -> Vec<Piece> {
    // The left-hand normal of the step from `a` to `b`, `length` long.
    let normal = |a: Point, b: Point, length: f32| {
        let step = (b.0 - a.0).hypot(b.1 - a.1).max(f32::EPSILON);
        (-(b.1 - a.1) / step * length, (b.0 - a.0) / step * length)
    };
    let mut pieces = Vec::with_capacity(2 * line.len());
    for (i, &(x, y, r)) in line.iter().enumerate() {
        let circle = Piece::Circle {
            center: (x, y),
            radius: r,
        };
        let (Some(before), Some(&after)) = (i.checked_sub(1), line.get(i + 1)) else {
            pieces.push(circle);
            continue;
        };
        let into = normal(line[before], line[i], r);
        let onward = normal(line[i], after, r);
        let cross = into.0 * onward.1 - into.1 * onward.0;
        let turn = cross.atan2(into.0 * onward.0 + into.1 * onward.1);
        if r * (1.0 - (turn / 2.0).cos()) > ROUND_WITHIN {
            pieces.push(circle);
            continue;
        }
        let (first, second) = if cross > 0.0 {
            ((-into.0, -into.1), (-onward.0, -onward.1))
        } else {
            (onward, into)
        };
        pieces.push(Piece::Polygon(vec![
            (x, y),
            (x + first.0, y + first.1),
            (x + second.0, y + second.1),
        ]));
    }
    for pair in line.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let (n0, n1) = (normal(a, b, a.2), normal(a, b, b.2));
        pieces.push(Piece::Polygon(vec![
            (a.0 - n0.0, a.1 - n0.1),
            (b.0 - n1.0, b.1 - n1.1),
            (b.0 + n1.0, b.1 + n1.1),
            (a.0 + n0.0, a.1 + n0.1),
        ]));
    }
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wave() -> Vec<Point> {
        (0..400)
            .map(|i| {
                let t = i as f32 * 0.5;
                (t, 10.0 * (t / 8.0).sin(), 0.5 + (t / 30.0).sin().abs())
            })
            .collect()
    }

    /// Twice the signed area: positive for a shape that turns anticlockwise.
    fn area(shape: &[(f32, f32)]) -> f32 {
        let next = shape.iter().cycle().skip(1);
        let edges = shape.iter().zip(next);
        edges.map(|(a, b)| a.0 * b.1 - b.0 * a.1).sum()
    }

    #[test]
    fn thinning_drops_points_and_keeps_both_edges_close() {
        let line = wave();
        let kept = thinned(&line, THIN);
        assert!(kept.len() < line.len() / 2, "{}", kept.len());
        assert_eq!((kept.first(), kept.last()), (line.first(), line.last()));
        for &p in &line {
            let near = kept.windows(2).map(|k| stray(p, k[0], k[1]));
            assert!(near.fold(f32::MAX, f32::min) <= THIN + 1e-4, "{p:?}");
        }
    }

    #[test]
    fn every_shape_turns_the_same_way() {
        let pieces = outline(&apart(&wave()));
        let polygons = pieces.iter().filter_map(|p| match p {
            Piece::Polygon(points) => Some(points),
            Piece::Circle { .. } => None,
        });
        // Circles are drawn anticlockwise by the engine.
        for points in polygons {
            assert!(area(points) > -1e-3, "{points:?}");
        }
    }

    #[test]
    fn a_dot_is_a_circle_with_a_line_as_long_as_it_is_wide() {
        let spot = (5.0, 6.0, 1.5);
        let dot = ink_stroke("a", 2, &[spot, spot], [1, 2, 3], 2.0, false).expect("a dot");
        assert_eq!(dot.line, [(3.5, 6.0), (6.5, 6.0)]);
        assert_eq!((dot.width, dot.opacity, dot.page_index), (3.0, 1.0, 2));
        assert_eq!(
            dot.outline,
            [Piece::Circle {
                center: (5.0, 6.0),
                radius: 1.5
            }]
        );
        assert_eq!(ink_stroke("a", 0, &[], [0; 3], 1.0, false), None);
        let not_numbers = [(f32::NAN, 0.0, 1.0)];
        assert_eq!(ink_stroke("a", 0, &not_numbers, [0; 3], 1.0, false), None);
    }
}
