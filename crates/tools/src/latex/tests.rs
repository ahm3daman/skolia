//! The model itself, on the corpus's equations.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use ort::session::Session;
use ort::value::{DynValue, Tensor};

use super::pix2text::{environment, likeliest, preprocess, Written, END};
use super::*;

fn root() -> PathBuf {
    std::path::absolute(Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")).expect("a path")
}

/// One model for every test, which also keeps two from being timed at once.
fn model() -> &'static Mutex<Pix2Text> {
    static MODEL: OnceLock<Mutex<Pix2Text>> = OnceLock::new();
    MODEL.get_or_init(|| {
        let vendor = root().join("vendor");
        let runtime = vendor.join("onnxruntime/onnxruntime.dll");
        let loaded = Pix2Text::load(&runtime, &vendor.join("models/pix2text-mfr-1.5"));
        Mutex::new(loaded.expect("run `scripts/get-models.ps1` first"))
    })
}

/// One of the corpus's pictures by name, or any other by its whole path.
fn picture(name: impl AsRef<Path>) -> Scan {
    let path = root().join("tests/corpus/equation_images").join(name);
    let mut decoder = png::Decoder::new(std::fs::File::open(path).expect("opens"));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().expect("a PNG");
    let mut grey = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut grey).expect("a picture");
    assert_eq!(info.color_type, png::ColorType::Grayscale);
    grey.truncate(info.buffer_size());
    Scan {
        width: info.width as usize,
        height: info.height as usize,
        grey,
        size: (0.0, 0.0),
    }
}

/// What the model makes of each equation. All typeset the same as the corpus's own LaTeX, which
/// the window's test checks by drawing both.
const EXPECTED: [(&str, &[&str]); 7] = [
    (
        r"x=\frac{-b\pm\sqrt{b^{2}-4ac}}{2a}",
        &["fraction.png", "fraction_scan.png"],
    ),
    (
        r"\int_{-\infty}^{\infty}e^{-x^{2}}\,dx=\sqrt{\pi}",
        &["integral.png", "integral_scan.png"],
    ),
    (
        r"R(\theta)=\left(\begin{matrix}{\cos\theta}&{-\sin\theta}\\{\sin\theta}&{\cos\theta}\\\end{matrix}\right)",
        &["matrix.png", "matrix_scan.png"],
    ),
    (
        r"i\hbar\frac{\partial}{\partial t}|\psi(t)\rangle=\hat{H}|\psi(t)\rangle",
        &["operators.png", "operators_scan.png"],
    ),
    (
        r"\begin{aligned}{\sum_{n=1}^{\infty}\frac{1}{n^{2}}}&{{}=\frac{\pi^{2}}{6}}\\\end{aligned}",
        &["sum.png"],
    ),
    (
        r"\sum_{n=1}^{\infty}\frac{1}{n^{2}}=\frac{\pi^{2}}{6}",
        &["sum_scan.png"],
    ),
    (
        r"R_{\mu\nu}-\frac{1}{2}Rg_{\mu\nu}+\Lambda g_{\mu\nu}=\frac{8\pi G}{c^{4}}T_{\mu\nu}",
        &["tensor.png", "tensor_scan.png"],
    ),
];

