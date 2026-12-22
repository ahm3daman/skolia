"""Generates the Phase 2 synthetic PDF corpus into tests/corpus/.

Run with: python tests/corpus/gen/generate.py
Requires: reportlab, pypdf (pip install reportlab pypdf).
"""

from pathlib import Path

from reportlab.lib.pagesizes import letter
from reportlab.pdfgen import canvas
from pypdf import PdfReader, PdfWriter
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


if __name__ == "__main__":
    plain_text_paper()
    two_column_paper()
    scan_no_text_layer()
    rotated_pages()
    cropbox_differs_from_mediabox()
    encrypted_empty_password()
    broken_xref()
    print("Corpus generated in", OUT)
