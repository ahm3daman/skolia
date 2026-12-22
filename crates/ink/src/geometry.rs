//! From samples to what is painted: a smoothed centre line with a width at every point, and that
//! line as triangles. The newest sample is never moved, so smoothing adds no lag.

use std::f32::consts::TAU;

use crate::{Brush, Sample};

/// Samples closer than this to the last point kept, in points, add nothing but jitter.
const MIN_GAP: f32 = 0.25;
/// A longer step than this is filled in along a curve.
const MAX_STEP: f32 = 1.5;
/// A turn sharper than this (its cosine) gets a round joint instead of a flat one.
const ROUND_TURN: f32 = 0.87;

/// A point of the drawn line and half the width there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Node {
    pub x: f32,
    pub y: f32,
    pub radius: f32,
}

fn gap(a: Node, b: Node) -> f32 {
    (b.x - a.x).hypot(b.y - a.y)
}

/// The line a brush leaves through `samples`.
pub fn centerline(brush: &Brush, samples: &[Sample]) -> Vec<Node> {
    let node = |s: &Sample| Node {
        x: s.x,
        y: s.y,
        radius: brush.width_at(s.pressure) / 2.0,
    };
    let mut kept: Vec<Node> = Vec::with_capacity(samples.len());
    for next in samples.iter().map(node) {
        match kept.last_mut() {
            // A pen resting in one spot still presses harder or softer.
            Some(last) if gap(*last, next) < MIN_GAP => last.radius = next.radius,
            _ => kept.push(next),
        }
    }
    // The line must end where the pen is, however small the last move.
    if let Some(newest) = samples.last().map(node) {
        match kept.as_mut_slice() {
            [only] if gap(*only, newest) > 0.0 => kept.push(newest),
            [_, .., end] => *end = newest,
            _ => {}
        }
    }
    curved(&eased(&kept))
}

/// Each inner point drawn a little towards its neighbours.
fn eased(line: &[Node]) -> Vec<Node> {
    let mut out = line.to_vec();
    for (i, three) in line.windows(3).enumerate() {
        let mix = |f: fn(Node) -> f32| (f(three[0]) + 2.0 * f(three[1]) + f(three[2])) / 4.0;
        out[i + 1] = Node {
            x: mix(|n| n.x),
            y: mix(|n| n.y),
            radius: mix(|n| n.radius),
        };
    }
    out
}

/// Long steps filled in along a Catmull-Rom curve through the points.
fn curved(line: &[Node]) -> Vec<Node> {
    let mut out = Vec::with_capacity(line.len());
    for i in 0..line.len() {
        let p1 = line[i];
        out.push(p1);
        let Some(&p2) = line.get(i + 1) else {
            break;
        };
        let p0 = line[i.saturating_sub(1)];
        let p3 = *line.get(i + 2).unwrap_or(&p2);
        let steps = (gap(p1, p2) / MAX_STEP).ceil() as usize;
        for step in 1..steps {
            let t = step as f32 / steps as f32;
            let spline = |a: f32, b: f32, c: f32, d: f32| {
                0.5 * (2.0 * b
                    + (c - a) * t
                    + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t
                    + (3.0 * b - a - 3.0 * c + d) * t * t * t)
            };
            out.push(Node {
                x: spline(p0.x, p1.x, p2.x, p3.x),
                y: spline(p0.y, p1.y, p2.y, p3.y),
                radius: p1.radius + (p2.radius - p1.radius) * t,
            });
        }
    }
    out
}

/// A step's direction and its two corners at the far end.
type Step = ((f32, f32), [[f32; 2]; 2]);

