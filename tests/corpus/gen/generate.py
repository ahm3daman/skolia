"""Generates the synthetic PDF corpus into tests/corpus/.

Run with: python tests/corpus/gen/generate.py
Requires: reportlab, pypdf (pip install reportlab pypdf), and TeX Live's pdflatex and pdftoppm
for the scans and equation images.
"""

import io
import random
import subprocess
import tempfile
from pathlib import Path

from reportlab.lib.pagesizes import letter
from reportlab.lib.utils import ImageReader
from reportlab.pdfgen import canvas
from pypdf import PdfReader, PdfWriter
from pypdf.generic import (
    ArrayObject,
    DecodedStreamObject,
    DictionaryObject,
    FloatObject,
    NameObject,
    NumberObject,
    TextStringObject,
)
from PIL import Image, ImageFilter, ImageOps

OUT = Path(__file__).resolve().parent.parent


def plain_text_paper() -> None:
    path = OUT / "plain.pdf"
    c = canvas.Canvas(str(path), pagesize=letter)
    c.setFont("Helvetica", 11)
    text = c.beginText(72, 720)
    text.textLine("A Plain Paper")
    text.textLine("")
    for i in range(30):
        text.textLine(f"This is line {i + 1} of ordinary body text for selection tests.")
    c.drawText(text)
    c.showPage()
    c.save()


def two_column_paper() -> None:
    path = OUT / "two_column.pdf"
    c = canvas.Canvas(str(path), pagesize=letter)
    c.setFont("Helvetica", 10)
    left = c.beginText(60, 720)
    for i in range(35):
        left.textLine(f"Left column line {i + 1} with reading-order text.")
    c.drawText(left)
    right = c.beginText(320, 720)
    for i in range(35):
        right.textLine(f"Right column line {i + 1} with reading-order text.")
    c.drawText(right)
    c.showPage()
    c.save()


def scan_no_text_layer() -> None:
    path = OUT / "scan_no_text.pdf"
    img_path = OUT / "gen" / "_scan.png"
    Image.new("RGB", (850, 1100), color=(230, 225, 210)).save(img_path)
    c = canvas.Canvas(str(path), pagesize=letter)
    c.drawImage(str(img_path), 0, 0, width=letter[0], height=letter[1])
    c.showPage()
    c.save()
    img_path.unlink()


def rotated_pages() -> None:
    path = OUT / "rotated.pdf"
    plain = OUT / "gen" / "_rotated_src.pdf"
    c = canvas.Canvas(str(plain), pagesize=letter)
    for turns in (0, 90, 180, 270):
        c.setFont("Helvetica", 14)
        c.drawString(72, 700, f"Page meant to be read after a {turns} degree rotation")
        c.showPage()
    c.save()

    reader = PdfReader(str(plain))
    writer = PdfWriter()
    for page, turns in zip(reader.pages, (0, 90, 180, 270)):
        if turns:
            page.rotate(turns)
        writer.add_page(page)
    with open(path, "wb") as f:
        writer.write(f)
    plain.unlink()


def cropbox_differs_from_mediabox() -> None:
    path = OUT / "cropbox.pdf"
    src = OUT / "gen" / "_cropbox_src.pdf"
    c = canvas.Canvas(str(src), pagesize=letter)
    c.setFont("Helvetica", 12)
    c.drawString(72, 700, "Only the cropped region should be visible by default.")
    c.showPage()
    c.save()

    reader = PdfReader(str(src))
    writer = PdfWriter()
    page = reader.pages[0]
    page.cropbox.lower_left = (72, 72)
    page.cropbox.upper_right = (540, 720)
    writer.add_page(page)
    with open(path, "wb") as f:
        writer.write(f)
    src.unlink()


def encrypted_empty_password() -> None:
    path = OUT / "encrypted_empty_password.pdf"
    src = OUT / "gen" / "_enc_src.pdf"
    c = canvas.Canvas(str(src), pagesize=letter)
    c.drawString(72, 700, "This page is behind an empty user password.")
    c.showPage()
    c.save()

    reader = PdfReader(str(src))
    writer = PdfWriter()
    writer.add_page(reader.pages[0])
    writer.encrypt(user_password="", owner_password="skolia-owner")
    with open(path, "wb") as f:
        writer.write(f)
    src.unlink()


def broken_xref() -> None:
    path = OUT / "broken_xref.pdf"
    src = OUT / "gen" / "_xref_src.pdf"
    c = canvas.Canvas(str(src), pagesize=letter)
    c.drawString(72, 700, "This file's xref table is deliberately corrupted.")
    c.showPage()
    c.save()

    data = bytearray(src.read_bytes())
    marker = b"xref"
    idx = data.rfind(marker)
    if idx != -1:
        data[idx : idx + len(marker)] = b"XREF"
    path.write_bytes(bytes(data))
    src.unlink()


