# S7: equation to LaTeX on the CPU

Run 2026-12-23 on an AMD Ryzen 7 5800H (8 cores, 16 threads), release build, with `ort`
2.0.0-rc.15 loading Microsoft's ONNX Runtime 1.31.1 at run time. Code: `spikes/s7-equations/`
(throwaway). From its folder:

```powershell
cargo run --release -- ../../vendor/onnxruntime/onnxruntime.dll ../../vendor/models/pix2text-mfr-1.5 8 3 ../../tests/corpus/equation_images
```

## Question
Does `pix2text-mfr-1.5` turn a boxed equation into the right LaTeX in under 1 s on this CPU?

## Finding
**Go with `pix2text-mfr-1.5`, on 8 threads.** Every equation of the corpus takes 0.27 to 0.64 s and
typesets the same as the original. **Long equations miss the 1 s gate:** 100 tokens take 0.94 to
0.96 s, and one of 296 tokens took 4.4 s.

### Speed
Medians of three runs, model loaded, 8 threads:

| Picture | Tokens | Preprocessing | Encoder | Decoder | Total |
|---|---|---|---|---|---|
| fraction | 27 | 1.2 ms | 91 ms | 175 ms | 268 ms |
| integral | 33 | 1.8 ms | 92 ms | 222 ms | 316 ms |
| operators | 36 | 1.9 ms | 91 ms | 240 ms | 333 ms |
| sum | 57 | 1.2 ms | 95 ms | 418 ms | 513 ms |
| tensor | 61 | 2.0 ms | 92 ms | 451 ms | 546 ms |
| matrix | 71 | 1.9 ms | 90 ms | 541 ms | 632 ms |
| long (a Lagrangian) | 100 | 2.2 ms | 95 ms | 846 ms | 941 ms |
| very long (integral, series and 3 x 3 matrix) | 296 | 2.8 ms | 96 ms | 4329 ms | 4430 ms |

The 12 corpus pictures (clean and scanned): median 354 ms, worst 644 ms.

| Threads | `tensor` | `long` | `long_scan` | Median of the 12 and the two long | Worst |
|---|---|---|---|---|---|
| 1 | 1461 ms | 2522 ms | 2531 ms | 1369 ms | 2531 ms |
| 2 | 1237 ms | 1939 ms | 1783 ms | 1044 ms | 1939 ms |
| 4 | 757 ms | 1273 ms | 1271 ms | 655 ms | 1311 ms |
| 6 | 626 ms | 1092 ms | 1063 ms | 562 ms | 1121 ms |
| **8** | 542 ms | 941 ms | 962 ms | 503 ms | 974 ms |
| 16 | 709 ms | 1113 ms | 1048 ms | 709 ms | 1654 ms |

(1 and 2 threads: one run each, the others three.) So: one thread a physical core, not the 16 the
system reports.

- The decoder is the cost, and it grows faster than the length: the exported model has no cache,
  so each token reads all the earlier ones again. (Since then the exported file was given one, without
  PyTorch: ADR-0018.)
- Loading: 1.3 to 1.8 s, of which about 1 s is the DLL and its environment, once a session. The
  first equation after it takes no longer than the next. Load on the worker, at the first box drawn.
- Memory: 165 MB after loading, 230 MB at the peak, 275 MB with the very long one.

### Accuracy

| | Exact but for spaces | Same but for braces | Typesets the same in RaTeX |
|---|---|---|---|
| 12 corpus pictures | 2 | 7 more | **12** |
| `long`, clean and scanned | 0 | 1 more | 2 |
| `very_long`, clean and scanned | 0 | 0 | 0 |

- Typeset by RaTeX at 32 px and compared pixel for pixel. What differs in the text is style: `x^{2}`
  for `x^2`, `\left( \begin{matrix}` for `pmatrix`, `\operatorname { c o s }` for `\cos`, or a
  needless `aligned` round the whole.
- The very long one has real mistakes: `\dot` for `\hat`, and an exponent or `dx` that is not there. It is ten
  times as wide as high, and is squashed into a square.
- Resolution hardly matters: of 36 pictures at 72, 100, 150, 216, 300 and 600 dpi, 35 typeset the
  same, one differs by 2 px in width. The app's 3x drawing (216 dpi, ADR-0016) got 6 of 6.
- Nor do margins: of 30 pictures with 0, 10, 60, 120 and 240 px round them at 300 dpi, 28 typeset the
  same. The two others are at 120 and 240 px.
- **`pix2text-mfr`** (the older one) was tried because of the long equations: no faster (`long` 962
  ms, `very_long` 4301 ms) and no better (also 12 of 12). Its decoding starts from token 2, not 1:
  with the wrong one it writes nonsense until the limit, so read `generation_config.json`.

## What the code that follows must know
- **Turn telemetry off** (`with_telemetry(false)`): Microsoft's builds have it on by default. The DLL
  imports no network library itself.
