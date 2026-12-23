//! S7 spike: how fast and how good is pix2text-mfr on this CPU?
//! `s7-equations RUNTIME.dll MODEL_DIR THREADS REPEATS DIR...` reads each DIR/NAME.png and compares
//! with DIR/NAME.tex (`_scan` and `@variant` endings are dropped to find it).
//! Throwaway code. See docs/spikes/s7-equations.md.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ort::environment::Environment;
use ort::session::Session;
use ort::value::Tensor;

type Fallible<T> = Result<T, Box<dyn std::error::Error>>;

const SIDE: usize = 384;
const END: i64 = 2;
const LONGEST: usize = 512;

/// A picture as greyscale, dark on light.
struct Grey {
    width: usize,
    height: usize,
    pixels: Vec<f32>,
}

fn read_png(bytes: &[u8]) -> Fallible<Grey> {
    let mut decoder = png::Decoder::new(bytes);
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info()?;
    let mut data = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut data)?;
    let step = info.color_type.samples();
    let pixels = data[..info.buffer_size()]
        .chunks_exact(step)
        .map(|p| match p {
            [r, g, b, ..] => 0.299 * *r as f32 + 0.587 * *g as f32 + 0.114 * *b as f32,
            _ => p[0] as f32,
        })
        .collect();
    Ok(Grey {
        width: info.width as usize,
        height: info.height as usize,
        pixels,
    })
}

/// For each of `to` pixels: the first source pixel and the weights, as Pillow's BICUBIC
/// (a = -0.5, widened when shrinking).
fn weights(from: usize, to: usize) -> Vec<(usize, Vec<f32>)> {
    let scale = from as f64 / to as f64;
    let wide = scale.max(1.0);
    let cubic = |x: f64| {
        let x = x.abs();
        if x < 1.0 {
            (1.5 * x - 2.5) * x * x + 1.0
        } else if x < 2.0 {
            ((-0.5 * x + 2.5) * x - 4.0) * x + 2.0
        } else {
            0.0
        }
    };
    (0..to)
        .map(|i| {
            let centre = (i as f64 + 0.5) * scale;
            let first = (centre - 2.0 * wide + 0.5).max(0.0) as usize;
            let last = ((centre + 2.0 * wide + 0.5) as usize).min(from);
            let w: Vec<f64> = (first..last)
                .map(|p| cubic((p as f64 + 0.5 - centre) / wide))
                .collect();
            let sum: f64 = w.iter().sum();
            (first, w.iter().map(|v| (v / sum) as f32).collect())
        })
        .collect()
}

/// Squashed to 384 x 384 whatever its shape, then (v / 255 - 0.5) / 0.5, as
/// `preprocessor_config.json` says.
fn preprocess(image: &Grey) -> Vec<f32> {
    let clip = |v: f32| v.round().clamp(0.0, 255.0);
    let across = weights(image.width, SIDE);
    let mut narrow = Vec::with_capacity(SIDE * image.height);
    for row in image.pixels.chunks_exact(image.width) {
        for (first, w) in &across {
            narrow.push(clip(w.iter().zip(&row[*first..]).map(|(w, v)| w * v).sum()));
        }
    }
    let mut out = Vec::with_capacity(3 * SIDE * SIDE);
    for (first, w) in weights(image.height, SIDE) {
        for x in 0..SIDE {
            let v = w
                .iter()
                .enumerate()
                .map(|(i, w)| w * narrow[(first + i) * SIDE + x])
                .sum();
            out.push(clip(v) / 127.5 - 1.0);
        }
    }
    let one = out.clone();
    out.extend_from_slice(&one);
    out.extend_from_slice(&one);
    out
}

/// Token texts by id. Only decoding is needed, so no tokenizer library: undo GPT-2's byte letters.
fn vocabulary(model: &Path) -> Fallible<Vec<Vec<u8>>> {
    let json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(model.join("tokenizer.json"))?)?;
    let shown = |b: &u8| matches!(b, b'!'..=b'~' | 0xA1..=0xAC | 0xAE..=0xFF);
    let hidden: Vec<u8> = (0..=255).filter(|b| !shown(b)).collect();
    let byte = |c: char| match c as u32 {
        c @ 0..=255 => c as u8,
        c => hidden.get(c as usize - 256).copied().unwrap_or(b'?'),
    };
    let vocab = json["model"]["vocab"].as_object().ok_or("no vocabulary")?;
    let mut out = vec![Vec::new(); vocab.len()];
    for (text, id) in vocab {
        let id = id.as_u64().ok_or("bad id")? as usize;
        *out.get_mut(id).ok_or("id out of range")? = text.chars().map(byte).collect();
    }
    Ok(out)
}

struct Model {
    encoder: Session,
    decoder: Session,
    vocabulary: Vec<Vec<u8>>,
    /// 1 for mfr-1.5, 2 for mfr: with the wrong one it writes nonsense.
    start: i64,
}