def ink_from_another_program() -> None:
    """An Ink annotation Skolia did not make, with a drawing only its maker could redo: a
    different width on every segment, see-through, as pressure-sensitive note apps write it."""
    path = OUT / "foreign_ink.pdf"
    src = OUT / "gen" / "_ink_src.pdf"
    c = canvas.Canvas(str(src), pagesize=letter, invariant=1)
    c.setFont("Helvetica", 14)
    c.drawString(72, 700, "Another program's ink lies below this line.")
    c.showPage()
    c.save()

    stroke = [(80 + 12 * i, 640 + (20 if i % 4 < 2 else -20)) for i in range(21)]
    drawing = ["/GS0 gs 0 0.35 0.85 RG 1 J 1 j"]
    for i, ((x0, y0), (x1, y1)) in enumerate(zip(stroke, stroke[1:])):
        drawing.append(f"{1 + 0.4 * i:.1f} w {x0} {y0} m {x1} {y1} l S")
    box = ArrayObject(FloatObject(v) for v in (70, 610, 330, 670))

    writer = PdfWriter()
    writer.add_page(PdfReader(str(src)).pages[0])
    form = DecodedStreamObject()
    form.set_data("\n".join(drawing).encode())
    form.update(
        {
            NameObject("/Type"): NameObject("/XObject"),
            NameObject("/Subtype"): NameObject("/Form"),
            NameObject("/BBox"): box,
            NameObject("/Resources"): DictionaryObject(
                {
                    NameObject("/ExtGState"): DictionaryObject(
                        {
                            NameObject("/GS0"): DictionaryObject(
                                {NameObject("/CA"): FloatObject(0.8)}
                            )
                        }
                    )
                }
            ),
        }
    )
    ink = DictionaryObject(
        {
            NameObject("/Type"): NameObject("/Annot"),
            NameObject("/Subtype"): NameObject("/Ink"),
            NameObject("/Rect"): box,
            NameObject("/InkList"): ArrayObject(
                [ArrayObject(FloatObject(v) for point in stroke for v in point)]
            ),
            NameObject("/C"): ArrayObject(FloatObject(v) for v in (0, 0.35, 0.85)),
            NameObject("/CA"): FloatObject(0.8),
            NameObject("/BS"): DictionaryObject({NameObject("/W"): FloatObject(4)}),
            NameObject("/F"): NumberObject(4),
            NameObject("/T"): TextStringObject("Another program"),
            NameObject("/NM"): TextStringObject("other-ink-1"),
            NameObject("/M"): TextStringObject("D:20261201120000Z"),
            NameObject("/AP"): DictionaryObject(
                {NameObject("/N"): writer._add_object(form)}
            ),
        }
    )
    writer.pages[0][NameObject("/Annots")] = ArrayObject([writer._add_object(ink)])
    with open(path, "wb") as f:
        writer.write(f)
    src.unlink()


def numbered_equations() -> None:
    """Displayed equations with numbers, and a document title unlike the file's name."""
    path = OUT / "equations.pdf"
    c = canvas.Canvas(str(path), pagesize=letter, invariant=1)
    c.setTitle("Entanglement Harvesting: A Test Paper")
    for page, equations in enumerate(
        [("E = m c^2", "F = G m M / r^2"), ("S = k log W", "p = h / lambda")]
    ):
        c.setFont("Times-Roman", 12)
        c.drawString(72, 720, f"Section {page + 1}. Two equations follow.")
        for i, equation in enumerate(equations):
            y = 640 - 100 * i
            c.setFont("Times-Italic", 14)
            c.drawCentredString(letter[0] / 2, y, equation)
            c.setFont("Times-Roman", 12)
            c.drawRightString(letter[0] - 72, y, f"({2 * page + i + 1})")
        c.showPage()
    c.save()


