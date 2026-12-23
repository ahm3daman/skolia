# ADR-0018: Equations are read by pix2text-mfr-1.5 on ONNX Runtime

Status: accepted (2026-12-23: the approved Phase 5 plan, spike S7 and the owner's answers). The owner
did not accept the speed of long equations, so the decoder got a cache the same day: see Decision

## Context
F5.7: a boxed equation gives LaTeX from a local model, on the CPU, offline. The phase gate is under
1 s. Measurements: `docs/spikes/s7-equations.md`.

## Options considered
- **`pix2text-mfr-1.5`** (MIT, 120 MB): pro, all 12 corpus pictures typeset the same as the
  original; con, published without a cache, so long equations are slow as it comes.
- **`pix2text-mfr`**, the older one: no faster and no better.
- **`ort` with its own downloaded runtime**: con, a network fetch while building.
- **`ort` with Microsoft's DLL, loaded at run time**: pro, a pinned and checked file; con, one more
  DLL to ship.

## Decision
- `pix2text-mfr-1.5` at a pinned revision, ONNX Runtime 1.31.1 (CPU), and `ort` pinned at
  `=2.0.0-rc.15` without default features. `scripts/get-models.ps1` fetches and checks the files;
  they stay out of git.
- The runtime's telemetry is turned off when it is loaded.
- One session, loaded on a worker at first use, with one thread a physical core (8 here).
- Preprocessing and decoding are our own few lines; no image or tokenizer crate. The model sits
  behind a trait, as the phase file asks.
- Decoding has a token limit and looks at a cancel flag between tokens.
- **The decoder is converted to keep a key/value cache**, so that each token reads only itself.
  `scripts/add-decoder-cache.py` edits the graph of `decoder_model.onnx` (SHA-256 checked, left as it
  is) into two files beside it: `decoder_cross.onnx`, run once a picture, and `decoder_step.onnx`, run
  once a token. Two files and not one, so that no weight is stored twice and nothing is copied or
  branched on at each token. The weights are the original's.
- The program uses only the converted files. With just the original there, the equation reader says
  that `decoder_cross.onnx` is missing: a slow second way of decoding is not worth keeping.

## Consequences
- **The gate is met up to about 450 tokens** on this laptop. Reading one picture, release build, 8
  threads, medians of three, old and new code run one after the other:

  | Picture | Tokens | Without a cache | With it |
  |---|---|---|---|
  | the 12 of the corpus | 27 to 71 | 335 to 796 ms | 205 to 282 ms |
  | `long`, clean and scanned | 100 | 1175, 1167 ms | 322, 311 ms |
  | `very_long`, clean and scanned | 296, 291 | 5454, 5380 ms | 690, 661 ms |
  | four aligned lines | 446 | not timed | 972 ms |
  | a 9 x 6 matrix | 502 | 14,694 ms | 1090 ms |
  | five aligned lines, stopped at the limit | 512 | not timed | 1204 ms |

  The old code was up to a quarter slower here than in S7. Peak memory with the matrix: 285 MB before,
  240 MB now; up to `very_long`, 270 and 232 MB. Slower CPUs reach 1 s sooner.
- From the key press to the clipboard, the 18 corpus boxes take 0.24 to 0.35 s (0.35 to 0.77 s
  before). The first one after a start still takes 1.9 s, about 1.6 s of it loading.
- **It is the same model**: on those pictures and two more, 21 in all, every token is the same to the
  end, and the scores differ by at most 0.00009 where the closest choice was won by 0.24
  (`the_decoder_with_a_cache_writes_what_the_original_does`). So it makes the same mistakes on
  very wide boxes.
- Making the converted files again takes the `onnx` Python package (1.24.0 was used), in a folder of
  its own; the program does not need it:

  ```powershell
  pip install --target onnx-pkgs onnx==1.24.0
  $env:PYTHONPATH = "onnx-pkgs"; python scripts/add-decoder-cache.py
  ```

  | File | Bytes | SHA-256 |
  |---|---|---|
  | `decoder_cross.onnx` | 4,775,145 | `345ed6e18ce63b7e398fae64216bb7f2682471ff99baac30bbeb4043047f192e` |
  | `decoder_step.onnx` | 27,247,962 | `ecbf181d856dd9c439cab4ac367617267a88ad5b2c54fe14e25605922024bd6b` |
- **The model and the runtime go in the release zip**, accepted by the owner (2026-12-23): it grows by
  137 MB (117 MB zipped); the two converted files together are as large as the original decoder,
  which is not shipped. No script makes the zip yet. The app looks next to `app.exe` first, so it
  has to hold:

  | Next to `app.exe` | From |
  |---|---|
  | `pdfium.dll` | `vendor/pdfium/bin/` |
  | `onnxruntime.dll` | `vendor/onnxruntime/` |
  | `models/pix2text-mfr-1.5/` with `encoder_model.onnx`, `decoder_cross.onnx`, `decoder_step.onnx`, `tokenizer.json`, `generation_config.json` | `vendor/models/` |
  | The Visual C++ runtime: `vcruntime140.dll`, `vcruntime140_1.dll`, `msvcp140.dll`, `msvcp140_1.dll`, or its installer | Microsoft's redistributable, not in `vendor/` |
  | `LICENSE`, `THIRD_PARTY_LICENSES.md`, ONNX Runtime's `LICENSE` and `ThirdPartyNotices.txt`, Pdfium's `LICENSE` and `licenses/` | the repository and `vendor/` |

  Tesseract is shipped too; its files are listed in ADR-0017.
- `ort` has no stable 2.0 yet: a newer one is taken on purpose, with the runtime it asks for.
