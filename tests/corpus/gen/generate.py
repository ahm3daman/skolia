"""Generates the Phase 2 synthetic PDF corpus into tests/corpus/.

Run with: python tests/corpus/gen/generate.py
Requires: reportlab, pypdf (pip install reportlab pypdf).
"""

from pathlib import Path

from reportlab.lib.pagesizes import letter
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
from PIL import Image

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


if __name__ == "__main__":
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
