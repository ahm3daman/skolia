# ADR-0018: Equations are read by pix2text-mfr-1.5 on ONNX Runtime

Status: accepted (2026-12-23, the approved Phase 5 plan and spike S7), except the points marked
**proposed**, which wait for the owner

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
- **Proposed:** accept that for long equations, with progress and cancel. Otherwise the model has to be
  exported again with a cache, which is a task of its own.
- **Proposed:** a release grows by 137 MB (117 MB zipped) and needs the Visual C++ runtime. The owner
  decides whether the model is in the zip or a separate download by hand.
- `ort` has no stable 2.0 yet: a newer one is taken on purpose, with the runtime it asks for.