#[derive(Clone, Copy)]
struct Times {
    preprocess: Duration,
    encode: Duration,
    decode: Duration,
    tokens: usize,
}

impl Times {
    fn total(&self) -> Duration {
        self.preprocess + self.encode + self.decode
    }
}

fn load(environment: &Environment, dir: &Path, threads: usize) -> Fallible<Model> {
    let open = |name: &str| -> Fallible<Session> {
        Ok(Session::builder(environment)?
            .with_intra_threads(threads)
            .map_err(|e| e.to_string())?
            .commit_from_file(dir.join(name))?)
    };
    Ok(Model {
        encoder: open("encoder_model.onnx")?,
        decoder: open("decoder_model.onnx")?,
        vocabulary: vocabulary(dir)?,
        start: serde_json::from_slice::<serde_json::Value>(&std::fs::read(
            dir.join("generation_config.json"),
        )?)?["decoder_start_token_id"]
            .as_i64()
            .ok_or("no start token")?,
    })
}

/// Greedy: the likeliest token each time. The model has no cache, so each step reads it all again.
fn recognise(model: &mut Model, image: &Grey) -> Fallible<(String, Times)> {
    let start = Instant::now();
    let pixels = preprocess(image);
    let preprocess = start.elapsed();

    let start = Instant::now();
    let input = Tensor::from_array(([1i64, 3, SIDE as i64, SIDE as i64], pixels))?;
    let encoded = {
        let out = model.encoder.run(ort::inputs!["pixel_values" => input])?;
        let (shape, data) = out[0].try_extract_tensor::<f32>()?;
        Tensor::from_array((shape.to_vec(), data.to_vec()))?
    };
    let encode = start.elapsed();

    let start = Instant::now();
    let mut ids = vec![model.start];
    while ids.len() < LONGEST {
        let so_far = Tensor::from_array(([1i64, ids.len() as i64], ids.clone()))?;
        let out = model.decoder.run(ort::inputs![
            "input_ids" => so_far,
            "encoder_hidden_states" => &encoded
        ])?;
        let (shape, logits) = out[0].try_extract_tensor::<f32>()?;
        let words = shape[2] as usize;
        let last = &logits[logits.len() - words..];
        let best = (0..words)
            .max_by(|&a, &b| last[a].total_cmp(&last[b]))
            .ok_or("no logits")? as i64;
        if best == END {
            break;
        }
        ids.push(best);
    }
    let decode = start.elapsed();
    let bytes: Vec<u8> = ids[1..]
        .iter()
        .filter(|&&id| id > 4)
        .flat_map(|&id| model.vocabulary[id as usize].clone())
        .collect();
    let times = Times {
        preprocess,
        encode,
        decode,
        tokens: ids.len() - 1,
    };
    Ok((String::from_utf8_lossy(&bytes).trim().to_owned(), times))
}

/// LaTeX as tokens: `\name`, `\x` or one character.
fn tokens(latex: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = latex.chars().peekable();
    while let Some(c) = rest.next() {
        if c.is_whitespace() {
            continue;
        }
        let mut token = c.to_string();
        if c == '\\' {
            token.extend(rest.next());
            if token.ends_with(|c: char| c.is_ascii_alphabetic()) {
                while let Some(c) = rest.next_if(char::is_ascii_alphabetic) {
                    token.push(c);
                }
            }
        }
        out.push(token);
    }
    out
}

/// Without braces round a single token: `x^{2}` and `x^2` are the same.
fn unbraced(mut t: Vec<String>) -> Vec<String> {
    while let Some(i) = t
        .windows(3)
        .position(|w| w[0] == "{" && w[2] == "}" && w[1] != "{")
    {
        t.remove(i + 2);
        t.remove(i);
    }
    t
}

fn typeset(latex: &str) -> Result<Grey, String> {
    use ratex_types::color::Color;
    let nodes = ratex_parser::parse(latex).map_err(|e| e.to_string())?;
    let list = ratex_layout::to_display_list(&ratex_layout::layout(
        &nodes,
        &ratex_layout::LayoutOptions::default(),
    ));
    let options = ratex_render::RenderOptions {
        background_color: Color::new(1.0, 1.0, 1.0, 1.0),
        device_pixel_ratio: 1.0,
        font_size: 32.0,
        ..Default::default()
    };
    read_png(&ratex_render::render_to_png(&list, &options)?).map_err(|e| e.to_string())
}

fn verdict(got: &str, want: &str) -> String {
    let (a, b) = (tokens(got), tokens(want));
    let text = if a == b {
        "exact"
    } else if unbraced(a) == unbraced(b) {
        "same but braces"
    } else {
        "differs"
    };
    let look = match (typeset(got), typeset(want)) {
        (Err(e), _) => format!("does not typeset: {e}"),
        (_, Err(e)) => format!("the known LaTeX does not typeset: {e}"),
        (Ok(a), Ok(b)) if (a.width, a.height) != (b.width, b.height) => format!(
            "other size, {}x{} for {}x{}",
            a.width, a.height, b.width, b.height
        ),
        (Ok(a), Ok(b)) if a.pixels == b.pixels => "typesets the same".into(),
        _ => "same size, other pixels".into(),
    };
    format!("{text}; {look}")
}

