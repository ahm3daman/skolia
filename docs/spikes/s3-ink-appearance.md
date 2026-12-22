# S3: pressure ink and a marker in our own appearance stream

Run 2026-12-22 on the vendored `pdfium.dll` (161.0.8206.0) with `pdfium-render` 0.9.7. Code:
`spikes/s3-ink-appearance/` (throwaway). From the repository root:

```powershell
cargo run --manifest-path spikes/s3-ink-appearance/Cargo.toml --target-dir target/spikes -- target/spikes/s3
```

## Finding
**Both work.** Build each stroke as one filled path (a four-sided piece between samples, a
triangle or circle at each joint) and append it to the Ink annotation with
`FPDFAnnot_AppendObject`. Pdfium writes it into the annotation's `/AP`, with the alpha and the
blend mode set by `FPDFPageObj_SetBlendMode` in its `/Resources`. A stream attached with
`FPDFAnnot_SetAP` gets at most a `Normal`-blend state there.

| Checked (in Pdfium, on a copy of `tests/corpus/plain.pdf`) | Result |
|---|---|
| Pen stroke set from 1.5 pt (near its ends) to 9.4 pt wide | height across the sloping line: 2.3 pt and 13.7 pt |
| Darkest pixel of lettering under a `Multiply` marker, opaque or 43 % | 0, 0, 0 (black) |
| The same under a `Normal` marker, or one written with `FPDFAnnot_SetAP` | 110, 99, 0 (washed out) |
| A marker stroke doubling back over itself | no darker patch (one fill) |
| The stream after a later save draws the page | unchanged |

**Other readers:** Poppler (`pdftoppm` from TeX Live) and Acrobat Reader (64-bit) both show the
changing width, black lettering under the `Multiply` marker and washed lettering under the `Normal`
one. Poppler's one "Bad Annot Ink List" is about the `SetAP` comparison, which has no `/InkList`.

## What the code that follows must know
- Set colour, rect, border, flags and `/InkList` **before** appending the path.
  `FPDFAnnot_SetBorder` on a finished annotation removes its appearance.
- A circle at every sample is robust but large. A triangle on the outer side of each gentle bend
  and a circle at the ends and sharp turns brought 1000 samples from 126 kB to 80 kB. Circles only
  at turns, with no triangles (an earlier run), left visible hairline notches on thick curves.
- What counts as sharp should depend on the width: a circle only where the triangle would fall
  more than 0.05 pt inside the round edge. A fixed 10 degrees spends circles on thin lines.
- Merge samples at the same spot before building the outline: a piece with no length has no
  heading, so the joints beside it can be left open.
- **Another program's ink with no `/AP` gets one** when a save draws its page (0, then 243
  characters). Its own appearance, when it has one, is kept. Adding a highlight already draws the
  page (ADR-0005), so this applies to the app today.

## Thinning samples
One made-up stroke like joined handwriting: 2000 samples about half a point apart, 0.6 to 1.8 pt
wide. "Strays" is how far a dropped sample lies from the line kept (`thin.rs`).

| Samples drawn | Kept | Added to the file | Strays |
|---|---|---|---|
| all | 2000 | 155 kB | 0 |
| one every 1 pt | 813 | 68 kB | 0.20 pt |
| one every 2 pt | 414 | 38 kB | 0.81 pt |
| Douglas-Peucker, 0.05 pt | 1144 | 90 kB | 0.05 pt |
| Douglas-Peucker, 0.1 pt | 762 | 62 kB | 0.10 pt |
| Douglas-Peucker, 0.25 pt | 497 | 44 kB | 0.25 pt |

**For F3.3:** start from Douglas-Peucker at 0.1 pt, measured on both edges of the line (60 %
smaller). Keep every sample in SQLite, so the limit can change later. Seen in Poppler at 600 dpi,
0.1 pt shows faint flats on small curves and 0.25 pt is plainly a polygon.

## Not tried
Turned or cropped pages (the points go through the same conversion as ADR-0007's ink), SumatraPDF,
browsers, editing the ink in Acrobat, live drawing in egui. Thinning on a real pen recording, or
drawing curves through the thinned samples. The width-dependent joints were checked in Pdfium and
Poppler, not again in Acrobat.
