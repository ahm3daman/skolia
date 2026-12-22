//! How much smaller ink gets when samples are dropped before it is drawn, and how far the line
//! then strays from the one the pen made.

use super::*;

const COUNT: usize = 2000;

/// Small joined loops, like handwriting, about half a point between samples, with a little shake.
fn handwriting() -> Vec<Sample> {
    (0..COUNT)
        .map(|i| {
            let t = i as f32 / (COUNT - 1) as f32;
            let turn = t * 40.0 * std::f32::consts::TAU;
            let shake = (i as f32 * 12.9898).sin() * 0.03;
            (
                80.0 + 400.0 * t + 3.5 * turn.sin() + shake,
                200.0 + 4.0 * turn.cos() - shake,
                0.6 + 1.2 * (t * 25.0).sin().abs(),
            )
        })
        .collect()
}

/// Drops samples nearer than `gap` to the last one kept, unless the width has changed.
fn by_gap(samples: &[Sample], gap: f32) -> Vec<Sample> {
    let mut kept = vec![samples[0]];
    for &(x, y, w) in &samples[1..samples.len() - 1] {
        let last = kept[kept.len() - 1];
        if (x - last.0).hypot(y - last.1) >= gap || (w - last.2).abs() > 0.2 {
            kept.push((x, y, w));
        }
    }
    kept.push(samples[samples.len() - 1]);
    kept
}

/// How far `p` is from the piece `a` to `b`, and how far along that piece the nearest point is.
fn off(p: Sample, a: Sample, b: Sample) -> (f32, f32) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let along = ((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy).max(f32::EPSILON);
    let along = along.clamp(0.0, 1.0);
    (
        (p.0 - a.0 - along * dx).hypot(p.1 - a.1 - along * dy),
        along,
    )
}

/// Keeps the fewest samples (Douglas-Peucker) that hold both edges of the line within `limit`.
fn by_error(samples: &[Sample], limit: f32) -> Vec<Sample> {
    let (first, last) = (samples[0], samples[samples.len() - 1]);
    let worst = (1..samples.len().saturating_sub(1))
        .map(|i| {
            let p = samples[i];
            let (distance, along) = off(p, first, last);
            let width = first.2 + (last.2 - first.2) * along;
            (i, distance + (p.2 - width).abs() / 2.0)
        })
        .max_by(|a, b| a.1.total_cmp(&b.1));
    match worst {
        Some((i, error)) if error > limit => {
            let mut kept = by_error(&samples[..=i], limit);
            kept.pop();
            kept.extend(by_error(&samples[i..], limit));
            kept
        }
        _ => vec![first, last],
    }
}

/// Prints each way's size and error, and keeps a file of each in `out`.
pub(crate) unsafe fn measure(
    b: &dyn PdfiumLibraryBindings,
    plain: &[u8],
    out: &Path,
) -> std::io::Result<()> {
    let all = handwriting();
    let ways = [
        ("all", all.clone()),
        ("gap-0.5", by_gap(&all, 0.5)),
        ("gap-1", by_gap(&all, 1.0)),
        ("gap-2", by_gap(&all, 2.0)),
        ("error-0.05", by_error(&all, 0.05)),
        ("error-0.1", by_error(&all, 0.1)),
        ("error-0.25", by_error(&all, 0.25)),
    ];
    for (name, samples) in ways {
        // The farthest any sample of the pen's lies from the line that is kept.
        let strayed = all
            .iter()
            .map(|&p| {
                samples
                    .windows(2)
                    .map(|piece| off(p, piece[0], piece[1]).0)
                    .fold(f32::MAX, f32::min)
            })
            .fold(0.0, f32::max);
        let kept = samples.len();
        let stroke = Stroke {
            samples,
            rgba: [0, 0, 0, 255],
            blend: "Normal",
        };
        // SAFETY: as in `main`: one thread, live handles.
        let pdf = unsafe { rewrite(b, plain, |page| add_ink(b, page, &stroke, false)) };
        println!(
            "{name}: {kept} of {COUNT} samples, {} bytes, strays {strayed:.2} pt",
            pdf.len() - plain.len()
        );
        std::fs::write(out.join(format!("thin-{name}.pdf")), pdf)?;
    }
    Ok(())
}