/// Peak working set, in MB.
fn peak_memory() -> usize {
    #[repr(C)]
    #[derive(Default)]
    struct Counters {
        size: u32,
        faults: u32,
        sizes: [usize; 8],
    }
    extern "system" {
        fn GetCurrentProcess() -> isize;
        fn K32GetProcessMemoryInfo(process: isize, out: *mut Counters, size: u32) -> i32;
    }
    let mut c = Counters::default();
    // SAFETY: `c` is a PROCESS_MEMORY_COUNTERS of the size given.
    unsafe {
        K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, size_of::<Counters>() as u32);
    }
    c.sizes[0] / 1_000_000
}

fn median(mut v: Vec<Duration>) -> Duration {
    v.sort();
    v[v.len() / 2]
}

fn main() -> Fallible<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [runtime, model_dir, threads, repeats, dirs @ ..] = &args[..] else {
        return Err("usage: RUNTIME.dll MODEL_DIR THREADS REPEATS DIR...".into());
    };
    let start = Instant::now();
    // Microsoft's build sends usage data unless told not to.
    let environment = ort::init_from(std::path::absolute(runtime)?)?
        .with_telemetry(false)
        .build()?;
    let runtime_loaded = start.elapsed();
    let mut model = load(&environment, Path::new(model_dir), threads.parse()?)?;
    println!(
        "threads {threads}: runtime loaded in {} ms, runtime and model in {} ms, memory {} MB",
        runtime_loaded.as_millis(),
        start.elapsed().as_millis(),
        peak_memory()
    );

    let mut files: Vec<PathBuf> = Vec::new();
    for dir in dirs {
        let here = std::fs::read_dir(dir)?.filter_map(|e| Some(e.ok()?.path()));
        files.extend(here.filter(|p| p.extension().is_some_and(|e| e == "png")));
    }
    files.sort();
    let mut all = Vec::new();
    for (i, file) in files.iter().enumerate() {
        let image = read_png(&std::fs::read(file)?)?;
        if i == 0 {
            let (_, t) = recognise(&mut model, &image)?;
            println!("first run {} ms", t.total().as_millis());
        }
        let mut runs = Vec::new();
        let mut latex = String::new();
        for _ in 0..repeats.parse::<usize>()? {
            let (text, times) = recognise(&mut model, &image)?;
            latex = text;
            runs.push(times);
        }
        let of = |f: fn(&Times) -> Duration| median(runs.iter().map(f).collect());
        let name = file.file_stem().unwrap_or_default().to_string_lossy();
        let base = name.split('@').next().unwrap_or(&name);
        let base = base.strip_suffix("_scan").unwrap_or(base);
        let want = std::fs::read_to_string(file.with_file_name(format!("{base}.tex")))?;
        println!(
            "{name} ({}x{}) total {} ms = pre {:.1} + enc {} + dec {} ({} tokens): {}\n    {latex}",
            image.width,
            image.height,
            of(Times::total).as_millis(),
            of(|t| t.preprocess).as_secs_f32() * 1000.0,
            of(|t| t.encode).as_millis(),
            of(|t| t.decode).as_millis(),
            runs[0].tokens,
            verdict(&latex, &want),
        );
        all.extend(runs);
    }
    let totals: Vec<Duration> = all.iter().map(Times::total).collect();
    let worst = totals.iter().max().copied().unwrap_or_default();
    println!(
        "threads {threads}: all {} runs: median {} ms, worst {} ms, peak memory {} MB",
        totals.len(),
        median(totals.clone()).as_millis(),
        worst.as_millis(),
        peak_memory()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn braces_and_spaces_do_not_count() {
        let same = |a, b| unbraced(tokens(a)) == unbraced(tokens(b));
        assert!(same(r"x ^ { 2 } \, d x", r"x^2\,dx"));
        assert!(!same(r"\alpha x", r"\alphax"));
    }

    /// `PILLOW` holds the 384 x 384 bytes Pillow made of `PICTURE` (see variants.py).
    #[test]
    #[ignore = "needs files made by variants.py"]
    fn resizes_as_pillow_does() {
        let read = |name| std::fs::read(std::env::var(name).unwrap()).unwrap();
        let ours = preprocess(&read_png(&read("PICTURE")).unwrap());
        let worst = ours
            .iter()
            .zip(read("PILLOW"))
            .map(|(a, b)| ((a + 1.0) * 127.5 - b as f32).abs())
            .fold(0.0, f32::max);
        println!("largest difference {worst} of 255");
        assert!(worst < 1.5);
    }
}
