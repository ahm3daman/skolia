# ADR-0018: Equations are read by pix2text-mfr-1.5 on ONNX Runtime

Status: accepted (2026-12-23: the approved Phase 5 plan, spike S7 and the owner's answers). The speed
of long equations is **not** accepted: see Consequences

## Context
F5.7: a boxed equation gives LaTeX from a local model, on the CPU, offline. The phase gate is under
1 s. Measurements: `docs/spikes/s7-equations.md`.

## Options considered
- **`pix2text-mfr-1.5`** (MIT, 120 MB): pro, all 12 corpus pictures typeset the same as the
  original; con, no cache, so long equations are slow.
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

## Consequences
- **The gate is met up to about 100 tokens** (0.94 to 0.96 s) and every corpus equation takes 0.27
  to 0.64 s. It is missed beyond that: 296 tokens take 4.4 s, with mistakes. Slower CPUs will reach
  the limit sooner.
- As built (F5.7, release build, this laptop), from the key press to the clipboard: 0.35 to 0.77 s
  for the 18 corpus boxes, 1.9 to 2.0 s for the first one after a start, 1.5 s of it loading. Reading
  106 tokens takes 1.1 s and 218 tokens 3.1 s.
- **The owner did not accept that slowness for long equations** (2026-12-23). F5.7 ships with
  progress, cancel and a limit of 512 tokens; a faster decoder, exported with a cache, is under
  consideration as a task of its own. It would replace `Pix2Text` behind the `Model` trait.
- **The model and the runtime go in the release zip**, accepted by the owner (2026-12-23): it grows by
  137 MB (117 MB zipped). No script makes the zip yet. The app looks next to `app.exe` first, so it
  has to hold:

  | Next to `app.exe` | From |
  |---|---|
  | `pdfium.dll` | `vendor/pdfium/bin/` |
  | `onnxruntime.dll` | `vendor/onnxruntime/` |
  | `models/pix2text-mfr-1.5/` with `encoder_model.onnx`, `decoder_model.onnx`, `tokenizer.json`, `generation_config.json` | `vendor/models/` |
  | The Visual C++ runtime: `vcruntime140.dll`, `vcruntime140_1.dll`, `msvcp140.dll`, `msvcp140_1.dll`, or its installer | Microsoft's redistributable, not in `vendor/` |
  | `LICENSE`, `THIRD_PARTY_LICENSES.md`, ONNX Runtime's `LICENSE` and `ThirdPartyNotices.txt`, Pdfium's `LICENSE` and `licenses/` | the repository and `vendor/` |

  Tesseract, if it is shipped, is ADR-0017's.
- `ort` has no stable 2.0 yet: a newer one is taken on purpose, with the runtime it asks for.
