//! `pix2text-mfr-1.5` on ONNX Runtime: a picture encoder, and a decoder that writes the LaTeX one
//! token at a time (`docs/spikes/s7-equations.md`).

use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::{Mutex, PoisonError};

use engine::{Progress, Scan};
use ort::environment::Environment;
use ort::session::{Session, SessionOutputs};
use ort::value::{DynValue, Tensor};

use super::tidy::tidy;
use super::{LatexError, Model};

/// The model sees every picture as a square of this many pixels a side.
const SIDE: usize = 384;
/// The token that ends an equation. Those up to `LAST_MARK` stand for no text.
pub(super) const END: i64 = 2;
const LAST_MARK: i64 = 4;
/// Tokens.
const LONGEST: usize = 512;
/// Of the decoder's attention.
const HEADS: i64 = 8;
const HEAD_SIZE: i64 = 32;
/// Between the darkest and lightest grey of anything printed, however faint.
const CONTRAST: u8 = 40;

/// The model, loaded.
pub struct Pix2Text {
    encoder: Session,
    /// Turns the encoded picture into what every step of the decoder looks at.
    cross: Session,
    /// The decoder, one token at a time.
    step: Session,
    /// The text of each token.
    vocabulary: Vec<Vec<u8>>,
    /// The token every equation starts from.
    pub(super) start: i64,
    /// The most tokens it writes before giving up.
    pub(super) longest: usize,
}

/// ONNX Runtime, started from the DLL at `runtime` the first time. A process can start it only
/// once, so it is kept for the next load, even if this one fails.
pub(super) fn environment(runtime: &Path) -> Result<Environment, String> {
    static STARTED: Mutex<Option<Environment>> = Mutex::new(None);
    let mut started = STARTED.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(environment) = &*started {
        return Ok(environment.clone());
    }
    let builder = ort::init_from(runtime).map_err(|e| e.to_string())?;
    // Microsoft's build sends usage data unless told not to.
    let built = builder.with_telemetry(false).build();
    let environment = built.map_err(|e| e.to_string())?;
    Ok(started.insert(environment).clone())
}

impl Pix2Text {
    /// Loads the model in `folder` with the ONNX Runtime at `runtime`, an absolute path. Takes
    /// a second or two, so call it from a worker.
    pub fn load(runtime: &Path, folder: &Path) -> Result<Self, LatexError> {
        let unavailable = |why: String| LatexError::Unavailable(why);
        let file = |name: &str| folder.join(name);
        let needed = [
            runtime.to_owned(),
            file("encoder_model.onnx"),
            file("decoder_cross.onnx"),
            file("decoder_step.onnx"),
            file("tokenizer.json"),
            file("generation_config.json"),
        ];
        if let Some(missing) = needed.iter().find(|path| !path.is_file()) {
            return Err(unavailable(format!(
                "the equation reader is not installed: {} is missing",
                missing.display()
            )));
        }
        let environment = environment(runtime).map_err(|e| {
            unavailable(format!(
                "ONNX Runtime could not be started ({e}); it needs Microsoft's Visual C++ runtime"
            ))
        })?;
        // With no number of threads given, the runtime takes one a physical core.
        let open = |name: &str| {
            let session =
                Session::builder(&environment).and_then(|mut b| b.commit_from_file(file(name)));
            session.map_err(|e| unavailable(format!("{name} could not be loaded: {e}")))
        };
        let json = |name: &str| {
            let read = std::fs::read(file(name)).map_err(|e| e.to_string());
            let parsed = read.and_then(|bytes| {
                serde_json::from_slice::<serde_json::Value>(&bytes).map_err(|e| e.to_string())
            });
            parsed.map_err(|e| unavailable(format!("{name} could not be read: {e}")))
        };
        let odd = |name: &str| unavailable(format!("{name} is not what this model has"));
        Ok(Self {
            encoder: open("encoder_model.onnx")?,
            cross: open("decoder_cross.onnx")?,
            step: open("decoder_step.onnx")?,
            vocabulary: vocabulary(&json("tokenizer.json")?)
                .ok_or_else(|| odd("tokenizer.json"))?,
            start: json("generation_config.json")?["decoder_start_token_id"]
                .as_i64()
                .ok_or_else(|| odd("generation_config.json"))?,
            longest: LONGEST,
        })
    }

    /// What the encoder makes of a picture that went through `preprocess`.
    pub(super) fn encode(&mut self, pixels: Vec<f32>) -> ort::Result<DynValue> {
        let side = SIDE as i64;
        let input = Tensor::from_array(([1, 3, side, side], pixels))?;
        let out = self.encoder.run(ort::inputs!["pixel_values" => input])?;
        first(out)
    }

