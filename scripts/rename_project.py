#!/usr/bin/env python3
"""Rename the project everywhere: python scripts/rename_project.py "Scholiast" scholiast
Replaces the display name ("Skolia"), the slug ("skolia") and the PascalCase form ("Skolia")
in all text files (skips .git and target). Review with `git diff` afterwards."""
import sys, pathlib
disp, slug = sys.argv[1], sys.argv[2]
pas = "".join(w.capitalize() for w in disp.split())
pairs = [("Skolia", disp), ("skolia", slug), ("Skolia", pas)]
n = 0
for p in pathlib.Path(".").rglob("*"):
    if not p.is_file() or any(x in p.parts for x in (".git", "target", "vendor")):
        continue
    try:
        t = p.read_text(encoding="utf-8")
    except Exception:
        continue
    u = t
    for a, b in pairs:
        u = u.replace(a, b)
    if u != t:
        p.write_text(u, encoding="utf-8"); n += 1
print(f"updated {n} files")