/// The line as triangles, three corners each, with round ends. They overlap one another, so
/// whoever paints them must blend each pixel once.
pub fn triangles(line: &[Node]) -> Vec<[f32; 2]> {
    let mut out = Vec::new();
    let (Some(&first), Some(&last)) = (line.first(), line.last()) else {
        return out;
    };
    disc(&mut out, first);
    if line.len() > 1 {
        disc(&mut out, last);
    }
    let mut before: Option<Step> = None;
    for pair in line.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let length = gap(a, b);
        if length <= f32::EPSILON {
            continue;
        }
        let (dx, dy) = ((b.x - a.x) / length, (b.y - a.y) / length);
        let side = |n: Node, sign: f32| [n.x - dy * n.radius * sign, n.y + dx * n.radius * sign];
        let (a_left, a_right) = (side(a, 1.0), side(a, -1.0));
        let (b_left, b_right) = (side(b, 1.0), side(b, -1.0));
        out.extend([a_left, a_right, b_right, a_left, b_right, b_left]);
        if let Some(((px, py), [left, right])) = before {
            if px * dx + py * dy < ROUND_TURN {
                disc(&mut out, a);
            } else {
                // Fills the wedge the turn opens on its outer side.
                let centre = [a.x, a.y];
                out.extend([centre, left, a_left, centre, right, a_right]);
            }
        }
        before = Some(((dx, dy), [b_left, b_right]));
    }
    out
}

fn disc(out: &mut Vec<[f32; 2]>, at: Node) {
    let sides = (8.0 + 4.0 * at.radius).clamp(12.0, 32.0) as u32;
    let rim = |i: u32| {
        let (sin, cos) = (TAU * i as f32 / sides as f32).sin_cos();
        [at.x + at.radius * cos, at.y + at.radius * sin]
    };
    for i in 0..sides {
        out.extend([[at.x, at.y], rim(i), rim(i + 1)]);
    }
}

/// Whether an eraser of `radius` moving from `a` to `b` touches the line.
pub fn touches(line: &[Node], a: (f32, f32), b: (f32, f32), radius: f32) -> bool {
    let reach = |n: Node| radius + n.radius;
    match line {
        [only] => distance((only.x, only.y), a, b) <= reach(*only),
        _ => line.windows(2).any(|pair| {
            let (p, q) = ((pair[0].x, pair[0].y), (pair[1].x, pair[1].y));
            let near = reach(pair[0]).max(reach(pair[1]));
            crosses(p, q, a, b)
                || distance(p, a, b) <= near
                || distance(q, a, b) <= near
                || distance(a, p, q) <= near
                || distance(b, p, q) <= near
        }),
    }
}

