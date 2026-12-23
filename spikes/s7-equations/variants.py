"""Test pictures beyond the corpus: python variants.py OUT_DIR

long/: a long and a very long equation, clean and scanned, at 300 dpi.
dpi/: the corpus equations drawn at other resolutions. margin/: with other margins, at 300 dpi.
pillow/: one picture and what Pillow makes of it, to check the Rust preprocessing.
"""
import sys
from pathlib import Path
import subprocess
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tests/corpus/gen"))
from generate import OUT as CORPUS, as_if_scanned  # noqa: E402
from PIL import Image, ImageOps  # noqa: E402

LONG = {
    "long": r"\mathcal{L} = -\frac{1}{4} F_{\mu\nu} F^{\mu\nu} + i \bar{\psi} \gamma^\mu D_\mu \psi "
    r"+ \bar{\psi}_i y_{ij} \psi_j \phi + | D_\mu \phi |^2 - V(\phi)",
    "very_long": r"\langle \psi_1 | \hat{H} | \psi_2 \rangle = \int_{-\infty}^{\infty} \psi_1^{*}(x) \left( "
    r"-\frac{\hbar^2}{2m} \frac{\partial^2}{\partial x^2} + \frac{1}{2} m \omega^2 x^2 + \lambda x^4 \right) "
    r"\psi_2(x) dx + \sum_{n=0}^{\infty} \frac{(-1)^n}{(2n+1)!} \left( \frac{x}{x_0} \right)^{2n+1} "
    r"+ \begin{pmatrix} a_{11} & a_{12} & a_{13} \\ a_{21} & a_{22} & a_{23} \\ a_{31} & a_{32} & a_{33} \end{pmatrix}",
}


def pages(latex: str, sizes: list[int]) -> dict[int, Image.Image]:
    with tempfile.TemporaryDirectory() as tmp:
        tex = Path(tmp) / "eq.tex"
        tex.write_text(
            "\\documentclass{article}\\usepackage{amsmath,amssymb}\\usepackage[paperwidth=40cm]{geometry}"
            f"\\pagestyle{{empty}}\\begin{{document}}\\[{latex}\\]\\end{{document}}"
        )
        subprocess.run(["pdflatex", "-halt-on-error", tex.name], cwd=tmp, check=True, stdout=subprocess.DEVNULL)
        out = {}
        for dpi in sizes:
            subprocess.run(["pdftoppm", "-r", str(dpi), "-gray", "eq.pdf", f"p{dpi}"], cwd=tmp, check=True)
            out[dpi] = Image.open(next(Path(tmp).glob(f"p{dpi}-*.pgm"))).copy()
        return out


def cut(page: Image.Image, margin: int) -> Image.Image:
    left, top, right, bottom = ImageOps.invert(page).getbbox()
    return page.crop((left - margin, top - margin, right + margin, bottom + margin))


out = Path(sys.argv[1])
for folder in ("long", "dpi", "margin", "pillow"):
    (out / folder).mkdir(parents=True, exist_ok=True)
for name, latex in LONG.items():
    (out / f"long/{name}.tex").write_text(latex)
    clean = cut(pages(latex, [300])[300], 30)
    clean.save(out / f"long/{name}.png")
    as_if_scanned(clean, 1).save(out / f"long/{name}_scan.png")
for tex in sorted((CORPUS / "equation_images").glob("*.tex")):
    latex = tex.read_text().strip()
    at = pages(latex, [72, 100, 150, 216, 300, 600])
    for folder in ("dpi", "margin"):
        (out / folder / tex.name).write_text(latex)
    for dpi, page in at.items():
        cut(page, round(dpi / 10)).save(out / f"dpi/{tex.stem}@{dpi:03}.png")
    for margin in (0, 10, 60, 120, 240):
        cut(at[300], margin).save(out / f"margin/{tex.stem}@{margin:03}.png")
one = Image.open(CORPUS / "equation_images/tensor_scan.png")
one.save(out / "pillow/picture.png")
(out / "pillow/pillow.bin").write_bytes(one.convert("RGB").resize((384, 384), Image.Resampling.BICUBIC).convert("L").tobytes())