#[test]
#[ignore = "needs vendor/onnxruntime and vendor/models; run `scripts/get-models.ps1` first"]
fn the_corpus_equations_are_read_clean_and_scanned() {
    let mut model = model().lock().expect("no panic");
    let mut wrong = Vec::new();
    for (want, files) in EXPECTED {
        for file in files {
            let progress = Progress::default();
            let start = Instant::now();
            let got = model.read(&picture(file), &progress).expect("reads");
            let tokens = progress.done.load(Ordering::Relaxed);
            println!("{file}: {:.0?}, {tokens} tokens: {got}", start.elapsed());
            if got != want {
                wrong.push(format!("{file}: {got}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The decoder as its authors publish it, which `scripts/add-decoder-cache.py` starts from: the
/// scores it gives each token in turn, the last of them for the end or the limit.
fn original_scores(decoder: &mut Session, encoded: &DynValue, start: i64) -> Vec<Vec<f32>> {
    let (mut ids, mut all) = (vec![start], Vec::new());
    while ids.last() != Some(&END) && all.len() < 512 {
        let so_far = Tensor::from_array(([1, ids.len()], ids.clone())).expect("a tensor");
        let inputs = ort::inputs!["input_ids" => so_far, "encoder_hidden_states" => encoded];
        let out = decoder.run(inputs).expect("runs");
        let (shape, scores) = out[0].try_extract_tensor::<f32>().expect("scores");
        let last = scores[scores.len() - shape[2] as usize..].to_vec();
        ids.push(likeliest(&last));
        all.push(last);
    }
    all
}

/// Also reads the pictures in the folder `EQUATIONS`, if that is set: the long ones that
/// `spikes/s7-equations/variants.py` makes.
#[test]
#[ignore = "needs vendor/onnxruntime and vendor/models, `decoder_model.onnx` included"]
fn the_decoder_with_a_cache_writes_what_the_original_does() {
    let mut model = model().lock().expect("no panic");
    let vendor = root().join("vendor");
    let environment = environment(&vendor.join("onnxruntime/onnxruntime.dll")).expect("starts");
    let file = vendor.join("models/pix2text-mfr-1.5/decoder_model.onnx");
    let builder = Session::builder(&environment);
    let mut original = builder
        .and_then(|mut b| b.commit_from_file(file))
        .expect("loads");

    let corpus = root().join("tests/corpus/equation_images");
    let folders = [Some(corpus), std::env::var_os("EQUATIONS").map(Into::into)];
    let mut pictures: Vec<PathBuf> = Vec::new();
    for folder in folders.into_iter().flatten() {
        let files = std::fs::read_dir(folder).expect("a folder");
        let files = files.map(|file| file.expect("a file").path());
        pictures.extend(files.filter(|path| path.extension().is_some_and(|e| e == "png")));
    }
    assert!(pictures.len() >= 12);
    for path in pictures {
        let pixels = preprocess(&picture(&path)).expect("a square");
        let encoded = model.encode(pixels.clone()).expect("encodes");
        let start = model.start;
        let want = original_scores(&mut original, &encoded, start);
        let mut ids: Vec<i64> = want.iter().map(|scores| likeliest(scores)).collect();

        // Step by step, given the original's tokens: the same choice, from nearly the same scores.
        let (mut token, mut apart, mut lead) = (start, 0.0_f32, f32::MAX);
        let mut writer = model.writer(encoded).expect("starts");
        for (i, want) in want.iter().enumerate() {
            let got = writer.scores_after(token).expect("runs");
            assert_eq!(got.len(), want.len());
            assert_eq!(likeliest(&got), ids[i], "{path:?}, token {i}");
            let differences = got.iter().zip(want).map(|(a, b)| (a - b).abs());
            apart = differences.fold(apart, f32::max);
            let mut order = want.clone();
            order.sort_by(|a, b| b.total_cmp(a));
            lead = lead.min(order[0] - order[1]);
            token = ids[i];
        }
        let name = path.file_name().expect("a name").to_string_lossy();
        assert!(apart < 1e-3, "{name}: scores {apart} apart");
        let steps = ids.len();
        println!("{name}: {steps} steps, scores at most {apart:.1e} apart; closest choice won by {lead:.1e}");

        // And on its own, as the program runs it.
        let written = model.tokens(pixels, &Progress::default()).expect("runs");
        if ids.last() == Some(&END) {
            ids.pop();
            assert_eq!(written, Written::Whole(ids), "{name}");
        } else {
            assert_eq!(written, Written::TooLong, "{name}");
        }
    }
}

#[test]
#[ignore = "needs vendor/onnxruntime; run `scripts/get-models.ps1` first"]
fn a_damaged_model_is_named_every_time_it_is_tried() {
    let folder = tempfile::tempdir().expect("a folder");
    for name in [
        "encoder_model.onnx",
        "decoder_cross.onnx",
        "decoder_step.onnx",
        "tokenizer.json",
        "generation_config.json",
    ] {
        std::fs::write(folder.path().join(name), "half a file").expect("writes");
    }
    let runtime = root().join("vendor/onnxruntime/onnxruntime.dll");
    for _ in 0..2 {
        let Err(LatexError::Unavailable(why)) = Pix2Text::load(&runtime, folder.path()) else {
            panic!("loaded");
        };
        assert!(
            why.contains("encoder_model.onnx could not be loaded"),
            "{why}"
        );
    }
}

#[test]
#[ignore = "needs vendor/onnxruntime and vendor/models; run `scripts/get-models.ps1` first"]
fn reading_stops_when_cancelled_or_too_long_and_blank_paper_is_no_equation() {
    let mut model = model().lock().expect("no panic");
    let progress = Progress::default();
    let whole = model.longest;
    model.longest = 5;
    let read = model.read(&picture("sum.png"), &progress);
    model.longest = whole;
    assert_eq!(read, Err(LatexError::TooLong));
    assert_eq!(progress.done.load(Ordering::Relaxed), 5);

    let mut blank = picture("sum.png");
    blank.grey.fill(230);
    assert_eq!(model.read(&blank, &progress), Err(LatexError::Nothing));

    let progress = Progress::default();
    progress.cancel.store(true, Ordering::Relaxed);
    let read = model.read(&picture("sum.png"), &progress);
    assert_eq!(read, Err(LatexError::Cancelled));
    assert_eq!(progress.done.load(Ordering::Relaxed), 0);
}