/// How far `p` is from the segment `a` to `b`.
fn distance(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (abx, aby) = (b.0 - a.0, b.1 - a.1);
    let length = abx * abx + aby * aby;
    let along = if length > 0.0 {
        (((p.0 - a.0) * abx + (p.1 - a.1) * aby) / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p.0 - a.0 - abx * along).hypot(p.1 - a.1 - aby * along)
}

/// Whether segments `p`-`q` and `a`-`b` cross each other.
fn crosses(p: (f32, f32), q: (f32, f32), a: (f32, f32), b: (f32, f32)) -> bool {
    let turn = |o: (f32, f32), u: (f32, f32), v: (f32, f32)| {
        (u.0 - o.0) * (v.1 - o.1) - (u.1 - o.1) * (v.0 - o.0)
    };
    turn(p, q, a) * turn(p, q, b) < 0.0 && turn(a, b, p) * turn(a, b, q) < 0.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Kind;

    fn samples(points: &[(f32, f32)]) -> Vec<Sample> {
        let sample = |&(x, y): &(f32, f32)| Sample {
            x,
            y,
            pressure: 0.5,
            time: 0.0,
        };
        points.iter().map(sample).collect()
    }

    fn line(points: &[(f32, f32)]) -> Vec<Node> {
        centerline(&Brush::new(Kind::Pen, [0; 3]), &samples(points))
    }

    #[test]
    fn the_line_starts_and_ends_on_the_first_and_newest_samples() {
        let drawn = line(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (10.1, 10.05)]);
        assert_eq!((drawn[0].x, drawn[0].y), (0.0, 0.0));
        let end = drawn[drawn.len() - 1];
        assert_eq!((end.x, end.y), (10.1, 10.05), "no lag");
    }

    #[test]
    fn a_dot_is_one_point_and_a_tiny_move_reaches_the_pen() {
        assert_eq!(line(&[(1.0, 1.0)]).len(), 1);
        assert_eq!(line(&[(1.0, 1.0), (1.0, 1.0)]).len(), 1);
        assert_eq!(
            line(&[(1.0, 1.0), (1.1, 1.0)]).last().map(|n| n.x),
            Some(1.1)
        );
    }

    #[test]
    fn a_resting_pen_takes_the_latest_pressure() {
        let pen = Brush::new(Kind::Pen, [0; 3]);
        let mut resting = samples(&[(1.0, 1.0), (1.05, 1.0), (1.0, 1.05)]);
        resting[2].pressure = 1.0;
        assert_eq!(centerline(&pen, &resting)[0].radius, pen.width / 2.0);
    }

    #[test]
    fn long_steps_are_filled_in_smoothly() {
        let drawn = line(&[(0.0, 0.0), (20.0, 0.0), (40.0, 0.0)]);
        // A curve's parameter is not its length, so a piece may run somewhat over.
        assert!(drawn.windows(2).all(|p| gap(p[0], p[1]) <= MAX_STEP * 1.5));
        assert!(drawn.iter().all(|n| n.y == 0.0));
    }

    /// Whether `at` lies in any of the triangles.
    fn covered(mesh: &[[f32; 2]], at: (f32, f32)) -> bool {
        mesh.as_chunks::<3>().0.iter().any(|[a, b, c]| {
            let side = |p: [f32; 2], q: [f32; 2]| {
                (q[0] - p[0]) * (at.1 - p[1]) - (q[1] - p[1]) * (at.0 - p[0])
            };
            let sides = [side(*a, *b), side(*b, *c), side(*c, *a)];
            sides.iter().all(|&s| s >= -1e-4) || sides.iter().all(|&s| s <= 1e-4)
        })
    }

    #[test]
    fn the_triangles_cover_the_whole_width_round_a_corner() {
        let node = |x, y| Node { x, y, radius: 2.0 };
        let turn = [node(0.0, 0.0), node(10.0, 0.0), node(10.0, 10.0)];
        let mesh = triangles(&turn);
        // Along the line, near both edges, and on the outside of the corner.
        for at in [
            (5.0, 1.9),
            (5.0, -1.9),
            (11.9, 5.0),
            (8.1, 5.0),
            (11.3, -1.3),
        ] {
            assert!(covered(&mesh, at), "{at:?}");
        }
        assert!(covered(&mesh, (-1.9, 0.0)), "round end");
        assert!(!covered(&mesh, (5.0, 2.5)));
        assert!(triangles(&[]).is_empty());
        assert!(covered(&triangles(&turn[..1]), (0.0, 1.9)), "a dot");
    }

    #[test]
    fn an_eraser_takes_what_it_touches_or_sweeps_across() {
        let drawn = [
            Node {
                x: 0.0,
                y: 0.0,
                radius: 1.0,
            },
            Node {
                x: 100.0,
                y: 0.0,
                radius: 1.0,
            },
        ];
        assert!(touches(&drawn, (50.0, 3.0), (50.0, 3.0), 3.0));
        assert!(!touches(&drawn, (50.0, 9.0), (50.0, 9.0), 3.0));
        // Fast enough to jump over the line between two samples.
        assert!(touches(&drawn, (50.0, 40.0), (50.0, -40.0), 1.0));
        assert!(touches(&drawn[..1], (0.0, 2.0), (0.0, 2.0), 1.5));
        assert!(!touches(&[], (0.0, 0.0), (0.0, 0.0), 9.0));
    }
}
