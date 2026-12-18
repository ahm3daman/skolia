---
name: pdf-corpus
description: Build and use the PDF test corpus (small PDFs covering awkward cases). Use when you need test inputs or the corpus README is out of date.
---
Keep `tests/corpus/` small (under 25 MB total, committed) with a `README.md` listing each file and why it exists.

Required cases: plain text paper; two-column paper; scanned page (image only); rotated pages (90/180/270); CropBox different from MediaBox; many pages (generate 500 pages with a script, do not commit); embedded fonts missing; encrypted with empty user password; already-annotated PDF from Acrobat; PDF with links and outline; very large page; broken xref.

Generate synthetic ones with Python (reportlab or pypdf) in `tests/corpus/gen/`. Never commit copyrighted papers; use public-domain or self-made files. The user's real PDFs are never copied into the repo.
