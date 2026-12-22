//! Replays a real Huion HS64 recording through the stroke model, sample by sample, as the app
//! draws it: how close the line stays to the pen, and what each new sample costs.

use std::time::{Duration, Instant};

use ink::{centerline, triangles, Brush, Kind, Sample};

/// Points to a recorded pixel: the recording is at 100% scaling.
const SCALE: f32 = 0.75;

/// The recorded strokes: each run of the rows with every sample while the tip is down.
fn strokes() -> Vec<Vec<Sample>> {
    let mut strokes: Vec<Vec<Sample>> = Vec::new();
    let mut down = false;
    let mut pressure = 0.0;
    for row in include_str!("data/pen-hs64.csv").lines().skip(1) {
        let field: Vec<&str> = row.split(',').collect();
        // `wm_pointer` rows hold only the latest sample of each message, and `mouse` rows are
        // not the pen.
        if field[1] != "touch_or_pen(egui)" {
            continue;
        }
        let contact = field[9] == "1";
        if contact {
            if !down {
                strokes.push(Vec::new());
                pressure = 0.0;
            }
            pressure = field[2].parse().unwrap_or(pressure);
            let number = |i: usize| field[i].parse::<f32>().expect("a number");
            strokes.last_mut().expect("begun").push(Sample {
                x: number(6) * SCALE,
                y: number(7) * SCALE,
                pressure,
                time: field[0].parse::<f64>().expect("a time") / 1000.0,
            });
        }
        down = contact;
    }
    strokes
}

/// How far `sample` is from the nearest point of the drawn line.
fn off_line(sample: &Sample, line: &[ink::Node]) -> f32 {
    let to = |x: f32, y: f32| (x - sample.x).hypot(y - sample.y);
    if let [only] = line {
        return to(only.x, only.y);
    }
    let nearest = line.windows(2).map(|p| {
        let (dx, dy) = (p[1].x - p[0].x, p[1].y - p[0].y);
        let length = dx * dx + dy * dy;
        let along = ((sample.x - p[0].x) * dx + (sample.y - p[0].y) * dy) / length.max(1e-9);
        let along = along.clamp(0.0, 1.0);
        to(p[0].x + dx * along, p[0].y + dy * along)
    });
    nearest.fold(f32::MAX, f32::min)
}

#[test]
fn the_recording_draws_close_to_the_pen_and_fast_enough() {
    let strokes = strokes();
    let samples: usize = strokes.iter().map(Vec::len).sum();
    assert!(strokes.len() == 40 && samples > 10_000, "{}", strokes.len());

    let pen = Brush::new(Kind::Pen, [0; 3]);
    let mut costs: Vec<Duration> = Vec::with_capacity(samples);
    let mut worst = 0.0_f32;
    for stroke in &strokes {
        for drawn in 1..=stroke.len() {
            let so_far = &stroke[..drawn];
            let start = Instant::now();
            let line = centerline(&pen, so_far);
            let mesh = triangles(&line);
            costs.push(start.elapsed());
            assert!(!mesh.is_empty());
            // No lag: the line ends exactly where the pen is now.
            let (tip, end) = (so_far[drawn - 1], line[line.len() - 1]);
            assert_eq!((end.x, end.y), (tip.x, tip.y));
        }
        let line = centerline(&pen, stroke);
        let off = stroke.iter().map(|s| off_line(s, &line));
        worst = off.fold(worst, f32::max);
    }
    costs.sort();
    let at = |share: f64| costs[((costs.len() - 1) as f64 * share) as usize];
    let longest = strokes.iter().map(Vec::len).max().unwrap_or(0);
    println!(
        "{} strokes, {samples} samples, longest {longest}; off the line at most {worst:.2} pt; \
         a sample costs p50 {:?}, p99 {:?}, worst {:?}",
        strokes.len(),
        at(0.5),
        at(0.99),
        at(1.0),
    );
    // A quarter of a millimetre.
    assert!(worst < 0.7, "smoothing moved a sample {worst} pt");
    // The 16 ms a pointer event has to reach the screen, loose enough for a debug build on a busy
    // machine; the printed figures are the measurement.
    assert!(at(0.99) < Duration::from_millis(16), "{:?}", at(0.99));
}
