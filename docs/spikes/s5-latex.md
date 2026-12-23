# S5: typesetting LaTeX offline

Run 2026-12-23 with the `ratex-*` crates 0.1.16 (`ratex-render` with `embed-fonts`). Code:
`spikes/s5-latex/` (throwaway). From its folder:

```powershell
cargo run --release
```

## Finding
**Go with RaTeX.** Pure Rust, MIT, KaTeX's fonts built in, no network and no external program.

| Checked (release build) | Result |
|---|---|
| 12 formulas: fractions, integrals, sums, matrices, `aligned`, `cases`, bra-kets, blackboard bold | all look right |
| Time to a PNG at 32 px | 0.5 to 1.9 ms each |
| Unclosed group, unknown command | error with its position |
| 100,000 nested braces, 5,000 nested fractions, a macro that expands itself | error (recursion and expansion limits), under 25 ms |
| 200,000 terms | error (layout limit), 0.3 s |
| Size of the test program, fonts included | 5.7 MB |

## What the code that follows must know
- Run it off the UI thread: ordinary formulas are fast, a hostile one took 0.3 s.
- Keep the source; on an error show it as typed, with the message.
- Text colour is set in `LayoutOptions`, the background can be transparent: a new picture per theme
  and zoom.
- `render_to_png` needs decoding before egui can show it. `to_display_list` gives glyphs and paths
  directly, if the PNG step proves wasteful.
- `\ket` and others are already defined: `\newcommand` for them is an error, as in KaTeX.
- Version 0.1: pin it exactly. KaTeX fonts (OFL) go into `THIRD_PARTY_LICENSES.md`.
- Not tried: `ratex-unicode-font`'s fallback for letters KaTeX lacks (accented or non-Latin in `\text`).