def links_to_exact_places() -> None:
    """Links to an equation, a figure on a turned page and a reference, each part-way down its
    page, and one link that names only a page."""
    path = OUT / "links.pdf"
    c = canvas.Canvas(str(path), pagesize=letter, invariant=1)

    def link(x: float, y: float, text: str, key: str) -> None:
        c.setFillColorRGB(0, 0, 0.8)
        c.drawString(x, y, text)
        c.setFillColorRGB(0, 0, 0)
        width = c.stringWidth(text)
        c.linkRect("", key, (x, y - 3, x + width, y + 10), relative=1, Border="[0 0 0]")

    def place(key: str, x: float, y: float) -> None:
        left, top = c.absolutePosition(x, y)
        c.bookmarkPage(key, fit="XYZ", left=left, top=top)

    def filler(y: float, lines: int) -> None:
        for i in range(lines):
            c.drawString(72, y - 16 * i, f"Line {i + 1} of ordinary text around the target.")

    c.setFont("Times-Roman", 12)
    c.drawString(72, 720, "1. Introduction")
    for y, before, text, key in [
        (680, "The energy is given by", "Eq. (1)", "equation"),
        (650, "The apparatus is drawn in", "Fig. 1", "figure"),
        (620, "The method follows", "[9]", "reference"),
        (590, "Details are in", "Appendix A", "appendix"),
    ]:
        c.drawString(72, y, before)
        link(76 + c.stringWidth(before), y, text, key)
    c.showPage()

    c.setFont("Times-Roman", 12)
    filler(720, 18)
    place("equation", 72, 400)
    c.drawCentredString(306, 380, "E = m c^2")
    c.drawRightString(540, 380, "(1)")
    filler(340, 12)
    c.showPage()

    # Stored upright, shown turned: drawn sideways so that it reads normally, 792 wide.
    # reportlab takes the size as shown, and swaps it for the stored page.
    c.setPageSize((792, 612))
    c.setPageRotation(90)
    c.translate(612, 0)
    c.rotate(90)
    c.setFont("Times-Roman", 12)
    c.drawString(72, 540, "A wide figure on a turned page.")
    place("figure", 200, 420)
    c.rect(200, 220, 400, 200)
    c.line(200, 220, 600, 420)
    c.drawString(200, 200, "Figure 1. The apparatus.")
    link(72, 150, "Back to Eq. (1)", "equation")
    c.showPage()
    c.setPageSize(letter)
    c.setPageRotation(0)

    c.setFont("Times-Roman", 12)
    c.drawString(72, 720, "References")
    for i in range(1, 15):
        y = 720 - 40 * i
        if i == 9:
            place("reference", 72, y + 12)
        c.drawString(72, y, f"[{i}] A. Author {i}, An Invented Paper, J. Made Up {i}, {100 + i}.")
    c.showPage()

    c.bookmarkPage("appendix")
    c.setFont("Times-Roman", 12)
    c.drawString(72, 720, "Appendix A")
    filler(690, 10)
    c.showPage()
    c.save()


def rasterised(pdf: Path) -> list[Image.Image]:
    """The pages of `pdf` as 300 dpi greyscale pictures."""
    subprocess.run(["pdftoppm", "-r", "300", "-gray", pdf, pdf.with_suffix("")], check=True)
    return [Image.open(p).copy() for p in sorted(pdf.parent.glob(f"{pdf.stem}-*.pgm"))]