    /// Ready to write the equation in an encoded picture.
    pub(super) fn writer(&mut self, encoded: DynValue) -> ort::Result<Writer<'_>> {
        let inputs = ort::inputs!["encoder_hidden_states" => encoded];
        let out = self.cross.run(inputs)?.into_iter();
        let picture: Vec<_> = out.map(|(name, v)| (name.to_owned(), v)).collect();
        // Before the first token there is nothing to remember, but it has to be given.
        let nothing = |(name, _): &(String, DynValue)| {
            let none = Tensor::from_array(([HEADS, 0, HEAD_SIZE], Vec::<f32>::new()))?;
            Ok((name.replacen("cross", "past", 1), none.into_dyn()))
        };
        Ok(Writer {
            past: picture.iter().map(nothing).collect::<ort::Result<_>>()?,
            picture,
            step: &mut self.step,
        })
    }

    /// The tokens of the equation: the likeliest one each time.
    pub(super) fn tokens(&mut self, pixels: Vec<f32>, progress: &Progress) -> ort::Result<Written> {
        let (mut token, longest) = (self.start, self.longest);
        let encoded = self.encode(pixels)?;
        let mut writer = self.writer(encoded)?;
        let mut ids = Vec::new();
        while ids.len() < longest {
            if progress.cancelled() {
                return Ok(Written::Cancelled);
            }
            token = likeliest(&writer.scores_after(token)?);
            if token == END {
                return Ok(Written::Whole(ids));
            }
            ids.push(token);
            progress.done.fetch_add(1, Ordering::Relaxed);
        }
        Ok(Written::TooLong)
    }
}

/// The decoder at work on one picture. It remembers the tokens it was given, so that each step
/// reads only the new one (`scripts/add-decoder-cache.py`).
pub(super) struct Writer<'a> {
    step: &'a mut Session,
    /// Keys and values of the picture, the same at every step.
    picture: Vec<(String, DynValue)>,
    /// Those of the tokens so far.
    past: Vec<(String, DynValue)>,
}

impl Writer<'_> {
    /// How likely each token is to follow `token`, which itself follows all those given before.
    pub(super) fn scores_after(&mut self, token: i64) -> ort::Result<Vec<f32>> {
        let token = Tensor::from_array(([1, 1], vec![token]))?;
        let mut inputs = ort::inputs!["input_ids" => token];
        for (name, value) in self.picture.iter().chain(&self.past) {
            inputs.push((name.into(), value.into()));
        }
        let mut scores = Vec::new();
        let mut past = Vec::with_capacity(self.past.len());
        for (name, value) in self.step.run(inputs)? {
            if name == "logits" {
                scores = value.try_extract_tensor::<f32>()?.1.to_vec();
            } else {
                past.push((name.replacen("present", "past", 1), value));
            }
        }
        if scores.is_empty() {
            // Or a wrong model file would pass for a picture without an equation.
            return Err(ort::Error::new("the decoder gave no scores"));
        }
        self.past = past;
        Ok(scores)
    }
}

/// The only output of a model that has one.
fn first(out: SessionOutputs<'_>) -> ort::Result<DynValue> {
    let first = out.into_iter().next().map(|(_, value)| value);
    first.ok_or_else(|| ort::Error::new("the model gave nothing back"))
}

pub(super) fn likeliest(scores: &[f32]) -> i64 {
    let best = (0..scores.len()).max_by(|&a, &b| scores[a].total_cmp(&scores[b]));
    best.map_or(END, |best| best as i64)
}

#[derive(Debug, PartialEq)]
pub(super) enum Written {
    Whole(Vec<i64>),
    Cancelled,
    TooLong,
}

impl Model for Pix2Text {
    fn read(&mut self, picture: &Scan, progress: &Progress) -> Result<String, LatexError> {
        // On blank paper the model makes something up.
        let (dark, light) = (picture.grey.iter().min(), picture.grey.iter().max());
        if dark.zip(light).is_none_or(|(d, l)| l - d < CONTRAST) {
            return Err(LatexError::Nothing);
        }
        let pixels = preprocess(picture).ok_or(LatexError::Nothing)?;
        let written = self.tokens(pixels, progress);
        let ids = match written.map_err(|e| LatexError::Failed(e.to_string()))? {
            Written::Whole(ids) => ids,
            Written::Cancelled => return Err(LatexError::Cancelled),
            Written::TooLong => return Err(LatexError::TooLong),
        };
        let texts = ids.iter().filter(|&&id| id > LAST_MARK);
        let texts = texts.filter_map(|&id| self.vocabulary.get(id as usize));
        let bytes: Vec<u8> = texts.flatten().copied().collect();
        match tidy(&String::from_utf8_lossy(&bytes)) {
            latex if latex.is_empty() => Err(LatexError::Nothing),
            latex => Ok(latex),
        }
    }
}