- `ort` without its default features, which download a runtime while building: `std`,
  `load-dynamic` and `api-31` are enough.
- Preprocessing, as `preprocessor_config.json` asks: RGB, squashed to 384 x 384 whatever the shape
  (Pillow's bicubic), then `v / 127.5 - 1`; no centre crop. 40 lines of Rust, within 1 of 255 of
  Pillow's own result.
- No tokenizer crate: only decoding is needed. Read `tokenizer.json` with `serde_json`, look each id
  up, undo GPT-2's byte letters.
- Keep a limit on tokens (512 here) and look at the cancel flag between them.
- Tidy the text before it goes on the clipboard: `\operatorname { c o s }`, spaces inside braces.
- The DLL needs the Visual C++ runtime (`msvcp140`, `msvcp140_1`, `vcruntime140`, `vcruntime140_1`), which a
  clean Windows may lack.

## What a release has to ship

| | Bytes |
|---|---|
| `onnxruntime.dll` | 17,253,728 |
| `encoder_model.onnx` | 87,510,770 |
| `decoder_model.onnx` | 32,026,253 |
| `tokenizer.json` | 113,168 |
| Together | 136,903,919 (116.7 MB gzipped) |

Plus the licences (MIT both, and the runtime's `ThirdPartyNotices.txt`) and the Visual C++ runtime.

## Not tried
Real scans, handwriting, equations with words or numbers beside them, other CPUs, a laptop on
battery, a smaller (quantised) model.

## Downloads

ONNX Runtime from `https://github.com/microsoft/onnxruntime/releases/download/v1.31.1/` (`ort`
2.0.0-rc.15 is written for 1.31; 1.32.0 was not tried), `pix2text-mfr-1.5` from `https://huggingface.co/breezedeus/pix2text-mfr-1.5`
at revision `1cef9f0bdcd6a4c63df7de1311fb0894593340cc`, `pix2text-mfr` from
`https://huggingface.co/breezedeus/pix2text-mfr` at `bea257edb2653f2ae413b084f2ac0e8299d08df0`.
`scripts/get-models.ps1` fetches the first two (written, not yet run).

| File | Bytes | SHA-256 |
|---|---|---|
| `onnxruntime-win-x64-1.31.1.zip` | 82,929,944 | `5869e26bb25314375f2d5ef1877e3ea06b1543d6c710e6e4a1ec2f7177ab4b2c` |
| `onnxruntime.dll` (from it) | 17,253,728 | `cb2fa518b18356617f6f9f460c012501da2819ec7e5c1d80bd8f5de20492db0c` |
| 1.5 `encoder_model.onnx` | 87,510,770 | `080a3f660f08bc9ebcacdd96e34be6b6400f8c7e62d7cd0dd8251badc37f610b` |
| 1.5 `decoder_model.onnx` | 32,026,253 | `917deb98e91a0453c5f234f58a0f32f9fb037de8527c7eb4ed394daf9e692f2a` |
| 1.5 `tokenizer.json` | 113,168 | `4ffbeb2143e6a38324bb6111b7a8109530d38a076a8439aa5777535f0a32758a` |
| 1.5 `tokenizer_config.json` | 1,244 | `f5cc321e8545940295fba11e9a59f4f2a208a23af3d63cc8c355c78593645b99` |
| 1.5 `special_tokens_map.json` | 964 | `8c785abebea9ae3257b61681b4e6fd8365ceafde980c21970d001e834cf10835` |
| 1.5 `config.json` | 1,573 | `fe4076f08f6ca75940f6af9268d51928b834979a69bc2145dacee62633a5d53d` |
| 1.5 `generation_config.json` | 211 | `7363c031c6142d35a276815b0e285cc289dfb9f51d0b7c63de8f3ed65cc8d8ad` |
| 1.5 `README.md` | 9,441 | `7ae7136c49c64378ff09a86b750ef9c2007ad8e91e148be391e3480bfd9dce97` |
| both `preprocessor_config.json` | 450 | `36a945a7cc645688b9ef64dabae16979cf5f7c1c448569cc306694edc0598b9b` |
| mfr `encoder_model.onnx` | 87,496,990 | `bd8d5c322792e9ec45793af5569e9748f82a3d728a9e00213dbfc56c1486f37d` |
| mfr `decoder_model.onnx` | 30,114,937 | `fd0f92d7a012f3dae41e1ac79421aea0ea888b5a66cb3f9a004e424f82f3daed` |
| mfr `tokenizer.json` | 39,161 | `3e2ab757277d22639bec28c9d7972e352d3d1dba223051fa674002dc5ab64df3` |
| mfr `config.json` | 4,556 | `9f3812441d397c871b9b2a74e8d956b939aec5f4f45745bba9214e968d56449d` |
| mfr `generation_config.json` | 210 | `cbea88288d5576a9655ad04e2456768544be22273a1c5ca160e0d16384639b4f` |