def as_if_scanned(clean: Image.Image, skew_degrees: float) -> Image.Image:
    """Greyer, softer, speckled and slightly skewed, the same on every run."""
    page = clean.rotate(skew_degrees, Image.Resampling.BICUBIC, fillcolor=255)
    page = page.point(lambda v: 45 + v * 190 // 255).filter(ImageFilter.GaussianBlur(1))
    speckle = random.Random(1).randbytes(page.width * page.height)
    return Image.blend(page, Image.frombytes("L", page.size, speckle), 0.08)


def scanned_book() -> None:
    """The chapters of scan_book.txt, one a page: scans, except chapter 4, which is real text."""
    path = OUT / "scan_book.pdf"
    book = (OUT / "scan_book.txt").read_text(encoding="utf-8")
    chapters = ["Chapter " + text for text in book.split("Chapter ")[1:]]
    width, height = 432, 648  # 6 x 9 inches

    def typeset(c: canvas.Canvas, chapter: str) -> None:
        heading, *lines = chapter.splitlines()
        c.setFont("Times-Bold", 15)
        c.drawString(54, 580, heading)
        text = c.beginText(54, 550)
        text.setFont("Times-Roman", 11.5)
        text.setLeading(16)
        text.textLines(lines)
        c.drawText(text)
        c.showPage()

    with tempfile.TemporaryDirectory() as tmp:
        clean = Path(tmp) / "clean.pdf"
        c = canvas.Canvas(str(clean), pagesize=(width, height))
        for chapter in chapters:
            typeset(c, chapter)
        c.save()

        c = canvas.Canvas(str(path), pagesize=(width, height), invariant=1)
        for number, picture in enumerate(rasterised(clean), start=1):
            if number == 4:
                typeset(c, chapters[3])
                continue
            scan = as_if_scanned(picture, 1.5 if number == 2 else 0)
            size = (width, height)
            if number == 3:  # scanned lying on its side, put right by /Rotate
                scan = scan.transpose(Image.Transpose.ROTATE_90)
                size = (height, width)
            jpeg = io.BytesIO()  # a file's path would end up in the PDF as the picture's name
            scan.save(jpeg, "JPEG", quality=50, dpi=(300, 300))
            c.setPageRotation(90 if number == 3 else 0)
            c.drawImage(ImageReader(jpeg), 0, 0, *size)
            c.showPage()
            c.setPageRotation(0)
        c.save()


def equation_images() -> None:
    """For each equation_images/NAME.tex: NAME.png, clean, and NAME_scan.png, as if scanned."""
    for source in sorted((OUT / "equation_images").glob("*.tex")):
        with tempfile.TemporaryDirectory() as tmp:
            tex = Path(tmp) / "eq.tex"
            tex.write_text(
                "\\documentclass{article}\\usepackage{amsmath,amssymb}\\pagestyle{empty}"
                f"\\begin{{document}}\\[{source.read_text(encoding='utf-8').strip()}\\]"
                "\\end{document}",
                encoding="utf-8",
            )
            subprocess.run(
                ["pdflatex", "-interaction=nonstopmode", "-halt-on-error", tex.name],
                cwd=tmp,
                check=True,
                stdout=subprocess.DEVNULL,
            )
            page = rasterised(tex.with_suffix(".pdf"))[0]
        left, top, right, bottom = ImageOps.invert(page).getbbox()
        clean = page.crop((left - 30, top - 30, right + 30, bottom + 30))
        clean.save(source.with_suffix(".png"), optimize=True)
        as_if_scanned(clean, 1).save(source.with_name(f"{source.stem}_scan.png"), optimize=True)


def equation_pages() -> None:
    """The equations of equation_images/, six to a page, each centred in a band 120 points high
    inside a margin of 36: typeset on page 1, the same page as if scanned on page 2, and that
    scan lying on its side, put right by /Rotate, on page 3."""
    path = OUT / "equation_pages.pdf"
    sources = sorted((OUT / "equation_images").glob("*.tex"))
    bands = "".join(
        "\\vbox to 120pt{\\vss\\hbox to \\hsize{\\hss$\\displaystyle "
        f"{source.read_text(encoding='utf-8').strip()}$\\hss}}\\vss}}\n"
        for source in sources
    )
    with tempfile.TemporaryDirectory() as tmp:
        tex = Path(tmp) / "page.tex"
        # Fixed dates and no id, so that running this again changes nothing.
        tex.write_text(
            "\\documentclass{article}\\usepackage{amsmath,amssymb}"
            "\\usepackage[letterpaper,margin=36bp]{geometry}\\pagestyle{empty}"
            "\\pdfinfoomitdate=1\\pdftrailerid{}\\pdfsuppressptexinfo=-1"
            "\\begin{document}\\offinterlineskip\\parindent=0pt\\topskip=0pt\n"
            f"{bands.replace('120pt', '120bp')}\\end{{document}}",
            encoding="utf-8",
        )
        subprocess.run(
            ["pdflatex", "-interaction=nonstopmode", "-halt-on-error", tex.name],
            cwd=tmp,
            check=True,
            stdout=subprocess.DEVNULL,
        )
        typeset = tex.with_suffix(".pdf")
        scan = as_if_scanned(rasterised(typeset)[0], 0.5)
        scans = Path(tmp) / "scans.pdf"
        c = canvas.Canvas(str(scans), pagesize=letter, invariant=1)
        for turned in (False, True):
            picture = scan.transpose(Image.Transpose.ROTATE_90) if turned else scan
            size = letter[::-1] if turned else letter
            jpeg = io.BytesIO()
            picture.save(jpeg, "JPEG", quality=30, dpi=(300, 300))
            c.setPageRotation(90 if turned else 0)
            c.drawImage(ImageReader(jpeg), 0, 0, *size)
            c.showPage()
        c.save()
        writer = PdfWriter()
        for source in (typeset, scans):
            writer.append(str(source))
        writer.write(str(path))


if __name__ == "__main__":
    links_to_exact_places()
    equation_pages()
    scanned_book()
    equation_images()
    numbered_equations()
    ink_from_another_program()
    plain_text_paper()
    two_column_paper()
    scan_no_text_layer()
    rotated_pages()
    cropbox_differs_from_mediabox()
    encrypted_empty_password()
    broken_xref()
    print("Corpus generated in", OUT)