/// Token texts by id. Only decoding is needed, so there is no tokenizer library: this undoes the
/// letters GPT-2 writes bytes as.
fn vocabulary(tokenizer: &serde_json::Value) -> Option<Vec<Vec<u8>>> {
    let shown = |b: &u8| matches!(b, b'!'..=b'~' | 0xA1..=0xAC | 0xAE..=0xFF);
    let hidden: Vec<u8> = (0..=255).filter(|b| !shown(b)).collect();
    let byte = |c: char| match c as u32 {
        c @ 0..=255 => c as u8,
        c => hidden.get(c as usize - 256).copied().unwrap_or(b'?'),
    };
    let words = tokenizer["model"]["vocab"].as_object()?;
    let mut out = vec![Vec::new(); words.len()];
    for (text, id) in words {
        let id = usize::try_from(id.as_u64()?).ok()?;
        *out.get_mut(id)? = text.chars().map(byte).collect();
    }
    Some(out)
}

/// The picture as the model takes it: squashed to a square whatever its shape, from -1 for black
/// to 1 for white, three times over for red, green and blue. `None` if it is empty.
pub(super) fn preprocess(picture: &Scan) -> Option<Vec<f32>> {
    if picture.width == 0 || picture.grey.len() != picture.width * picture.height {
        return None;
    }
    let clip = |v: f32| v.round().clamp(0.0, 255.0);
    let across = weights(picture.width, SIDE);
    let mut narrow = Vec::with_capacity(SIDE * picture.height);
    for row in picture.grey.chunks_exact(picture.width) {
        for (first, weights) in &across {
            let pixels = weights.iter().zip(&row[*first..]);
            narrow.push(clip(pixels.map(|(w, &v)| w * f32::from(v)).sum()));
        }
    }
    let mut out = Vec::with_capacity(3 * SIDE * SIDE);
    for (first, weights) in weights(picture.height, SIDE) {
        for x in 0..SIDE {
            let column = weights.iter().zip(first..);
            let v = column.map(|(w, y)| w * narrow[y * SIDE + x]).sum();
            out.push(clip(v) / 127.5 - 1.0);
        }
    }
    let one = out.clone();
    out.extend_from_slice(&one);
    out.extend_from_slice(&one);
    Some(out)
}

/// For each of `to` pixels, the first of `from` pixels it is made of and their shares: the
/// bicubic of Pillow, which the model was trained with (a = -0.5, widened when shrinking).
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
    let one = |i: usize| {
        let centre = (i as f64 + 0.5) * scale;
        let first = (centre - 2.0 * wide + 0.5).max(0.0) as usize;
        let last = ((centre + 2.0 * wide + 0.5) as usize).min(from);
        let shares = (first..last).map(|p| cubic((p as f64 + 0.5 - centre) / wide));
        let shares: Vec<f64> = shares.collect();
        let sum: f64 = shares.iter().sum();
        (first, shares.iter().map(|v| (v / sum) as f32).collect())
    };
    (0..to).map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_of_any_shape_becomes_the_square_the_model_takes() {
        for (width, height) in [(1, 1), (3, 900), (1000, 7), (384, 384)] {
            // White on the left half, black on the right.
            let row = (0..width).map(|x| if x * 2 < width { 255 } else { 0 });
            let row: Vec<u8> = row.collect();
            let picture = Scan {
                width,
                height,
                grey: row.repeat(height),
                size: (1.0, 1.0),
            };
            let square = preprocess(&picture).expect("a square");
            assert_eq!(square.len(), 3 * SIDE * SIDE);
            assert_eq!(square[0], 1.0);
            assert_eq!(square[SIDE - 1], if width == 1 { 1.0 } else { -1.0 });
            assert!(square.iter().all(|v| (-1.0..=1.0).contains(v)));
        }
        let empty = Scan {
            width: 0,
            height: 5,
            grey: Vec::new(),
            size: (0.0, 5.0),
        };
        assert_eq!(preprocess(&empty), None);
    }

    #[test]
    fn a_missing_file_is_named_and_nothing_is_loaded() {
        let gone = std::env::temp_dir().join("no-such-runtime.dll");
        let Err(LatexError::Unavailable(why)) = Pix2Text::load(&gone, &std::env::temp_dir()) else {
            panic!("loaded");
        };
        assert!(why.contains("not installed"), "{why}");
        assert!(why.contains("no-such-runtime.dll is missing"), "{why}");
    }

    #[test]
    fn odd_token_lists_are_refused() {
        let read = |text: &str| vocabulary(&serde_json::from_str(text).expect("json"));
        let good = read(r#"{"model":{"vocab":{"\\frac":1,"Ġx":0}}}"#);
        assert_eq!(good, Some(vec![b" x".to_vec(), br"\frac".to_vec()]));
        assert_eq!(read(r#"{"model":{"vocab":{"a":7}}}"#), None);
        assert_eq!(read(r#"{"model":{}}"#), None);
    }
}
