"""The book's text as real text, laid out as generate.py did before scanning: python truth.py OUT.pdf"""
import sys
from pathlib import Path

from reportlab.pdfgen import canvas

book = (Path(__file__).resolve().parents[2] / "tests/corpus/scan_book.txt").read_text(encoding="utf-8")
c = canvas.Canvas(sys.argv[1], pagesize=(432, 648), invariant=1)
for chapter in book.split("Chapter ")[1:]:
    heading, *lines = ("Chapter " + chapter).splitlines()
    c.setFont("Times-Bold", 15)
    c.drawString(54, 580, heading)
    text = c.beginText(54, 550)
    text.setFont("Times-Roman", 11.5)
    text.setLeading(16)
    text.textLines(lines)
    c.drawText(text)
    c.showPage()
c.save()
